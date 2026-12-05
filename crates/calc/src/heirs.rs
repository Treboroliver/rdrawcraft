//! The sheets that take a cell from a style or from a master's shape (the last of gap F40).
//!
//! **The gap.** A sheet that holds no cell of its own, or holds it as `Inh`, reads what its master shape or its style chain gives it. A formula of the sheet reads that cell by its plain
//! name (`LineWeight*3`), and one of another sheet by the sheet's (`Sheet.10!LineWeight`): a change to the style's or the master's cell is a change to that cell of every sheet that takes
//! it. No graph holds this, since the sheet holds no formula of the cell, so a commit that changed a style's cell (a chain from a page, a write) left the readers as they were.
//!
//! **What is done.** [`Heirs`] walks the sheets **once for a commit**, the first time a cell of a style or of a master's shape changes in it, a step for each sheet: which sheets each style's
//! chain can reach, and which page shapes stand for each master shape. Whether a sheet takes a changed cell is asked of the resolver ([`takes`]), a step for each sheet asked, so a drawing
//! pays for the sheets that can take the cell and no others. A sheet that takes it is read as the sheet whose cell changed ([`crate::affected`]), so the cells that read it are worked out on
//! their own sheet and on every page that names it, and a cell the sheet holds as `Inh` is worked out itself.

use std::collections::{HashMap, HashSet, VecDeque};
use std::rc::Rc;

use rdrawcraft_doc::{CellAddr, Document, FormulaSlot, Links, Lookup, Owner, ShapeRef, Sheet, SheetRef, Source, cell_info};

use crate::affected::page_of;
use crate::eval::{Budget, EvalCtx, EvalOptions, Evaluator};
use crate::index::ReaderIndex;
use crate::pages::Target;
use crate::recalc::{walk_master, walk_page};
use crate::rules::KEY_BYTES;

/// Whether a cell of `sheet` is one other sheets can take by inheritance: a style's, or a master shape's. (No sheet takes a cell from the document's sheet, a page's or a master's page sheet.)
pub(crate) fn passes_down(sheet: &SheetRef) -> bool {
    match sheet {
        SheetRef::Style(_) => true,
        SheetRef::Shape(at) => matches!(at.owner, Owner::Master(_)),
        SheetRef::Document | SheetRef::Page(_) | SheetRef::Master(_) => false,
    }
}

/// What the sheet that passes a cell down holds of it now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Held {
    /// A formula: what takes the cell reads the formula, worked out on itself.
    Formula,
    /// A constant (or a cell with no formula): what takes the cell reads the value.
    Value,
    /// No cell: it was taken out, or its row or section deleted, so what took it reads another's or none.
    Gone,
}

/// What `source` holds at `addr`.
pub(crate) fn held(ev: &Evaluator<'_, '_>, source: &SheetRef, addr: &CellAddr) -> Held {
    match ev.res.sheet(source).map(|sheet| ev.res.lookup(sheet, addr)) {
        Some(Lookup::Found(cell)) if matches!(cell.formula, FormulaSlot::Local(_)) => Held::Formula,
        Some(Lookup::Found(_)) => Held::Value,
        _ => Held::Gone,
    }
}

fn is_source(sheet: &SheetRef, from: &Source) -> bool {
    match (sheet, from) {
        (SheetRef::Style(id), Source::Style { id: style, .. }) => id == style,
        (SheetRef::Shape(master), Source::Master(shape)) => master == shape,
        _ => false,
    }
}

/// What `heir` now takes at `addr` if the changed source affects it. After a removal, a surviving formula or constant is a fallback only if the
/// resolver passes the changed sheet on its way there. A nearer cell still hides the edit.
pub(crate) fn takes(ev: &Evaluator<'_, '_>, source: &SheetRef, heir: &SheetRef, addr: &CellAddr, state: Held) -> Option<Held> {
    let found = ev.res.resolve(heir, addr).map(|r| r.formula);
    if state != Held::Gone {
        return found.filter(|f| is_source(source, &f.source)).map(|_| state);
    }
    let Some((from, cell)) = found.and_then(|f| Some((f.source, f.cell?))) else {
        // The cell is missing or deleted. Its readers may now see a default or an error.
        return Some(Held::Gone);
    };
    if from == Source::Local {
        return None;
    }
    let class = cell_info(addr.section.as_ref().map(|s| s.name.as_str()), addr.cell.as_str()).class;
    let layers = ev.res.lookup_layers(heir, class)?;
    let exposed = layers.iter().take_while(|(place, _)| place != &from).any(|(place, _)| is_source(source, place));
    exposed.then_some(if matches!(cell.formula, FormulaSlot::Local(_)) { Held::Formula } else { Held::Value })
}

/// Whether the sheet holds the cell at `addr` as `Inh`: it takes the formula, and holds a value of its own that a commit works out.
pub(crate) fn holds_as_inherited(ev: &Evaluator<'_, '_>, sheet: &SheetRef, addr: &CellAddr) -> bool {
    matches!(
        ev.res.sheet(sheet).map(|data| ev.res.lookup(data, addr)),
        Some(Lookup::Found(cell)) if matches!(cell.formula, FormulaSlot::Inherit)
    )
}

/// The sheets that can take a cell from a style or a master shape, for one commit.
#[derive(Default)]
pub(crate) struct Heirs {
    /// Every sheet walked: each of them but the root style can take a cell of the root style.
    all: Rc<Vec<SheetRef>>,
    /// The sheets by the styles their links name (their own, or their master shape's where they have none).
    by_link: HashMap<u32, Vec<SheetRef>>,
    /// The page shapes by the master shape they stand for.
    by_master: HashMap<ShapeRef, Rc<Vec<SheetRef>>>,
    /// The styles based on each style, by any of their three links.
    based_on: HashMap<u32, Vec<u32>>,
    /// The sheets a style's chain can reach, for each style asked.
    of_style: HashMap<u32, Rc<Vec<SheetRef>>>,
}

impl Heirs {
    /// The walk of the sheets of the evaluator's document, the shapes and sheets of the pages too when `pages` says so. A step for each sheet, and the memory of each place a sheet is listed
    /// in; the walk ends where the budget or the memory runs out.
    pub(crate) fn walk(ev: &mut Evaluator<'_, '_>, pages: bool) -> Heirs {
        let doc = ev.doc;
        let mut heirs = Heirs::default();
        let mut all: Vec<SheetRef> = vec![SheetRef::Document];
        heirs.note_styles(ev, &mut all);
        let mut seen = HashSet::new();
        if pages {
            for page in doc.pages.iter() {
                if ev.ctx.stats.budget_exhausted {
                    break;
                }
                if seen.insert(page.id) {
                    walk_page(doc, page.id, &mut |sheet, data| heirs.note_page_sheet(ev, &mut all, sheet, data));
                }
            }
        }
        seen.clear();
        for master in doc.masters.iter() {
            if ev.ctx.stats.budget_exhausted {
                break;
            }
            if seen.insert(master.id) {
                walk_master(master, &mut |sheet, data| {
                    if ev.steps(1) {
                        heirs.note(ev, &mut all, sheet.clone(), data.links);
                    }
                });
            }
        }
        heirs.all = Rc::new(all);
        heirs
    }

    /// Each style inspected costs a step, including an unaddressable duplicate. Its ID is kept only during this walk; parent links stay in the index.
    fn note_styles(&mut self, ev: &mut Evaluator<'_, '_>, all: &mut Vec<SheetRef>) {
        let mut seen = HashSet::new();
        let doc = ev.doc;
        'styles: for style in doc.styles.iter() {
            if !ev.steps(1) {
                break;
            }
            if seen.contains(&style.id) {
                continue;
            }
            if !ev.ctx.hold_bytes(KEY_BYTES) {
                break;
            }
            seen.insert(style.id);
            let links = style.sheet.links;
            for parent in [links.line, links.fill, links.text].into_iter().flatten() {
                if !ev.ctx.hold_bytes(KEY_BYTES) {
                    break 'styles;
                }
                self.based_on.entry(parent).or_default().push(style.id);
            }
            if style.id != 0 {
                self.note(ev, all, SheetRef::Style(style.id), links);
            }
        }
        ev.ctx.release_bytes((seen.len() as u64).saturating_mul(KEY_BYTES));
    }

    /// A sheet of a page: a shape takes from the master shape it stands for, and its links are its own or that shape's.
    fn note_page_sheet(&mut self, ev: &mut Evaluator<'_, '_>, all: &mut Vec<SheetRef>, sheet: &SheetRef, data: &Sheet) {
        if !ev.steps(1) {
            return;
        }
        let mut links = data.links;
        if let SheetRef::Shape(at) = sheet
            && let Ok(Some(step)) = ev.res.master_step(at)
        {
            if let Some(master) = ev.res.sheet(&SheetRef::Shape(step.shape.clone())) {
                links =
                    Links { line: links.line.or(master.links.line), fill: links.fill.or(master.links.fill), text: links.text.or(master.links.text) };
            }
            if ev.ctx.hold_bytes(KEY_BYTES) {
                Rc::make_mut(self.by_master.entry(step.shape).or_default()).push(sheet.clone());
            }
        }
        self.note(ev, all, sheet.clone(), links);
    }

    /// Lists a sheet: among all, and under each style its links name, once for each.
    fn note(&mut self, ev: &mut Evaluator<'_, '_>, all: &mut Vec<SheetRef>, sheet: SheetRef, links: Links) {
        if !ev.ctx.hold_bytes(KEY_BYTES) {
            return;
        }
        let named = [links.line, links.fill, links.text];
        for (at, id) in named.iter().enumerate() {
            let Some(id) = id else { continue };
            if named.iter().take(at).any(|before| *before == Some(*id)) || !ev.ctx.hold_bytes(KEY_BYTES) {
                continue;
            }
            self.by_link.entry(*id).or_default().push(sheet.clone());
        }
        all.push(sheet);
    }

    /// The sheets that can take a cell of `source`, each once: for a master shape the page shapes that stand for it, and for a style those whose links name it or a style based on it (every
    /// sheet, for the root style).
    pub(crate) fn of(&mut self, ev: &mut Evaluator<'_, '_>, source: &SheetRef) -> Rc<Vec<SheetRef>> {
        match source {
            SheetRef::Shape(master) => self.by_master.get(master).cloned().unwrap_or_default(),
            SheetRef::Style(0) => Rc::clone(&self.all),
            SheetRef::Style(id) => self.of_style(ev, *id),
            SheetRef::Document | SheetRef::Page(_) | SheetRef::Master(_) => Rc::new(Vec::new()),
        }
    }

    /// [`Heirs::of`] a style that is not the root: found once, a step for each style reached and each sheet listed.
    fn of_style(&mut self, ev: &mut Evaluator<'_, '_>, id: u32) -> Rc<Vec<SheetRef>> {
        if let Some(known) = self.of_style.get(&id) {
            return Rc::clone(known);
        }
        let mut styles: HashSet<u32> = HashSet::from([id]);
        let mut queue: VecDeque<u32> = VecDeque::from([id]);
        let mut out: Vec<SheetRef> = Vec::new();
        let mut known: HashSet<&SheetRef> = HashSet::new();
        'styles: while let Some(style) = queue.pop_front() {
            if !ev.steps(1) {
                break;
            }
            for child in self.based_on.get(&style).into_iter().flatten() {
                if styles.insert(*child) {
                    queue.push_back(*child);
                }
            }
            for sheet in self.by_link.get(&style).into_iter().flatten() {
                if !known.contains(sheet) {
                    if !ev.steps(1) || !ev.ctx.hold_bytes(KEY_BYTES) {
                        break 'styles;
                    }
                    known.insert(sheet);
                    out.push(sheet.clone());
                }
            }
        }
        let out = Rc::new(out);
        self.of_style.insert(id, Rc::clone(&out));
        out
    }
}

/// Whether a sheet no page holds (the document's, a style's, a master's and its shapes') can read one of `cells`, which were written on such sheets: one names the kind of sheet that was
/// written (`TheDoc!`, `Styles!`, `Masters[..]!`), or reads at run time, or takes a written style's cell. The listing of the sheets that name a page is brought to the state of `doc`, and no
/// page's graph is made and no cell worked out for the answer. → the answer, `true` when the budget or the memory ran out (so that the commit that follows is made and refuses in words), and the
/// steps it took.
pub fn read_off_the_pages(
    index: &mut ReaderIndex,
    doc: &Document,
    cells: &[(SheetRef, CellAddr)],
    budget: &Budget,
    options: EvalOptions,
) -> (bool, u64) {
    let mut ctx = EvalCtx::new(options, *budget);
    let read = {
        let mut ev = Evaluator::new(doc, &mut ctx);
        index.sync_links(&mut ev, doc);
        let named: HashSet<Target> = cells.iter().map(|(sheet, _)| Target::of(sheet)).collect();
        named.into_iter().any(|target| index.links.named_off_pages(target)) || taken_off_pages(&mut ev, cells)
    };
    crate::work::stepped(ctx.stats.steps);
    (read || ctx.stats.budget_exhausted || ctx.stats.memory_exhausted, ctx.stats.steps)
}

/// Whether a sheet no page holds takes one of `cells` by inheritance.
fn taken_off_pages(ev: &mut Evaluator<'_, '_>, cells: &[(SheetRef, CellAddr)]) -> bool {
    if !cells.iter().any(|(sheet, _)| matches!(sheet, SheetRef::Style(_))) {
        return false;
    }
    let mut heirs = Heirs::walk(ev, false);
    for (source, addr) in cells.iter().filter(|(sheet, _)| matches!(sheet, SheetRef::Style(_))) {
        let state = held(ev, source, addr);
        for heir in heirs.of(ev, source).iter() {
            if !ev.steps(1) {
                return false;
            }
            if heir != source && page_of(heir).is_none() && takes(ev, source, heir, addr, state).is_some() {
                return true;
            }
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use rdrawcraft_testkit::build::{DocBuilder, MasterBuilder, PageBuilder, ShapeBuilder, StyleBuilder};

    #[test]
    fn style_index_growth_requires_steps_and_bytes() {
        let doc = DocBuilder::new()
            .style(1, StyleBuilder::new().links(Some(0), Some(0), Some(0)))
            .style(2, StyleBuilder::new().links(Some(1), None, None))
            .build();
        for budget in [Budget::with_steps(0), Budget { steps: 10, bytes: 0 }, Budget::with_steps(1), Budget { steps: 10, bytes: KEY_BYTES }] {
            let mut ctx = EvalCtx::new(EvalOptions::default(), budget);
            let heirs = Heirs::walk(&mut Evaluator::new(&doc, &mut ctx), false);
            assert!(ctx.stats.budget_exhausted);
            assert!(heirs.based_on.is_empty(), "indexed parent links on a spent budget: {:?}", heirs.based_on);
            assert!(heirs.by_link.is_empty());
        }
        let mut ctx = EvalCtx::new(EvalOptions::default(), Budget::default());
        let heirs = Heirs::walk(&mut Evaluator::new(&doc, &mut ctx), false);
        assert!(heirs.based_on.get(&0).is_some_and(|children| children.contains(&1)));
        assert_eq!(heirs.based_on.get(&1).map(Vec::as_slice), Some([2].as_slice()));
        assert!(!ctx.stats.budget_exhausted);
    }

    #[test]
    fn master_cells_share_the_indexed_instances_after_the_walk() {
        let master = MasterBuilder::new().shape(ShapeBuilder::new(3));
        let page = PageBuilder::new().shape(ShapeBuilder::new(4).master(1)).shape(ShapeBuilder::new(5).master(1));
        let doc = DocBuilder::new().master(1, master).page(1, page).build();
        let mut ctx = EvalCtx::new(EvalOptions::default(), Budget::with_steps(12));
        let mut ev = Evaluator::new(&doc, &mut ctx);
        let mut heirs = Heirs::walk(&mut ev, true);
        let source = SheetRef::Shape(ShapeRef::top(Owner::Master(1), 0));
        let first = heirs.of(&mut ev, &source);
        assert_eq!(first.len(), 2);
        assert!(!ev.ctx.take_steps(13));
        let next = heirs.of(&mut ev, &source);
        assert!(Rc::ptr_eq(&first, &next), "another changed cell copied the same master's instances");
    }
}
