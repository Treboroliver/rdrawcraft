//! What a drop asks of the shapes of a page, kept chunk by chunk.
//!
//! **Why.** A drop asks the highest `ID` of the page and how many shapes it holds (the new shape's `ID` and the page's limit), where the shape it made is, and whether a shape of the
//! page may be a container it falls into. Each was answered by a walk of the whole list, some by a read of each shape's cells too, so a drop cost more on every shape the page already
//! held (0.9 ms at 2,000 shapes and 17 ms at 20,000).
//!
//! **What is kept.** For each chunk of a shape list ([`rdrawcraft_doc::SharedVec`], 64 shapes) that was asked about: the lowest and highest `ID` and the count of the shapes in it and in
//! their groups, the masters its shapes name, and whether a shape of it could be a container. Nothing here is a second truth: every figure is read off the chunk it is kept for, and a
//! figure that is not kept is read again.
//!
//! **Why it cannot be stale.** The index holds a `Weak` to each chunk it read. A list writes a chunk through `Arc::make_mut`, which gives a chunk that is watched by a `Weak` (or
//! shared with another copy of the document) a new allocation, and never changes it in place; nothing else reaches the shapes of a chunk to change them. While the `Weak` lives no other
//! chunk is given its allocation. So what is kept at an address is what the chunk at that address holds. Nothing is told of an edit: an undo, a redo, a command that is put back or a file
//! opened over the drawing leave the chunks the index knows as they were, and the others are read. **The walks of the model stop at [`MAX_SHAPE_DEPTH`] levels**, and one chunk can stand at
//! several depths (an ungroup, an undo, a list two documents share): what was read of a chunk is used at another depth only when nothing in it was left unread and all of it is within the
//! bound there. A chunk that reaches the bound (no file and no command nests so deep; an edit of the model can) is read again at each other depth.
//!
//! **What it costs.** The first question about a list reads every shape of it. A question after an edit reads the chunks the edit replaced (a drop replaces the last of the page's) and
//! looks the others up, one lookup for each 64 shapes.
//!
//! **Whose it is.** The session keeps one and enters it ([`InUse`]) for the time of an edit, as it does its index of the readers of the page's cells (`calc_index.rs`), and for the
//! questions it asks of a page outside one (`Session::id_floor`, `Session::page_stats`); a call with no session's index in use reads the whole list. Chunks that are gone are let go of once
//! there are twice as many entries as the last such look left. A session's index charges its table and retained chunks to the process read budget as it fills, including outside edits.

use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap};
use std::sync::{Arc, Mutex, PoisonError, Weak};

use rdrawcraft_doc::{CHUNK, Document, MAX_SHAPE_DEPTH, MAX_SHAPES_PER_PAGE, Owner, Shape, ShapeList, ShapeRef, Sheet};
use rdrawcraft_sheetxml::model::cost::law_bytes;

use crate::memory::Hold;

/// The fewest entries at which the entries of chunks that are gone are looked for.
const LOOK_AT: usize = 1_024;

/// What the shapes of one chunk say.
#[derive(Debug)]
struct Facts {
    /// The lowest and highest `ID` among the shapes of the chunk and those inside them.
    lowest: u32,
    highest: u32,
    /// How many shapes the chunk and the groups in it hold.
    count: usize,
    /// A shape of the chunk itself has a `Relationships` cell or a `User.msvStructureType` row of its own.
    ties_or_type: bool,
    /// A shape of the chunk or inside one has a `User.msvStructureType` row of its own: of a master's list, that an instance of it may inherit one.
    typed_inside: bool,
    /// The masters the shapes of the chunk itself name, each once.
    masters: Box<[u32]>,
    /// How many levels of shapes were read, the chunk's own the first.
    levels: usize,
    /// A group at the bound of the walks ([`MAX_SHAPE_DEPTH`]) was not looked into, here or further in: the figures are those of the depth they were read at.
    cut: bool,
}

#[derive(Debug)]
struct Entry {
    /// The chunk the facts are of: held so that its allocation is not given to another chunk, and is not changed in place.
    chunk: Weak<Vec<Arc<Shape>>>,
    /// The depth the chunk stood at when it was read: 1 for a chunk of a page's or a master's own list.
    depth: usize,
    facts: Arc<Facts>,
}

impl Entry {
    /// The facts allocation and the chunk header the weak pointer can keep alive after the shapes go. Each has two reference counts.
    /// A nonempty master list has its own allocation. The entry itself is in the hash table.
    fn allocation_bytes(&self) -> u64 {
        const COUNTS: usize = 2 * size_of::<usize>();
        const FIXED: usize = law_bytes(COUNTS + size_of::<Facts>()) + law_bytes(COUNTS + size_of::<Vec<Arc<Shape>>>());
        let masters = &*self.facts.masters;
        let extra = if masters.is_empty() { 0 } else { law_bytes(std::mem::size_of_val(masters)) };
        (FIXED as u64).saturating_add(extra as u64)
    }

    /// Pruning releases the allocations behind a dead entry and retains the table itself.
    fn retain_for(&self, charge: Option<&mut Charge>) -> bool {
        let alive = self.chunk.strong_count() > 0;
        if !alive && let Some(charge) = charge {
            charge.entries = charge.entries.saturating_sub(self.allocation_bytes());
        }
        alive
    }

    /// Whether the figures are what a walk of the chunk finds where it stands `depth` deep.
    fn stands_at(&self, depth: usize) -> bool {
        self.depth == depth || (!self.facts.cut && depth.saturating_add(self.facts.levels) <= MAX_SHAPE_DEPTH.saturating_add(1))
    }
}

/// The facts of the chunks read, by the address of the chunk.
#[derive(Debug)]
pub(crate) struct PageIndex {
    chunks: HashMap<usize, Entry>,
    /// An index kept between questions publishes as each chunk is added. A temporary index has no hold.
    charge: Option<Charge>,
    /// The entries at which those of chunks that are gone are looked for next.
    look_at: usize,
}

impl Default for PageIndex {
    fn default() -> Self {
        Self { chunks: HashMap::new(), charge: None, look_at: LOOK_AT }
    }
}

#[derive(Debug)]
struct Charge {
    hold: Hold,
    /// Allocations behind the entries currently in the table.
    entries: u64,
    /// The largest allocation for the table: pruning dead entries does not shrink it.
    table: u64,
}

impl Charge {
    /// Update the retained allocation prices after insertion and return the amount to publish.
    fn inserted(&mut self, old: u64, new: u64, capacity: usize) -> u64 {
        self.entries = self.entries.saturating_sub(old).saturating_add(new);
        // The table rounds up to a power of two buckets. Allow a control byte per bucket, alignment and a trailing control group.
        let buckets = capacity.checked_next_power_of_two().unwrap_or(usize::MAX);
        let table = law_bytes(buckets.saturating_mul(size_of::<(usize, Entry)>() + 1).saturating_add(32));
        self.table = self.table.max(table as u64);
        self.entries.saturating_add(self.table)
    }
}

/// Whether `sheet` holds a `User.msvStructureType` row of its own, deleted or not.
fn declares_a_structure(sheet: &Sheet) -> bool {
    sheet
        .sections
        .iter()
        .filter(|s| s.name.as_str() == "User")
        .any(|s| s.rows.iter().any(|r| r.name.as_deref().is_some_and(|n| n.eq_ignore_ascii_case("msvStructureType"))))
}

impl PageIndex {
    fn kept() -> Self {
        Self { charge: Some(Charge { hold: Hold::new(0), entries: 0, table: 0 }), ..Self::default() }
    }

    /// The facts of the `at`-th chunk of `list`, read if they are not kept for that depth. `depth` is how deep the list is: the shapes of a list at [`MAX_SHAPE_DEPTH`] are not looked into.
    fn facts(&mut self, list: &ShapeList, at: usize, depth: usize) -> Option<Arc<Facts>> {
        let chunk = list.chunk_arcs().get(at)?;
        let address = Arc::as_ptr(chunk) as usize;
        if let Some(entry) = self.chunks.get(&address)
            && entry.chunk.as_ptr() == Arc::as_ptr(chunk)
            && entry.stands_at(depth)
        {
            return Some(Arc::clone(&entry.facts));
        }
        let mut facts = Facts {
            lowest: u32::MAX,
            highest: 0,
            count: 0,
            ties_or_type: false,
            typed_inside: false,
            masters: Box::default(),
            levels: 1,
            cut: false,
        };
        let mut masters = BTreeSet::new();
        let first = at.saturating_mul(CHUNK);
        for place in first..first.saturating_add(chunk.len()) {
            let Some(shape) = list.get(place) else { break };
            facts.lowest = facts.lowest.min(shape.id);
            facts.highest = facts.highest.max(shape.id);
            facts.count = facts.count.saturating_add(1);
            let typed = declares_a_structure(&shape.sheet);
            facts.typed_inside |= typed;
            facts.ties_or_type |= typed || shape.sheet.cell("Relationships").is_some();
            masters.extend(shape.master);
            if depth < MAX_SHAPE_DEPTH {
                for inner in 0..shape.children.chunk_count() {
                    let Some(inside) = self.facts(&shape.children, inner, depth + 1) else { break };
                    facts.lowest = facts.lowest.min(inside.lowest);
                    facts.highest = facts.highest.max(inside.highest);
                    facts.count = facts.count.saturating_add(inside.count);
                    facts.typed_inside |= inside.typed_inside;
                    facts.levels = facts.levels.max(inside.levels.saturating_add(1));
                    facts.cut |= inside.cut;
                }
            } else {
                facts.cut |= !shape.children.is_empty();
            }
        }
        facts.masters = masters.into_iter().collect();
        let facts = Arc::new(facts);
        self.let_go();
        let entry = Entry { chunk: Arc::downgrade(chunk), depth, facts: Arc::clone(&facts) };
        let bytes = entry.allocation_bytes();
        let old = self.chunks.insert(address, entry);
        if let Some(charge) = &mut self.charge {
            let total = charge.inserted(old.as_ref().map_or(0, Entry::allocation_bytes), bytes, self.chunks.capacity());
            charge.hold.set(total);
        }
        Some(facts)
    }

    /// Lets go of the entries of chunks that are gone, once there are enough of them to be worth a look.
    fn let_go(&mut self) {
        if self.chunks.len() < self.look_at {
            return;
        }
        self.chunks.retain(|_, entry| entry.retain_for(self.charge.as_mut()));
        self.look_at = self.chunks.len().saturating_mul(2).max(LOOK_AT);
    }

    /// The highest `ID` among the shapes of `list` and those inside them (0 for none), and how many there are.
    pub(crate) fn stats(&mut self, list: &ShapeList) -> (u32, usize) {
        (0..list.chunk_count())
            .filter_map(|at| self.facts(list, at, 1))
            .fold((0, 0), |(highest, count), f| (highest.max(f.highest), count.saturating_add(f.count)))
    }

    /// The path of the first shape of `list` (document order, a group before its members) with the `ID` `id`, as `Document::find_shape` gives it.
    pub(crate) fn find(&mut self, list: &ShapeList, id: u32) -> Option<Vec<u32>> {
        self.find_at(list, id, 1)
    }

    fn find_at(&mut self, list: &ShapeList, id: u32, depth: usize) -> Option<Vec<u32>> {
        for at in 0..list.chunk_count() {
            let facts = self.facts(list, at, depth)?;
            if id < facts.lowest || id > facts.highest {
                continue;
            }
            let first = at.saturating_mul(CHUNK);
            for place in first..first.saturating_add(CHUNK) {
                let Some(shape) = list.get(place) else { break };
                let step = u32::try_from(place).ok()?;
                if shape.id == id {
                    return Some(vec![step]);
                }
                if depth < MAX_SHAPE_DEPTH
                    && let Some(mut rest) = self.find_at(&shape.children, id, depth + 1)
                {
                    rest.insert(0, step);
                    return Some(rest);
                }
            }
        }
        None
    }

    /// Whether a shape of page `page` of `doc` may be a container: it says yes for every page that `container::Page::read` finds one on, and may say yes for a page that holds none. A
    /// shape can be a container only by a `Relationships` cell of its own, or by a `User.msvStructureType` that it, its master or the root style holds. It says yes for a page that is not
    /// there and for one of more shapes than the model allows, which that read refuses in its own words.
    pub(crate) fn may_hold_containers(&mut self, doc: &Document, page: u32) -> bool {
        let Some(p) = doc.page(page) else { return true };
        if p.shapes.len() > MAX_SHAPES_PER_PAGE || doc.style(0).is_some_and(|root| declares_a_structure(&root.sheet)) {
            return true;
        }
        let mut masters = BTreeSet::new();
        for at in 0..p.shapes.chunk_count() {
            let Some(facts) = self.facts(&p.shapes, at, 1) else { return true };
            if facts.ties_or_type {
                return true;
            }
            masters.extend(facts.masters.iter().copied());
        }
        if masters.is_empty() {
            return false;
        }
        doc.masters
            .iter()
            .filter(|m| masters.contains(&m.id))
            .any(|m| (0..m.shapes.chunk_count()).any(|at| self.facts(&m.shapes, at, 1).is_none_or(|f| f.typed_inside)))
    }
}

/// The index a session keeps: shared with the thread that is editing for the time of an edit.
#[derive(Debug)]
pub(crate) struct KeptPageIndex(Arc<Mutex<PageIndex>>);

impl Default for KeptPageIndex {
    fn default() -> Self {
        Self(Arc::new(Mutex::new(PageIndex::kept())))
    }
}

impl KeptPageIndex {
    pub(crate) fn held_bytes(&self) -> u64 {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).charge.as_ref().map_or(0, |c| c.hold.bytes())
    }

    /// Lets the index go: the drawing it was made for is replaced.
    pub(crate) fn clear(&self) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = PageIndex::kept();
    }
}

thread_local! {
    /// The index of the session that is editing on this thread, while it is.
    static CURRENT: RefCell<Option<Arc<Mutex<PageIndex>>>> = const { RefCell::new(None) };
}

/// For as long as it lives, the questions asked on this thread are answered by the index of the session it was made for. One inside another (a command that runs a command) leaves the
/// outer one's in place when it ends.
pub(crate) struct InUse {
    previous: Option<Arc<Mutex<PageIndex>>>,
}

impl InUse {
    pub(crate) fn enter(kept: &KeptPageIndex) -> InUse {
        InUse { previous: CURRENT.with(|current| current.replace(Some(Arc::clone(&kept.0)))) }
    }
}

impl Drop for InUse {
    fn drop(&mut self) {
        let previous = self.previous.take();
        CURRENT.with(|current| *current.borrow_mut() = previous);
    }
}

/// Asks the index of the session that is editing on this thread, or with none an index that lives for the question (which reads the whole list).
pub(crate) fn ask<T>(f: impl FnOnce(&mut PageIndex) -> T) -> T {
    match CURRENT.with(|current| current.borrow().clone()) {
        Some(kept) => f(&mut kept.lock().unwrap_or_else(PoisonError::into_inner)),
        None => f(&mut PageIndex::default()),
    }
}

/// Whether `new` is `old` with shapes put after the others: every shape of `old` is the very shape at the same place of `new`. The chunks the two share are told by their pointers, so
/// the cost is a look at each chunk and a read of the shapes of those that are not shared. A drop puts the new shape after the others.
pub(crate) fn grew_at_end(old: &ShapeList, new: &ShapeList) -> bool {
    if new.len() <= old.len() {
        return false;
    }
    let mut first = 0_usize;
    for (a, b) in old.chunk_arcs().iter().zip(new.chunk_arcs()) {
        let end = first.saturating_add(a.len());
        if !Arc::ptr_eq(a, b) && !(first..end).all(|at| matches!((old.get(at), new.get(at)), (Some(x), Some(y)) if Arc::ptr_eq(x, y))) {
            return false;
        }
        first = end;
    }
    true
}

/// The first shape of page `page` (document order, a group before its members) with the `ID` `id`, as `Document::find_shape` gives it, asked of the index in use.
pub(crate) fn find_shape(doc: &Document, page: u32, id: u32) -> Option<ShapeRef> {
    let top = &doc.page(page)?.shapes;
    ask(|index| index.find(top, id)).map(|path| ShapeRef { owner: Owner::Page(page), path })
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

    use std::sync::Arc;

    use rdrawcraft_doc::{Document, Owner, Shape};

    use super::*;
    use crate::draw::page_mut;

    #[test]
    fn a_read_reserves_only_what_the_retained_page_index_leaves() {
        use crate::{Session, memory};

        // The read reservation takes the available process budget. Give this case its own ledger under cargo test as well as nextest.
        const CHILD: &str = "RDRAWCRAFT_PAGE_INDEX_BUDGET_CHILD";
        if std::env::var_os(CHILD).is_none() {
            let result = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact", "draw::page_index::tests::a_read_reserves_only_what_the_retained_page_index_leaves", "--nocapture"])
                .env(CHILD, "1")
                .output()
                .unwrap();
            assert!(result.status.success() && String::from_utf8_lossy(&result.stdout).contains("1 passed"), "{result:?}");
            return;
        }

        let mut doc = Document::new_blank();
        for id in 1..=4 {
            let mut group = Shape::new(id);
            group.push_member(Arc::new(Shape::new(id + 4)));
            page_mut(&mut doc, 1).unwrap().push_shape(Arc::new(group));
        }
        let mut session = Session::new();
        session.replace_document("file.open", doc).unwrap();
        // Leave a small allowance on the ledger without allocating those bytes.
        let beside = memory::Hold::new(memory::read_limits().max_memory - 4096);
        assert_eq!(memory::reserve_read().bytes(), 4096);
        assert_eq!(session.page_stats(1), Some((8, 8)));
        let remaining = memory::reserve_read().bytes();
        let minimum = 5 * (size_of::<Facts>() + size_of::<(usize, Entry)>()) as u64;
        assert!(remaining > 0 && 4096 - remaining >= minimum, "five retained chunks should leave less room for the next read, got {remaining}");
        assert_eq!(session.page_stats(1), Some((8, 8)));
        assert_eq!(memory::reserve_read().bytes(), remaining, "the same chunks are charged once");

        drop(beside);
        session.replace_document("file.new", Document::new_blank()).unwrap();
        assert_eq!(memory::held(), session.model_held().unwrap(), "replacing the drawing releases the index");
        drop(session);
        assert_eq!(memory::held(), 0);
    }

    #[test]
    fn replacing_and_pruning_facts_credit_only_the_allocations_released() {
        let mut group = Shape::new(1);
        group.master = Some(7);
        group.push_member(Arc::new(Shape::new(2)));
        let list = ShapeList::from_vec(vec![Arc::new(group)]);
        let kept = KeptPageIndex::default();
        let _in_use = InUse::enter(&kept);
        ask(|index| assert_eq!(index.stats(&list), (2, 2)));
        let both = kept.held_bytes();
        // At the depth bound the group's facts are replaced. Its master list and the child's separate entry are still held.
        ask(|index| assert_eq!(index.facts(&list, 0, MAX_SHAPE_DEPTH).unwrap().count, 1));
        assert_eq!(kept.held_bytes(), both);
        drop(list);

        // Grow the table past its first allocation. Its slots are still held after all four dead entries are pruned.
        for id in 3..=4 {
            let list = ShapeList::from_vec(vec![Arc::new(Shape::new(id))]);
            ask(|index| assert_eq!(index.stats(&list), (id, 1)));
        }
        let before_pruning = kept.held_bytes();
        let fresh = ShapeList::from_vec(vec![Arc::new(Shape::new(5))]);
        ask(|index| {
            index.look_at = 4;
            assert_eq!(index.stats(&fresh), (5, 1));
            assert_eq!(index.chunks.len(), 1);
        });
        let one = kept.held_bytes();
        let plain = KeptPageIndex::default();
        let _other = InUse::enter(&plain);
        ask(|index| assert_eq!(index.stats(&fresh), (5, 1)));
        assert!(one > plain.held_bytes(), "pruning retains the larger table allocation");
        let counts = 2 * size_of::<usize>();
        let per_chunk = law_bytes(counts + size_of::<Facts>()) + law_bytes(counts + size_of::<Vec<Arc<Shape>>>());
        let masters = law_bytes(size_of::<u32>());
        assert_eq!(both - plain.held_bytes(), (per_chunk + masters) as u64);
        assert_eq!(before_pruning - one, (3 * per_chunk + masters) as u64, "the three released chunks and the old master list");
    }

    /// A small repeatable generator (xorshift), so that a failure comes back with the same seed.
    struct Random(u64);

    impl Random {
        fn below(&mut self, n: usize) -> usize {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            (self.0 % n.max(1) as u64) as usize
        }
    }

    /// The highest `ID` and the count of the shapes of page 1, by a walk of every one.
    fn walked(doc: &Document) -> (u32, usize) {
        let mut stack: Vec<&ShapeList> = vec![&doc.page(1).unwrap().shapes];
        let (mut highest, mut count) = (0, 0);
        while let Some(list) = stack.pop() {
            for shape in list.iter() {
                highest = highest.max(shape.id);
                count += 1;
                stack.push(&shape.children);
            }
        }
        (highest, count)
    }

    /// Changes page 1 of `doc` as an edit might: shapes put in, taken out, renumbered (an `ID` twice now and then), and moved into a group.
    fn change(doc: &mut Document, random: &mut Random) {
        let page = page_mut(doc, 1).unwrap();
        let len = page.shapes.len();
        match random.below(6) {
            0 | 1 => {
                for _ in 0..random.below(100) + 1 {
                    page.push_shape(Arc::new(Shape::new(u32::try_from(random.below(5_000)).unwrap() + 1)));
                }
            }
            2 if len > 0 => {
                page.remove_shape(random.below(len));
            }
            3 if len > 0 => {
                page.insert_shape(random.below(len), Arc::new(Shape::new(u32::try_from(random.below(9_000)).unwrap() + 1))).unwrap();
            }
            4 if len > 0 => {
                let shape = Arc::make_mut(page.shapes.get_mut(random.below(len)).unwrap());
                if let Some(inner) = shape.children.len().checked_sub(1).map(|n| random.below(n + 1)) {
                    Arc::make_mut(shape.children.get_mut(inner).unwrap()).id = u32::try_from(random.below(20_000)).unwrap() + 1;
                } else {
                    shape.id = u32::try_from(random.below(20_000)).unwrap() + 1;
                }
            }
            _ if len > 1 => {
                let taken = page.remove_shape(random.below(len)).unwrap();
                let into = random.below(len - 1);
                let group = Arc::make_mut(page.shapes.get_mut(into).unwrap());
                group.push_member(taken);
            }
            _ => page.push_shape(Arc::new(Shape::new(1))),
        }
    }

    #[test]
    fn what_the_index_says_after_any_edit_is_what_a_walk_of_the_page_says() {
        let mut random = Random(0x9e37_79b9_7f4a_7c15);
        let mut index = PageIndex::default();
        // The copies kept stand for the undo history: the index is asked about an older one now and then.
        let mut kept: Vec<Document> = vec![Document::new_blank()];
        let mut doc = Document::new_blank();
        for round in 0..2_000 {
            change(&mut doc, &mut random);
            if random.below(10) == 0 {
                kept.push(doc.clone());
            }
            if random.below(25) == 0 {
                doc = kept[random.below(kept.len())].clone();
            }
            if kept.len() > 20 {
                kept.remove(0);
            }
            let top = doc.page(1).unwrap().shapes.clone();
            assert_eq!(index.stats(&top), walked(&doc), "round {round}");
            for _ in 0..4 {
                let id = match top.len() {
                    0 => 1,
                    n if random.below(2) == 0 => top.get(random.below(n)).unwrap().id,
                    _ => u32::try_from(random.below(20_000)).unwrap() + 1,
                };
                assert_eq!(index.find(&top, id), doc.find_shape(Owner::Page(1), id).map(|at| at.path), "round {round}, ID {id}");
            }
        }
        // The entries of chunks that are gone are let go of: what is held follows what lives, not what was ever read.
        assert!(index.chunks.len() < 4 * LOOK_AT, "{} entries", index.chunks.len());
    }

    /// A shape `id` holding a chain of `below` more, one inside the next, with the `ID`s from `id` up.
    fn chain(id: u32, below: usize) -> Arc<Shape> {
        let mut inner: Option<Arc<Shape>> = None;
        for level in (0..=below).rev() {
            let mut shape = Shape::new(id + u32::try_from(level).unwrap());
            if let Some(member) = inner.take() {
                shape.push_member(member);
            }
            inner = Some(Arc::new(shape));
        }
        inner.unwrap()
    }

    /// A drawing whose page 1 holds `members` (the very list, shared) under `above` shapes, one inside the next.
    fn under(above: usize, members: &ShapeList) -> Document {
        let mut inner: Option<Arc<Shape>> = None;
        for level in (0..above).rev() {
            let mut shape = Shape::new(u32::try_from(level).unwrap() + 1);
            match inner.take() {
                Some(member) => shape.push_member(member),
                None => shape.children = members.clone(),
            }
            inner = Some(Arc::new(shape));
        }
        let mut doc = Document::new_blank();
        page_mut(&mut doc, 1).unwrap().push_shape(inner.unwrap());
        doc
    }

    /// The highest `ID` and the count of the shapes of page 1 down to [`MAX_SHAPE_DEPTH`] levels, which is as far as a walk of the model goes.
    fn walked_to_the_bound(doc: &Document) -> (u32, usize) {
        let mut stack: Vec<(&ShapeList, usize)> = vec![(&doc.page(1).unwrap().shapes, 1)];
        let (mut highest, mut count) = (0, 0);
        while let Some((list, depth)) = stack.pop() {
            for shape in list.iter() {
                highest = highest.max(shape.id);
                count += 1;
                if depth < MAX_SHAPE_DEPTH {
                    stack.push((&shape.children, depth + 1));
                }
            }
        }
        (highest, count)
    }

    #[test]
    fn a_chunk_read_at_one_depth_says_at_another_depth_what_a_walk_says_there() {
        // One list of members, 50 levels deep, shared by a drawing that holds it near the top and one that holds it 180 levels down, where the bound of the walks cuts it after 20 levels.
        let members = ShapeList::from_vec(vec![chain(1_000, 49)]);
        let (near, deep) = (under(1, &members), under(180, &members));
        for order in [[&near, &deep], [&deep, &near]] {
            let mut index = PageIndex::default();
            for (turn, doc) in order.into_iter().chain(order).enumerate() {
                let top = &doc.page(1).unwrap().shapes;
                assert_eq!(index.stats(top), walked_to_the_bound(doc), "turn {turn}");
                for id in [1, 1_000, 1_019, 1_020, 1_049] {
                    assert_eq!(index.find(top, id), doc.find_shape(Owner::Page(1), id).map(|at| at.path), "turn {turn}, ID {id}");
                }
            }
        }
    }

    #[test]
    fn a_list_has_grown_at_its_end_only_when_every_shape_it_held_is_where_it_was() {
        let mut random = Random(0x2545_f491_4f6c_dd1d);
        let mut doc = Document::new_blank();
        let (mut grown, mut other) = (0, 0);
        for round in 0..2_000 {
            let before = doc.page(1).unwrap().shapes.clone();
            if random.below(3) == 0 {
                let page = page_mut(&mut doc, 1).unwrap();
                page.push_shape(Arc::new(Shape::new(u32::try_from(round).unwrap())));
            } else {
                change(&mut doc, &mut random);
            }
            let after = &doc.page(1).unwrap().shapes;
            let walked = after.len() > before.len() && before.iter().zip(after.iter()).all(|(a, b)| Arc::ptr_eq(a, b));
            assert_eq!(grew_at_end(&before, after), walked, "round {round}");
            if walked {
                grown += 1;
            } else {
                other += 1;
            }
        }
        assert!(grown > 100 && other > 100, "both kinds of change were made: {grown} grown, {other} others");
    }
}

#[cfg(kani)]
mod kani_proofs;
