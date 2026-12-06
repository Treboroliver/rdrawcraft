//! The model: a page's cells, repaired into a tree and styled, become the pages, layers, shapes, outlines, fill and groups of a
//! [`Document`], the ShapeSheet, in two passes that each visit every cell once and charge it.
//!
//! * **The first pass** ([`walk`]) takes the cells parents first, in drawing order: it gives each its id (from 1 across the page and its groups, the ids of connectors reserved), its
//!   style and colours, its box with a collapsed container's expansion, and takes in the extent of the drawing, from which [`pages`] makes the tiles: the grid the page is,
//!   and the origin of the y flip.
//! * **The connectors** ([`edges`]) are made between the two, one after another in drawing order: each end placed on its shape's outline ([`ends`], [`perimeter`]) and glued, the
//!   rows the connectors add to the connection points of a shape ([`points`]) kept for the shape's turn, the route ([`route`]), the line ends ([`arrows`]) and the labels ([`labels`]). They
//!   are in `built` when the second pass reaches their parents, which take them as members, with the shapes of their labels after them.
//! * **The second pass** ([`shapes`]) takes them children first, so that a group holds its members when it is made: each vertex becomes a [`Shape`] whose cells are the frame
//!   ([`groups`] measures it in its group's frame), the look ([`fill`], [`outlines`]) and the locks ([`protect`]), with the layers' rows ([`layers`]) on the page's sheet.
//!
//! **The document starts as [`Document::empty`] with the root style of a new drawing**, which every shape is linked to, as the shapes of every other reader are, so that a cell no
//! reader writes reads the same default in each. Every cell, row and section is counted in bytes by the sizes of the model's own types as it is made ([`cost`]), and a shape that
//! would pass [`Limits::max_model_bytes`] is refused in words: no page of a million cells is built whole.
//!
//! **What a later task makes is a stub here** (the plan's PICTURES and STENCIL): [`images`] and [`stencil`] each count what they leave out in the temporary class
//! `drawio_not_read_yet`, by the construct it is, so that nothing is dropped without a count, even between tasks. The task that fills a stub replaces its module here by its own file and
//! removes its count. **The text and the data** are [`text`] and [`data`]: the label as the shape's text with its fields, the properties, links, tooltip and tags as rows and
//! cells, and the page's and the file's own data; what waits for the last page (a link to a page that comes later, the count of pages) is [`fixups`], made right when the file is read.

mod arrows;
#[cfg(kani)]
pub(super) mod charge_proofs;
mod cost;
mod data;
mod edges;
mod ends;
mod fill;
mod fixups;
mod groups;
mod kit;
mod labels;
mod layers;
mod lookup;
mod outlines;
mod pages;
mod perimeter;
mod placeholders;
mod points;
mod protect;
mod route;
mod shapes;
mod text;
mod walk;

use std::collections::HashMap;
use std::sync::Arc;

use rdrawcraft_doc::{Document, ForeignData, FormulaSlot, Sheet, Text};

pub(crate) use pages::{Names, page_name};

use crate::cells::{Graph, Role};
use crate::decode;
use crate::error::{DrawioError, shown};
use crate::file::{Mxfile, PageSettings, PageSource};
use crate::limits::Limits;
use crate::report::{NAME_CHARS, Reading, page_case, warn};
use crate::style::StyleCache;
use groups::Frame;
use kit::Forms;

/// The shapes a read builds, in the order their cells' pages come, and what it counts as it builds them.
pub(crate) struct Builder {
    /// Each distinct style text, parsed once for the whole read.
    styles: StyleCache,
    /// Each formula of an outline, parsed once.
    parsed: HashMap<String, FormulaSlot>,
    /// What the model holds, in bytes, against the budget of memory.
    tally: cost::Tally,
    /// The stand-ins, by name (S-R13).
    approx: Approx,
    /// The cells that turned on `glass`, `sketch`, `comic` and `rough`, in that order.
    effects: [u64; 4],
    /// What the stubs of later tasks left out.
    not_yet: NotYet,
    /// The name of the page being built, for the cases of a warning.
    label: String,
    /// The indexes of property lists that the placeholders of a page look names up in.
    lookups: lookup::Lookups,
    /// What waits for the last page: a link to a page that comes later, the count of pages.
    fixups: Vec<fixups::Fixup>,
    /// The pages read so far by the id the file gave them, with the name each has in the drawing: the first page of an id keeps it.
    page_names: HashMap<String, Arc<str>>,
}

/// What one page's shapes need to know of the page.
struct PageFacts<'a> {
    /// The page's place among the drawing's pages, from 0 (the connectors to route name it).
    position: u32,
    layout: pages::Layout,
    /// The page has more than one layer, so that each shape names its own.
    layered: bool,
    /// Shapes on a hidden sole layer carry its visibility because the page has no layer row.
    hidden_sole_layer: bool,
    /// The page's `shadow="1"`.
    shadow: bool,
    /// What the text of the page's shapes needs.
    text: TextFacts<'a>,
}

/// What the text and data of a page's shapes need to know of the page: its cells, for the ancestors a placeholder looks through, the file's `vars`, the page's name and place, and
/// whether its model has `math` on.
struct TextFacts<'a> {
    graph: &'a Graph,
    vars: &'a [(String, String)],
    /// The page's name in the drawing.
    name: &'a str,
    /// The page's place among the pages, from 1: what `%pagenumber%` shows.
    number: usize,
    /// How many pages the drawing has so far: what `%pagecount%` shows until the last page is read.
    count: usize,
    math: bool,
    /// The page's `id` in the drawing.
    page_id: u32,
}

/// A shape on its way to being made: what a stub of a later task may add to (its text, a picture) before it is put together.
struct ShapeOut {
    id: u32,
    sheet: Sheet,
    text: Option<Arc<Text>>,
    foreign: Option<Arc<ForeignData>>,
    /// The rows the cell's properties became, for the fields of its text.
    props: data::Props,
}

/// The counts of what each stub leaves out.
#[derive(Default)]
struct NotYet {
    images: u64,
    stencil: u64,
}

/// The most distinct stand-in names counted apart; the rest are counted together.
const MAX_APPROX_NAMES: usize = 256;

/// The stand-ins of a read, counted by the name of the shape they stand for.
#[derive(Default)]
struct Approx {
    names: HashMap<Box<str>, u64>,
    other: u64,
    count: u64,
}

impl Approx {
    /// Counts one stand-in for `name`, cut to the characters a case holds.
    fn add(&mut self, name: &str) {
        self.count = self.count.saturating_add(1);
        let cut = name.char_indices().nth(NAME_CHARS).and_then(|(i, _)| name.get(..i)).unwrap_or(name);
        if let Some(n) = self.names.get_mut(cut) {
            *n = n.saturating_add(1);
        } else if self.names.len() < MAX_APPROX_NAMES {
            self.names.insert(Box::from(cut), 1);
        } else {
            self.other = self.other.saturating_add(1);
        }
    }

    /// The `room` most frequent names with their counts, most first, then by name: each `name count`, the name escaped and cut.
    fn top(&self, room: usize) -> Vec<String> {
        let mut ranked: Vec<(&str, u64)> = self.names.iter().map(|(name, n)| (&**name, *n)).collect();
        ranked.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(b.0)));
        ranked.into_iter().take(room).map(|(name, n)| format!("{} {n}", shown(name, NAME_CHARS))).collect()
    }
}

/// How many names a warning names: the style's rule too (S-R6).
const TOP_NAMED: usize = crate::style::TOP_IGNORED;

/// Adds `count` to the warning `class` of the report with `cases` among its cases, as many as there is room for.
fn note_counted(reading: &mut Reading<'_>, class: &'static str, count: u64, cases: Vec<String>) {
    if count == 0 {
        return;
    }
    let max = reading.limits.max_cases;
    let noted = reading.report.warnings.entry(class).or_default();
    noted.count = noted.count.saturating_add(count);
    for case in cases {
        if noted.cases.len() < max {
            noted.cases.push(case);
        }
    }
}

impl Builder {
    /// A builder for a new drawing: the drawing gets the root style of a new one, which every shape is linked to.
    pub(crate) fn new(doc: &mut Document, limits: &Limits) -> Builder {
        if doc.styles.is_empty()
            && let Some(root) = Document::new_blank().styles.get(0)
        {
            doc.styles.push(root.clone());
        }
        Builder {
            styles: StyleCache::new(),
            parsed: HashMap::new(),
            tally: cost::Tally::new(limits.max_model_bytes),
            approx: Approx::default(),
            effects: [0; 4],
            not_yet: NotYet::default(),
            label: String::new(),
            lookups: lookup::Lookups::default(),
            fixups: Vec::new(),
            page_names: HashMap::new(),
        }
    }

    fn forms(&mut self) -> Forms<'_> {
        Forms::new(&mut self.parsed, &mut self.tally)
    }

    /// Notes that the page `source` is in the drawing under `name`, for the links that name it by the id the file gave it: the first page of an id keeps it. An id too long to be
    /// named by a link is not kept.
    fn note_page(&mut self, id: &str, name: &str) -> Result<(), DrawioError> {
        if id.len() > data::MAX_PAGE_ID || self.page_names.contains_key(id) {
            return Ok(());
        }
        self.tally.charge(cost::text_bytes(id.len()).saturating_add(cost::text_bytes(name.len())).saturating_add(64))?;
        self.page_names.insert(id.to_owned(), Arc::from(name));
        Ok(())
    }

    /// Puts what a shape waits for the last page to give (a page's name for a link, the count of pages) in the list, held to the memory of the model.
    fn wait_for(&mut self, page: u32, shape: u32, what: fixups::What) -> Result<(), DrawioError> {
        self.tally.charge(fixups::bytes(&what))?;
        self.fixups.push(fixups::Fixup { page, shape, what });
        Ok(())
    }

    /// Builds the page `page_id` of `doc` from the page `source` the walk of the file gave (M-PAGE, M-LAYER, M-SHAPE, M-GEO, M-FILL, M-GROUP): its shapes, its layers and its sheet.
    /// `file` is the file's own data, which the placeholders of the page look names up in.
    ///
    /// # Errors
    /// A refusal in words: the page's work or the model's memory is past its budget, or a page has more layers than a section holds rows.
    pub(crate) fn page(
        &mut self,
        doc: &mut Document,
        reading: &mut Reading<'_>,
        page_id: u32,
        source: &PageSource,
        file: &Mxfile,
    ) -> Result<(), DrawioError> {
        self.label = decode::page_label(source.name.as_deref(), source.position);
        self.lookups.new_page();
        let graph = &source.graph;
        let at = doc.pages.iter().position(|p| p.id == page_id);
        let name: String = at.and_then(|at| doc.pages.get(at)).map(|p| p.name.to_string()).unwrap_or_default();
        self.note_page(&source.id, &name)?;
        let walk = self.walk(reading, graph)?;
        let plan = self.plan_layers(reading, graph)?;
        let text = TextFacts {
            graph,
            vars: &file.vars,
            name: &name,
            number: at.map_or(0, |n| n.saturating_add(1)),
            count: doc.pages.len(),
            math: source.settings.math,
            page_id,
        };
        let mut facts = PageFacts {
            position: at.and_then(|n| u32::try_from(n).ok()).unwrap_or(u32::MAX),
            layout: pages::layout(&source.settings, &walk.bounds),
            layered: plan.section.is_some(),
            hidden_sole_layer: plan.hidden_sole_layer,
            shadow: source.settings.shadow,
            text,
        };
        let (top, connects) = self.build(reading, graph, &walk, &mut facts, &source.settings)?;
        self.page_level(&source.settings);
        let own = data::page(self, reading, graph)?;
        let Some(slot) = at.and_then(|at| doc.pages.get_mut(at)) else { return Ok(()) };
        let page = Arc::make_mut(slot);
        let mut sheet = pages::page_sheet(&page.sheet, &facts.layout);
        sheet.sections.extend(own);
        sheet.sections.extend(plan.section);
        sheet.fit_string_units();
        let (bytes, items) = cost::sheet(&sheet);
        reading.charge(crate::report::Unit::ModelItems, u64::try_from(items).unwrap_or(u64::MAX))?;
        self.tally.charge(bytes)?;
        page.sheet = Arc::new(sheet);
        page.shapes = rdrawcraft_doc::ShapeList::from_vec(top);
        page.connects = rdrawcraft_doc::Connects::from_vec(connects);
        Ok(())
    }

    /// The second pass: every vertex a shape, children first, and the shapes of the layers in order.
    fn build(
        &mut self,
        reading: &mut Reading<'_>,
        graph: &Graph,
        walk: &walk::Walk,
        facts: &mut PageFacts<'_>,
        settings: &PageSettings,
    ) -> Result<(Vec<Arc<rdrawcraft_doc::Shape>>, Vec<rdrawcraft_doc::Connect>), DrawioError> {
        let mut built: Vec<Option<Arc<rdrawcraft_doc::Shape>>> = walk::filled(graph.len(), None)?;
        let mut spliced: HashMap<usize, Vec<Arc<rdrawcraft_doc::Shape>>> = HashMap::new();
        let mut edges = edges::Page::new(walk.bounds);
        // The connectors first: the rows they add to the connection points of a shape are there when the shape is made.
        self.make_edges(reading, graph, walk, facts, (&mut built, &mut spliced), &mut edges)?;
        let initial = facts.layout;
        facts.layout = pages::layout(settings, &edges.bounds);
        // A label can extend the grid to the left or down. Only page-frame pins already built need moving:
        // vertices below use the final layout, and a group's members keep their local coordinates.
        let shift_x = (initial.origin.x - facts.layout.origin.x) / crate::geom::PX_PER_IN;
        let shift_y = facts.layout.height - initial.height + (facts.layout.origin.y - initial.origin.y) / crate::geom::PX_PER_IN;
        for id in walk.order.iter().rev() {
            reading.charge(crate::report::Unit::ModelCells, 1)?;
            let Some(cell) = graph.cell(*id) else { continue };
            let i = id.index();
            match cell.role {
                Role::Shape | Role::Port => {
                    let members = take_members(graph, *id, &mut built, &mut spliced);
                    let (Some(place), Some(Some(style)), Some(paints)) = (walk.places.get(i), walk.styles.get(i), walk.paints.get(i)) else {
                        // A cell below a connector: the connector pass made it its label, or counted it as left out.
                        continue;
                    };
                    let parent =
                        place.group.checked_sub(1).and_then(|g| walk.places.get(g as usize)).map(|g| Frame { rect: g.rect, rotation: g.rotation });
                    let connectors = graph.children(*id).iter().any(|k| graph.cell(*k).is_some_and(|c| c.role == Role::Connector));
                    let added = edges.take_added(i);
                    let input = shapes::Input { cell, cid: *id, style, paints: *paints, place: *place, parent, members, connectors, added };
                    let shape = self.make_shape(reading, input, facts)?;
                    if let Some(slot) = built.get_mut(i) {
                        *slot = Some(shape);
                    }
                }
                Role::Neither => {
                    let members = take_members(graph, *id, &mut built, &mut spliced);
                    spliced.insert(i, members);
                }
                Role::Connector if (shift_x != 0.0 || shift_y != 0.0) && walk.places.get(i).is_some_and(|p| p.group == 0) => {
                    for shape in built.get_mut(i).and_then(Option::as_mut).into_iter().chain(spliced.get_mut(&i).into_iter().flatten()) {
                        self.shift_edge_shape(reading, shape, shift_x, shift_y)?;
                    }
                }
                Role::Connector | Role::Label | Role::Layer | Role::Root | Role::Dropped => {}
            }
        }
        let mut top = Vec::new();
        for layer in graph.layers() {
            top.extend(take_members(graph, *layer, &mut built, &mut spliced));
        }
        Ok((top, edges.connects))
    }

    /// What a page holds besides its cells that a later task reads: its colour or picture behind. Its own data (the root cell's wrapper) is [`data::page`]'s.
    fn page_level(&mut self, settings: &PageSettings) {
        images::page(self, settings);
    }

    /// Notes a collapsed container that opens expanded.
    pub(super) fn note_expanded(&self, reading: &mut Reading<'_>, cell: &crate::cells::Cell) {
        let label = &self.label;
        reading.note_lazy(warn::CONTAINER_EXPANDED, || page_case(label, &cell.id));
    }

    /// Ends the read of the model: the keys the styles ignored, the stand-ins by name, the effects dropped, what the stubs left out and the bytes the model holds.
    ///
    /// # Errors
    /// The work of the last charge is past the read's budget.
    pub(crate) fn finish(mut self, doc: &mut Document, reading: &mut Reading<'_>, file: &Mxfile) -> Result<(), DrawioError> {
        // The file's own properties, and what waited for the last page (a link to a page that came later, the count of pages).
        data::vars(&mut self, reading, doc, file)?;
        let waiting = std::mem::take(&mut self.fixups);
        fixups::apply(doc, &waiting, &self.page_names, reading)?;
        let Builder { styles, approx, effects, not_yet, tally, .. } = self;
        styles.finish(reading)?;
        let room = TOP_NAMED.min(reading.limits.max_cases);
        note_counted(reading, warn::SHAPE_APPROXIMATED, approx.count, approx.top(room));
        let mut effect_cases: Vec<(&str, u64)> = ["glass", "sketch", "comic", "rough"].into_iter().zip(effects).filter(|(_, n)| *n > 0).collect();
        effect_cases.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(b.0)));
        note_counted(
            reading,
            warn::EFFECT_DROPPED,
            effects.iter().fold(0u64, |sum, n| sum.saturating_add(*n)),
            effect_cases.iter().map(|(name, n)| format!("{name} {n}")).collect(),
        );
        let stubs = [("images", not_yet.images), ("stencil", not_yet.stencil)];
        let total = stubs.iter().fold(0u64, |sum, (_, n)| sum.saturating_add(*n));
        note_counted(reading, warn::NOT_READ_YET, total, stubs.iter().filter(|(_, n)| *n > 0).map(|(name, n)| format!("{name} {n}")).collect());
        reading.report.model_bytes = tally.bytes();
        Ok(())
    }
}

/// The members a cell holds, taken from the shapes already made: its children that are shapes, in order, and the shapes of a child that is neither vertex nor edge, which is drawn
/// as nothing and hands its own to its parent where it stood.
fn take_members(
    graph: &Graph,
    id: crate::cells::CellId,
    built: &mut [Option<Arc<rdrawcraft_doc::Shape>>],
    spliced: &mut HashMap<usize, Vec<Arc<rdrawcraft_doc::Shape>>>,
) -> Vec<Arc<rdrawcraft_doc::Shape>> {
    let mut out = Vec::new();
    for child in graph.children(id) {
        let Some(cell) = graph.cell(*child) else { continue };
        match cell.role {
            Role::Shape | Role::Port => out.extend(built.get_mut(child.index()).and_then(Option::take)),
            // A connector, and after it the shapes of its labels.
            Role::Connector => {
                out.extend(built.get_mut(child.index()).and_then(Option::take));
                out.extend(spliced.remove(&child.index()).unwrap_or_default());
            }
            Role::Neither => out.extend(spliced.remove(&child.index()).unwrap_or_default()),
            _ => {}
        }
    }
    out
}

// ------------------------------------------------------------------------------------------------------------------------------------------------------------ the stubs

/// The pictures of shapes and the page's colour and picture behind (M-IMAGE). **A stub**: it counts the shapes that name a picture and the pages
/// that have a colour or a picture.
mod images {
    use super::outlines::Family;
    use super::{Builder, PageSettings, ShapeOut};
    use crate::cells::Cell;
    use crate::style::{Colour, Key, Spec, Style, colour};

    pub(super) fn write(b: &mut Builder, _out: &mut ShapeOut, _cell: &Cell, style: &Style) {
        if style.is_set(Key::Image) || Family::of(style.text(Key::Shape)) == Family::Image {
            b.not_yet.images = b.not_yet.images.saturating_add(1);
        }
    }

    /// A page's `background` is a colour that is not white and not `none`, or its `backgroundImage` names a page or a picture.
    pub(super) fn page(b: &mut Builder, settings: &PageSettings) {
        let coloured = settings
            .background
            .as_deref()
            .is_some_and(|text| !matches!(colour::parse(text), Some(Spec::Colour(c)) if c == Colour::WHITE) && text != "none");
        if coloured || settings.background_image_src.is_some() {
            b.not_yet.images = b.not_yet.images.saturating_add(1);
        }
    }
}

/// The inline stencils of shapes (M-STENCIL). **A stub**: it counts the shapes whose outline it does not read, and gives none, so that they are the box.
mod stencil {
    use super::Builder;
    use super::outlines::Path;
    use crate::style::Style;

    pub(super) fn outline(b: &mut Builder, _style: &Style) -> Option<Vec<Path>> {
        b.not_yet.stencil = b.not_yet.stencil.saturating_add(1);
        None
    }
}
