//! The names a formula finds a master or a style by (the last of gap F40).
//!
//! **The gap.** `Masters[Door]!`, `Styles!Callout!`, `USE("Door")`, `MASTERNAME()` and `NAME()` read the names of the masters and styles. A master or a style that is renamed, added or
//! taken away changes what those find, and no cell is written that a graph holds, so the cells kept the values they had: a formula that named a master a drop had brought stayed `#REF!`,
//! and one that named the old name of a renamed style went on reading it.
//!
//! **What is done.** [`PartNames::between`] compares the lists of masters and styles of two documents, and says which names find another master or style (or none) and which masters and
//! styles have other names. It costs a comparison by pointer where nothing changed. [`readers`] walks the sheets of the drawing for the cells whose formulas read what changed, held or
//! inherited, a step for each [`SEARCHED_PER_STEP`] bytes searched and a step a node of a formula that may matter, and [`crate::commit_changed_across`] works them out in the one commit
//! ([`crate::Changes::part_names`]). The walk is made only when a name changed.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::mem::{size_of, size_of_val};
use std::ops::{ControlFlow, Range};
use std::sync::Arc;

use rdrawcraft_doc::{CellAddr, Document, FormulaSlot, Lookup, Owner, Sheet, SheetRef, Source};
use rdrawcraft_formula::{Call, Expr, Formula, Index, Number, Qualifier};
use rdrawcraft_units::Unit;

use crate::affected::Reader;
use crate::changes::{SectionFormulas, each_formula};
use crate::eval::{Env, Evaluator};
use crate::fn_doc::{cut_suffix, master_of};
use crate::pages::Gathered;
use crate::recalc::walk_sheets_until;
use crate::rules::KEY_BYTES;

/// What the entry of a formula searched is charged, as accounted: a pointer and what it reads.
const SEARCH_BYTES: u64 = (size_of::<usize>() + size_of::<Uses>()) as u64;

/// The names an edit gave another reading: [`PartNames::between`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PartNames {
    /// The names (and `UniqueID`s) that find another master, or none, or find one where none was found.
    masters: BTreeSet<Arc<str>>,
    /// The names that find another style, or none, or find one where none was found.
    styles: BTreeSet<Arc<str>>,
    /// The `ID`s of the masters whose names changed, and of those added or taken away.
    renamed_masters: BTreeMap<u32, NameChange>,
    /// The same for the styles.
    renamed_styles: BTreeMap<u32, NameChange>,
}

/// The names a master or a style has, as far as a formula reads them.
type Names = [Option<Arc<str>>; 3];

/// Changes to the two names a call can return (including its fallback to the other name).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct NameChange {
    part: NameForms,
    instance: NameForms,
    membership: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct NameForms {
    local: bool,
    universal: bool,
}

impl NameChange {
    fn between(was: Option<&Names>, now: Option<&Names>) -> Self {
        fn selected(names: &Names) -> (&str, &str) {
            let [local, universal, _] = names;
            (local.as_deref().or(universal.as_deref()).unwrap_or(""), universal.as_deref().or(local.as_deref()).unwrap_or(""))
        }
        match (was.map(selected), now.map(selected)) {
            (Some((local, universal)), Some((next_local, next_universal))) => Self {
                part: NameForms { local: local != next_local, universal: universal != next_universal },
                instance: NameForms {
                    local: cut_suffix(local) != cut_suffix(next_local),
                    universal: cut_suffix(universal) != cut_suffix(next_universal),
                },
                membership: false,
            },
            _ => {
                let both = NameForms { local: true, universal: true };
                Self { part: both, instance: both, membership: true }
            }
        }
    }
}

/// The names of each part of a list, in the order of the list, with its `ID`.
fn masters_of(doc: &Document) -> impl Iterator<Item = (u32, Names)> + '_ {
    doc.masters.iter().map(|m| (m.id, [m.name.clone(), m.name_u.clone(), m.unique_id.clone()]))
}

fn styles_of(doc: &Document) -> impl Iterator<Item = (u32, Names)> + '_ {
    doc.styles.iter().map(|s| (s.id, [s.name.clone(), s.name_u.clone(), None]))
}

/// Which `ID` each name finds, the first of the list that has it, as the evaluator finds it (`names.rs`): `which` says the names of a part that the table is looked up by.
fn found(list: &[(u32, Names)], which: [bool; 3]) -> HashMap<Arc<str>, u32> {
    let mut table: HashMap<Arc<str>, u32> = HashMap::with_capacity(list.len());
    for (id, names) in list {
        for (name, wanted) in names.iter().zip(which) {
            if let (Some(name), true) = (name, wanted) {
                table.entry(Arc::clone(name)).or_insert(*id);
            }
        }
    }
    table
}

/// The names that find another `ID` in one table than in the other, in either.
fn moved(was: &HashMap<Arc<str>, u32>, now: &HashMap<Arc<str>, u32>, out: &mut BTreeSet<Arc<str>>) {
    out.extend(now.iter().filter(|(name, id)| was.get(*name) != Some(*id)).map(|(name, _)| Arc::clone(name)));
    out.extend(was.keys().filter(|name| !now.contains_key(*name)).map(Arc::clone));
}

/// The `ID`s whose names are others in one list than in the other, and those only one of them has. The first part of an `ID` is the one that counts.
fn renamed(was: &[(u32, Names)], now: &[(u32, Names)], out: &mut BTreeMap<u32, NameChange>) {
    let first = |list: &[(u32, Names)]| -> HashMap<u32, Names> {
        let mut by_id: HashMap<u32, Names> = HashMap::with_capacity(list.len());
        for (id, names) in list {
            by_id.entry(*id).or_insert_with(|| names.clone());
        }
        by_id
    };
    let (was, now) = (first(was), first(now));
    for (id, names) in &now {
        let before = was.get(id);
        if before != Some(names) {
            out.insert(*id, NameChange::between(before, Some(names)));
        }
    }
    for (id, names) in &was {
        if !now.contains_key(id) {
            out.insert(*id, NameChange::between(Some(names), None));
        }
    }
}

impl PartNames {
    /// Whether nothing was given another reading.
    pub fn is_empty(&self) -> bool {
        self.masters.is_empty() && self.styles.is_empty() && self.renamed_masters.is_empty() && self.renamed_styles.is_empty()
    }

    /// What `after` gave another reading than `before`: nothing for two documents whose masters and styles are the same ones with the same names, which costs a comparison by pointer of
    /// each (an edit of a master's or a style's cells keeps its names). At most [`rdrawcraft_doc::MAX_MASTERS`] masters and the styles of each are looked at.
    pub fn between(before: &Document, after: &Document) -> PartNames {
        let mut out = PartNames::default();
        let same_masters = before.masters.is_same_list_as(&after.masters)
            || (before.masters.len() == after.masters.len()
                && before
                    .masters
                    .iter()
                    .zip(after.masters.iter())
                    .all(|(a, b)| Arc::ptr_eq(a, b) || (a.id == b.id && a.name == b.name && a.name_u == b.name_u && a.unique_id == b.unique_id)));
        if !same_masters {
            let (was, now): (Vec<_>, Vec<_>) = (masters_of(before).collect(), masters_of(after).collect());
            // `Masters[..]` finds a master by `NameU` or `Name`; a theme's `USE` by `NameU` or `UniqueID`.
            moved(&found(&was, [true, true, false]), &found(&now, [true, true, false]), &mut out.masters);
            moved(&found(&was, [false, true, true]), &found(&now, [false, true, true]), &mut out.masters);
            renamed(&was, &now, &mut out.renamed_masters);
        }
        let same_styles = before.styles.is_same_list_as(&after.styles)
            || (before.styles.len() == after.styles.len()
                && before
                    .styles
                    .iter()
                    .zip(after.styles.iter())
                    .all(|(a, b)| Arc::ptr_eq(a, b) || (a.id == b.id && a.name == b.name && a.name_u == b.name_u)));
        if !same_styles {
            let (was, now): (Vec<_>, Vec<_>) = (styles_of(before).collect(), styles_of(after).collect());
            // `Styles!Name!` finds a style by its `NameU`.
            moved(&found(&was, [false, true, false]), &found(&now, [false, true, false]), &mut out.styles);
            renamed(&was, &now, &mut out.renamed_styles);
        }
        out
    }
}

/// What a formula reads of the names that changed.
#[derive(Clone, Debug, Default)]
struct Uses {
    /// A qualifier names a part whose lookup changed, or a dynamic evaluation may read such a name.
    named: bool,
    /// It calls `MASTERNAME` or `NAME` of the sheet it is worked out on.
    own_name: bool,
    /// Its static qualified calls in the walk's list, shared by every sheet that inherits the formula.
    qualified: Range<usize>,
    /// A sheet-returning call chooses a target at run time.
    dynamic_name: bool,
    /// It calls `USE` with a name of a master that finds another now.
    uses_master: bool,
    /// It calls `THEME`, which reads the master a `USE` of its sheet names.
    theme: bool,
}

impl Uses {
    fn any(&self) -> bool {
        self.named || self.own_name || !self.qualified.is_empty() || self.dynamic_name || self.uses_master || self.theme
    }
}

/// Whether the qualifiers name a master or a style by a name in `names`, with the arguments of the calls among them pushed to `stack`.
fn qualifiers_name<'a>(names: &PartNames, qualifiers: &'a [Qualifier], stack: &mut Vec<&'a Expr>) -> bool {
    let mut found = false;
    let mut styles = false;
    for q in qualifiers {
        match q {
            Qualifier::Path(segments) => {
                if styles {
                    // A numeric style qualifier changes its lookup only when the ID appears or disappears.
                    found |= match segments.as_slice() {
                        [s, id] if s.name.eq_ignore_ascii_case("Sheet") => {
                            id.name.parse().ok().and_then(|id| names.renamed_styles.get(&id)).is_some_and(|c| c.membership)
                        }
                        [s, ..] => names.styles.contains(&s.name),
                        [] => false,
                    };
                }
                styles = false;
                if let [one] = segments.as_slice() {
                    if one.name.eq_ignore_ascii_case("Masters") {
                        found |= match &one.index {
                            Some(Index::Name(name)) => names.masters.contains(name),
                            Some(Index::Number(n)) => names.masters.contains(n.to_string().as_str()),
                            None => false,
                        };
                    }
                    styles = one.index.is_none() && one.name.eq_ignore_ascii_case("Styles");
                }
            }
            Qualifier::Call { args, .. } => {
                styles = false;
                stack.extend(args.iter().flatten());
            }
        }
    }
    found
}

/// A qualified name call whose sheet can be located without executing a formula.
struct QualifiedName {
    path: Vec<Qualifier>,
    master_name: bool,
    /// None for a language computed at run time, which may read either form.
    universal: Option<bool>,
}

impl QualifiedName {
    fn changed(&self, ev: &mut Evaluator<'_, '_>, names: &PartNames, env: &Env) -> bool {
        let Ok(Some(target)) = ev.qualified(&self.path, env) else { return false };
        let change = match &target.sheet {
            SheetRef::Style(id) if !self.master_name => names.renamed_styles.get(id).map(|c| c.part),
            SheetRef::Master(id) if !self.master_name => names.renamed_masters.get(id).map(|c| c.part),
            SheetRef::Shape(at) if self.master_name && ev.steps(at.path.len()) => {
                master_of(ev, &target.sheet).and_then(|id| names.renamed_masters.get(&id)).map(|c| c.part)
            }
            SheetRef::Shape(at) if !self.master_name => ev
                .res
                .shape(at)
                .filter(|s| s.name.is_none() && s.name_u.is_none())
                .and_then(|s| s.master)
                .and_then(|id| names.renamed_masters.get(&id))
                .map(|c| c.instance),
            _ => None,
        };
        change.is_some_and(|c| match self.universal {
            Some(true) => c.universal,
            Some(false) => c.local,
            None => c.local || c.universal,
        })
    }
}

/// What one call reads of the names, besides its qualifiers.
fn call_uses(names: &PartNames, call: &Call, out: &mut Uses, qualified: &mut Vec<QualifiedName>, ev: &mut Evaluator<'_, '_>) {
    if call.is("MASTERNAME") || call.is("NAME") {
        if call.qualifiers.is_empty() {
            out.own_name = true;
        } else if call.qualifiers.iter().any(|q| matches!(q, Qualifier::Call { .. })) {
            out.dynamic_name = true;
        } else {
            let bytes = call.qualifiers.iter().fold(size_of::<QualifiedName>(), |total, q| {
                let segments = match q {
                    Qualifier::Path(s) => size_of_val(s.as_slice()),
                    _ => 0,
                };
                total.saturating_add(size_of::<Qualifier>()).saturating_add(segments)
            });
            if ev.ctx.hold_bytes(bytes as u64) {
                let universal = match call.args.first().and_then(Option::as_ref) {
                    None => Some(false),
                    Some(Expr::Number(Number::Measured { value, unit: Unit::Unitless, power: None })) => Some(value.trunc() == 750.0),
                    _ => None,
                };
                qualified.push(QualifiedName { path: call.qualifiers.clone(), master_name: call.is("MASTERNAME"), universal });
            }
        }
    }
    // These calls can read a part name from shape text or a caller's bindings, with no such reference in their tree.
    if call.is("EVALTEXT") {
        out.named |= matches!(call.args.as_slice(), [] | [None] | [Some(Expr::Ref(_))]);
    } else if call.is("EVALCELL") {
        out.named |= !call.args.len().is_multiple_of(2) && matches!(call.args.first(), Some(Some(Expr::Ref(_))));
    }
    if call.is("USE")
        && let Some(Some(Expr::Str(name) | Expr::Guid(name))) = call.args.first()
    {
        out.uses_master |= names.masters.contains(name);
    }
    out.theme |= call.is("THEME");
}

/// What a formula reads of the names, found by a walk of its tree with a stack of its own.
fn read_by(names: &PartNames, expr: &Expr, qualified: &mut Vec<QualifiedName>, ev: &mut Evaluator<'_, '_>) -> Uses {
    let mut out = Uses::default();
    let first = qualified.len();
    let mut stack: Vec<&Expr> = vec![expr];
    while let Some(e) = stack.pop() {
        match e {
            Expr::Ref(r) => out.named |= qualifiers_name(names, &r.qualifiers, &mut stack),
            Expr::Call(c) => {
                out.named |= qualifiers_name(names, &c.qualifiers, &mut stack);
                call_uses(names, c, &mut out, qualified, ev);
                stack.extend(c.args.iter().flatten());
            }
            Expr::Unary(_, x) | Expr::Percent(x) => stack.push(x),
            Expr::Binary(_, a, b) => {
                stack.push(a);
                stack.push(b);
            }
            Expr::Number(_) | Expr::Bool(_) | Expr::Str(_) | Expr::Color { .. } | Expr::Currency { .. } | Expr::Guid(_) => {}
        }
    }
    out.qualified = first..qualified.len();
    out
}

/// The words a formula's text holds, in any letter case, if it can read what changed: told by a scan of its bytes, without the tree.
fn words_of(names: &PartNames) -> Vec<&'static [u8]> {
    // A single prefilter word covers the two calls that evaluate another formula at run time.
    let mut out: Vec<&'static [u8]> = vec![b"eval"];
    if !names.masters.is_empty() {
        out.extend([b"masters".as_slice(), b"use", b"theme"]);
    }
    if !names.styles.is_empty() {
        out.push(b"styles");
    }
    if !names.renamed_masters.is_empty() || !names.renamed_styles.is_empty() {
        out.push(b"name");
    }
    out
}

fn holds_a_word(source: &str, words: &[&[u8]]) -> bool {
    words.iter().any(|word| source.as_bytes().windows(word.len()).any(|w| w.eq_ignore_ascii_case(word)))
}

/// The bytes of formula text searched for the words, and the places of formulas looked at, that one step pays for. The search is a look at bytes, far cheaper than the reading of a formula a
/// step stands for, and each formula is searched once for the walk, whatever the number of sheets that hold it; a walk of a drawing whose formulas read nothing of the names costs a few
/// steps for each hundred thousand bytes of its text.
const SEARCHED_PER_STEP: usize = 4096;

/// Sheet visits covered by one step, paid before the first visit of each batch, including formula-free sheets.
const SHEETS_PER_STEP: usize = 256;

/// What one walk of the drawing keeps from one sheet to the next.
struct Walk<'n> {
    names: &'n PartNames,
    words: Vec<&'static [u8]>,
    /// What each formula searched reads, by the allocation it is held in (the document holds it for the walk).
    searched: HashMap<usize, Uses>,
    qualified: Vec<QualifiedName>,
    /// The bytes searched and the places looked at that are not yet charged.
    unpaid: usize,
    sheets_left: usize,
    sections: SectionFormulas,
    /// The formulas of each master shape looked at that read something of the names.
    masters: HashMap<SheetRef, Arc<Vec<(CellAddr, Uses)>>>,
    /// Whether a style holds a formula that reads something of the names: only then are the cells a sheet holds as `Inh` asked for the formula a style gives them.
    styled: bool,
}

impl Walk<'_> {
    fn visit_sheet(&mut self, ev: &mut Evaluator<'_, '_>) -> bool {
        if ev.ctx.stats.budget_exhausted {
            return false;
        }
        if self.sheets_left == 0 {
            if !ev.steps(1) {
                return false;
            }
            self.sheets_left = SHEETS_PER_STEP;
        }
        self.sheets_left -= 1;
        true
    }

    /// Resolve the static calls on the sheet evaluating the cell, including a master's rebinding of Sheet.<id>.
    fn qualified_changed(&self, ev: &mut Evaluator<'_, '_>, sheet: &SheetRef, addr: &CellAddr, range: Range<usize>) -> bool {
        if range.is_empty() || !ev.steps(1) {
            return false;
        }
        let Some(res) = ev.res.resolve(sheet, addr) else { return false };
        let env = Env::new(res.on, res.rebind);
        let Some(calls) = self.qualified.get(range) else { return false };
        for call in calls {
            if ev.ctx.stats.budget_exhausted {
                break;
            }
            if call.changed(ev, self.names, &env) {
                return true;
            }
        }
        false
    }

    /// What one formula reads: nothing, and no walk of its tree, for a text that holds none of the words.
    fn scan(&mut self, ev: &mut Evaluator<'_, '_>, formula: &Arc<Formula>) -> Uses {
        if ev.ctx.stats.budget_exhausted {
            return Uses::default();
        }
        self.unpaid = self.unpaid.saturating_add(1);
        let at = Arc::as_ptr(formula) as usize;
        let known = self.searched.get(&at).cloned();
        let uses = match known {
            Some(uses) => uses,
            None => {
                self.unpaid = self.unpaid.saturating_add(formula.source.len());
                let uses = match &formula.ast {
                    Ok(expr) if holds_a_word(&formula.source, &self.words) && ev.work(formula.source.len()) && ev.steps(expr.node_count()) => {
                        read_by(self.names, expr, &mut self.qualified, ev)
                    }
                    _ => Uses::default(),
                };
                if ev.ctx.hold_bytes(SEARCH_BYTES) {
                    self.searched.insert(at, uses.clone());
                }
                uses
            }
        };
        let due = self.unpaid / SEARCHED_PER_STEP;
        if due > 0 {
            self.unpaid %= SEARCHED_PER_STEP;
            // A budget this spends is read by the caller from the evaluator (`stats.budget_exhausted`).
            let _ = ev.steps(due);
        }
        uses
    }

    /// The formulas the sheet is worked out by that read something of the names: those it holds, those its `Inh` cells take from a style, and those of its master shape that it holds no cell of
    /// or holds as `Inh`, each with its cell and what it reads.
    fn formulas_of(&mut self, ev: &mut Evaluator<'_, '_>, sheet: &SheetRef, data: &Sheet) -> Vec<(CellAddr, Uses)> {
        let mut out: Vec<(CellAddr, Uses)> = Vec::new();
        let mut inherited: Vec<CellAddr> = Vec::new();
        let mut sections = std::mem::take(&mut self.sections);
        each_formula(data, &mut sections, |addr, formula| match formula {
            Some(formula) => {
                let uses = self.scan(ev, formula);
                if uses.any() {
                    out.push((addr.clone(), uses));
                }
            }
            None if self.styled && ev.steps(1) && ev.ctx.hold_bytes(KEY_BYTES) => inherited.push(addr.clone()),
            None => {}
        });
        self.sections = sections;
        // The formulas a style gives; those a master shape gives are the master shape's, below.
        let inherited_bytes = (inherited.len() as u64).saturating_mul(KEY_BYTES);
        for addr in inherited {
            if ev.ctx.stats.budget_exhausted {
                break;
            }
            let Some(found) = ev.res.resolve(sheet, &addr) else { continue };
            if matches!(found.formula.source, Source::Style { .. })
                && let Some(cell) = found.formula.cell
                && let FormulaSlot::Local(formula) = &cell.formula
            {
                let uses = self.scan(ev, formula);
                if uses.any() {
                    out.push((addr, uses));
                }
            }
        }
        ev.ctx.release_bytes(inherited_bytes);
        let SheetRef::Shape(at) = sheet else { return out };
        if !matches!(at.owner, Owner::Page(_)) {
            return out;
        }
        let Ok(Some(step)) = ev.res.master_step(at) else { return out };
        let master = SheetRef::Shape(step.shape);
        let cells = match self.masters.get(&master) {
            Some(known) => Arc::clone(known),
            None => {
                let found = ev.res.sheet(&master).map(|shape| self.own_formulas(ev, shape)).unwrap_or_default();
                let found = Arc::new(found);
                self.masters.insert(master, Arc::clone(&found));
                found
            }
        };
        // A step for each cell of the master shape looked at, before it is.
        if !ev.steps(cells.len()) {
            return out;
        }
        out.extend(
            cells
                .iter()
                .filter(|(addr, _)| match ev.res.lookup(data, addr) {
                    Lookup::Missing => true,
                    Lookup::Found(cell) => matches!(cell.formula, FormulaSlot::Inherit),
                    Lookup::Deleted => false,
                })
                .cloned(),
        );
        out
    }

    /// The formulas a master shape holds itself that read something of the names.
    fn own_formulas(&mut self, ev: &mut Evaluator<'_, '_>, data: &Sheet) -> Vec<(CellAddr, Uses)> {
        let mut out: Vec<(CellAddr, Uses)> = Vec::new();
        let mut sections = std::mem::take(&mut self.sections);
        each_formula(data, &mut sections, |addr, formula| {
            let Some(formula) = formula else { return };
            let uses = self.scan(ev, formula);
            if uses.any() {
                out.push((addr.clone(), uses));
            }
        });
        self.sections = sections;
        out
    }
}

/// Whether `MASTERNAME()` or `NAME()` of `sheet` can read a name that changed: the sheet of such a master or style, a shape of such a master, or a shape of a page that is, or is in, an
/// instance of one.
fn about_a_renamed_part(ev: &mut Evaluator<'_, '_>, names: &PartNames, sheet: &SheetRef) -> bool {
    match sheet {
        SheetRef::Style(id) => names.renamed_styles.contains_key(id),
        SheetRef::Master(id) => names.renamed_masters.contains_key(id),
        SheetRef::Shape(at) => match at.owner {
            Owner::Master(id) => names.renamed_masters.contains_key(&id),
            Owner::Page(_) => {
                if !ev.steps(at.path.len()) {
                    return false;
                }
                (1..=at.path.len()).any(|k| {
                    let above = at.path.get(..k).map(|path| rdrawcraft_doc::ShapeRef { owner: at.owner, path: path.to_vec() });
                    above
                        .and_then(|above| ev.res.shape(&above))
                        .and_then(|shape| shape.master)
                        .is_some_and(|id| names.renamed_masters.contains_key(&id))
                })
            }
        },
        SheetRef::Document | SheetRef::Page(_) => false,
    }
}

/// The cells whose formulas read a name that changed, on every sheet of the drawing, each once and in the order of a walk. The walk ends where the budget or the memory runs out.
pub(crate) fn readers(ev: &mut Evaluator<'_, '_>, names: &PartNames) -> Vec<Reader> {
    let doc = ev.doc;
    let mut walk = Walk {
        names,
        words: words_of(names),
        searched: HashMap::new(),
        qualified: Vec::new(),
        unpaid: 0,
        sheets_left: 0,
        sections: SectionFormulas::default(),
        masters: HashMap::new(),
        styled: false,
    };
    // Whether a style gives a formula that reads the names is found before the walk meets a sheet that takes one from it.
    for style in doc.styles.iter() {
        if !walk.visit_sheet(ev) {
            return Vec::new();
        }
        if !walk.own_formulas(ev, &style.sheet).is_empty() {
            walk.styled = true;
            break;
        }
    }
    let mut gathered = Gathered::default();
    // Exhaustion is reported by the evaluator to the caller; the traversal itself stops here.
    let _ = walk_sheets_until(doc, &mut |sheet, data, addressable| {
        if !walk.visit_sheet(ev) {
            return ControlFlow::Break(());
        }
        // A sheet whose `ID` an earlier one has is not addressable.
        if !addressable {
            return ControlFlow::Continue(());
        }
        let cells = walk.formulas_of(ev, sheet, data);
        if ev.ctx.stats.budget_exhausted {
            return ControlFlow::Break(());
        }
        if cells.is_empty() {
            return ControlFlow::Continue(());
        }
        let uses_master = cells.iter().any(|(_, uses)| uses.uses_master);
        let about = cells.iter().any(|(_, uses)| uses.own_name) && about_a_renamed_part(ev, names, sheet);
        let renamed_any = !names.renamed_masters.is_empty() || !names.renamed_styles.is_empty();
        for (addr, uses) in cells {
            let reads = uses.named
                || uses.uses_master
                || (uses.theme && uses_master)
                || (uses.own_name && about)
                || (renamed_any && (uses.dynamic_name || walk.qualified_changed(ev, sheet, &addr, uses.qualified)));
            if reads && !gathered.add(ev, (sheet.clone(), addr)) {
                return ControlFlow::Break(());
            }
        }
        ControlFlow::Continue(())
    });
    gathered.into_cells()
}
