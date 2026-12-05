//! How the open text editor looks (the 0.2.5 plan's G8): **the text is edited where the shape shows it, as the shape shows it.**
//!
//! **What is drawn.** The renderer lays the text out and draws it ([`Renderer::shape_text`], [`Renderer::render_text`]) with the code that draws the page, in the shape's own faces,
//! sizes, colours, alignment, margins and bullets, in the shape's text block. So what is typed stands where, and looks as, the label that is committed from it. The characters
//! shown while typing are those of the drawing as it will be once they are sent, made on a copy (`preview`), so that a block sized from its text is that size while typing. Under
//! the editor the page is drawn again across both the committed label and the upright edit, with that shape's text left out.
//!
//! **The text edit is egui's** (the caret, selection and keys, Left and Right by the screen for right-to-left text, an input method's composition), given a galley whose rows and
//! characters stand where the renderer put them (`galley`), with letters that are never seen. A caret in it is where the drawn text has the character.
//!
//! **Look** (owner, 2026-11-27: RDrawCraft's colours): the selection is pale blue behind the text, the caret teal, and the text block has a dotted teal outline. The window draws no
//! box over the shape. A shape or block turned on the page is edited upright over its middle.
//!
//! **After the edit ends** the page's new picture comes from a thread of its own, so the committed text is drawn over the block until that picture is on the screen (`Linger`): the
//! first frame after Escape or a click on the page already shows the new text.

use std::borrow::Cow;
use std::ops::RangeInclusive;
use std::sync::Arc;
use std::time::Duration;

use rdrawcraft_engine::Session;
use rdrawcraft_engine::doc::Document;
use rdrawcraft_engine::draw::{set_text_range, shown_text_view};
use rdrawcraft_engine::measure::SharedFonts;
use rdrawcraft_render::{Laid, Limits, Renderer, ShapeText, View};
use egui::text::{LayoutJob, TextFormat};
use egui::{Color32, ColorImage, Context, Galley, Painter, Pos2, Rect, Shape, Stroke, TextureHandle, TextureOptions, Ui, pos2, vec2};
use kurbo::{Affine, Point, Rect as PaperRect};

use super::Cx;
use super::bidi_text::{self, EditorLook};
use super::text::{NewBox, changed_range, is_storable, storable};
use crate::canvas::page_drawing::PageFrame;
use crate::theme::Tokens;

/// The longest side of a picture the editor draws, in device pixels, whatever the graphics back end takes.
const MOST_SIDE_PX: f32 = 4096.0;
/// How far past what it covers the page under the editor is drawn, in points.
const UNDER_MARGIN: f32 = 6.0;
/// The time the page under the editor is drawn in, on the window's own thread: a page too large for it is drawn as far as it gets, and a window is never held for long.
const UNDER_TIME: Duration = Duration::from_millis(200);
/// The distance between the dots of the text block's outline and a dot's radius, in points.
const DOT_SPACING: f32 = 4.0;
const DOT_RADIUS: f32 = 1.0;
/// At four points per dot this covers a 16K-point visible perimeter.
const MAX_OUTLINE_DOTS: usize = 4096;
/// A run lighter than this (relative luminance, 0 to 1) is drawn dark where it is selected, so that it reads on the pale blue.
const LIGHT: f32 = 0.55;

/// What an editor edits: a shape's text, or the text of a box that will be made when the edit ends.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Target {
    Shape { page: u32, id: u32 },
    New { page: u32, new: NewBox },
}

impl Target {
    fn page(&self) -> u32 {
        match self {
            Target::Shape { page, .. } | Target::New { page, .. } => *page,
        }
    }
}

/// What a drawing and a layout are made from: which drawing and which of its revisions, what is edited, and the characters in the editor.
#[derive(Clone, PartialEq)]
struct Key {
    generation: u64,
    revision: u64,
    target: Target,
    text: String,
}

/// The text of the editor laid out, the drawing it belongs to, and where it stands.
#[derive(Clone)]
pub(super) struct Placed {
    pub doc: Arc<Document>,
    pub text: ShapeText,
    /// Takes the block's frame to the page's paper inches, upright: the shape's own transform, or the block upright about its middle when that is turned.
    pub upright: Affine,
    /// The current block and lines in the block's own frame.
    extent: PaperRect,
    /// The ink and block already in the page picture, before this edit, in paper inches.
    original: Option<PaperRect>,
}

impl Placed {
    /// The block on the screen: its top left corner, and its size in points.
    pub fn block(&self, cx: &Cx) -> Rect {
        let (w, h) = self.text.size;
        let top_left = self.upright * Point::new(0.0, h);
        let ppi = cx.view.scale();
        Rect::from_min_size(cx.screen_at((top_left.x, top_left.y)), vec2((w * ppi) as f32, (h * ppi) as f32))
    }

    /// Redrawing the page here removes the old label even when the upright editor has moved or shrunk.
    fn covered(&self) -> PaperRect {
        let edit = self.upright.transform_rect_bbox(self.extent);
        self.original.map_or(edit, |original| original.union(edit))
    }
}

/// The block and every line, including overflow, in the block's frame (paper inches, y up).
fn extent(text: &ShapeText) -> PaperRect {
    let (w, h) = text.size;
    let mut out = PaperRect::new(0.0, 0.0, w, h);
    for line in &text.laid.lines {
        let bullet = line.bullet.as_ref().and_then(|b| b.glyphs.first()).map_or(line.x, |g| g.x.min(line.x));
        let slack = line.height / 2.0;
        let row = PaperRect::new(bullet - slack, line.bottom - slack, line.x + line.width + slack, line.top + slack);
        if row.is_finite() {
            out = out.union(row);
        }
    }
    out
}

/// A transform that is only a move (paper inches to paper inches): the block stands upright on the page.
fn is_upright(a: Affine) -> bool {
    let [a, b, c, d, ..] = a.as_coeffs();
    (a - 1.0).abs() < 1.0e-6 && b.abs() < 1.0e-6 && c.abs() < 1.0e-6 && (d - 1.0).abs() < 1.0e-6
}

/// The upright form of a block's transform: itself when it only moves the block, else the block about the same middle, upright.
fn upright(to_paper: Affine, (w, h): (f64, f64)) -> Affine {
    if is_upright(to_paper) {
        return to_paper;
    }
    let middle = to_paper * Point::new(w / 2.0, h / 2.0);
    Affine::translate((middle.x - w / 2.0, middle.y - h / 2.0))
}

/// What a picture was drawn from: the drawing and text, its device pixels, destination on screen and raster transform, and whether the editor supplies the label.
type Of = (Key, [u32; 4], Rect, Affine, bool);

/// A picture the editor drew, kept while what it was drawn from stays the same.
struct Drawn {
    of: Of,
    texture: TextureHandle,
    /// Where it lies, in points.
    rect: Rect,
}

/// A patch of the page. The open editor also needs the shapes in front of its text on a separate texture.
#[derive(Default)]
struct PagePatch {
    under: Option<Drawn>,
    foreground: Option<Drawn>,
}

/// The committed text, drawn over its block until the page's picture of it is on the screen.
struct Linger {
    generation: u64,
    page: u32,
    /// The revision of the commit: a picture of it or a later one has the text.
    revision: u64,
    /// What the editor covered on the page, in paper inches.
    covered: PaperRect,
    id: u32,
    /// The drawing at the revision it is drawn from, taken once for each revision.
    shown: Option<(u64, Arc<Document>)>,
    patch: PagePatch,
}

/// What the editor draws with, and what it drew.
#[derive(Default)]
pub(super) struct TextCanvas {
    /// The renderer, and whether it has the faces the window shares (else the bundled ones, for as long as the shared ones are being read).
    renderer: Option<(bool, Box<Renderer>)>,
    /// The layout of what the editor holds, or why there is none (a block that is not a number).
    placed: Option<(Key, Option<Placed>)>,
    layer: Option<Drawn>,
    /// The background of the text's block (`TextBkgnd`), drawn under the selection, when it has one.
    background: Option<Drawn>,
    patch: PagePatch,
    linger: Option<Linger>,
}

/// What the editor needs of the window to draw: the faces, the drawing and which drawing it is.
pub(super) struct Source<'a> {
    pub session: &'a Session,
    pub fonts: Option<&'a SharedFonts>,
    pub generation: u64,
}

impl TextCanvas {
    /// The renderer, with the shared faces once they are read. It is made when first needed and never waits for the faces.
    fn renderer(&mut self, fonts: Option<&SharedFonts>) -> &mut Renderer {
        let shared = fonts.and_then(SharedFonts::try_get);
        let fresh = match &self.renderer {
            Some((has_shared, _)) => !*has_shared && shared.is_some(),
            None => true,
        };
        if fresh {
            let mut renderer = match &shared {
                Some(db) => Renderer::with_shared_fonts(Arc::clone(db)),
                None => Renderer::new(),
            };
            renderer.set_limits(Limits { frame_time: Some(UNDER_TIME), ..Limits::default() });
            self.renderer = Some((shared.is_some(), Box::new(renderer)));
            // Pictures and layouts made with other faces are made again.
            self.forget_open();
            if let Some(linger) = &mut self.linger {
                linger.patch = PagePatch::default();
                linger.shown = None;
            }
        }
        let (_, renderer) = self.renderer.get_or_insert_with(|| (false, Box::new(Renderer::new())));
        renderer
    }

    /// The layout of `text` typed into `target`, made when what it comes from has changed.
    pub fn lay_out(&mut self, source: &Source, target: Target, text: &str) -> Option<&Placed> {
        let key = Key { generation: source.generation, revision: source.session.revision(), target, text: text.to_owned() };
        // The faces come first: a renderer made again forgets the layouts of the one before.
        self.renderer(source.fonts);
        if self.placed.as_ref().is_none_or(|(of, _)| *of != key) {
            let original = self
                .placed
                .as_ref()
                .filter(|(of, _)| of.generation == key.generation && of.revision == key.revision && of.target == target)
                .and_then(|(_, placed)| placed.as_ref()?.original);
            let made = preview(source.session, target, text).and_then(|(doc, id)| {
                let renderer = self.renderer(source.fonts);
                let text = renderer.shape_text(&doc, target.page(), id)?;
                let upright = upright(text.to_paper, text.size);
                let local = extent(&text);
                let original = match (&doc, target) {
                    (Cow::Borrowed(_), _) => Some(text.to_paper.transform_rect_bbox(local)),
                    // Typing can replace the label before its first layout. Read the committed layout once in that case.
                    (_, Target::Shape { page, id }) => original.or_else(|| {
                        let old = renderer.shape_text(source.session.document()?, page, id)?;
                        Some(old.to_paper.transform_rect_bbox(extent(&old)))
                    }),
                    (_, Target::New { .. }) => None,
                }
                .filter(|rect| rect.is_finite());
                Some(Placed { doc: Arc::new(doc.into_owned()), text, upright, extent: local, original })
            });
            self.placed = Some((key, made));
        }
        self.placed.as_ref().and_then(|(_, placed)| placed.as_ref())
    }

    /// Whether the text of an editor just closed is still drawn over its block.
    pub fn lingers(&self) -> bool {
        self.linger.is_some()
    }

    /// The layout last made.
    pub fn placed(&self) -> Option<&Placed> {
        self.placed.as_ref().and_then(|(_, placed)| placed.as_ref())
    }

    /// Discards the active layout and its pictures while preserving any committed ink waiting for the page.
    pub fn forget_open(&mut self) {
        (self.placed, self.layer, self.background, self.patch) = (None, None, None, PagePatch::default());
    }

    /// A change of drawing or page discards both the open editor and any ink still waiting for a picture.
    pub fn forget(&mut self) {
        self.forget_open();
        self.linger = None;
    }

    /// The editor closed and its text was sent as the revision `revision` of the drawing: the text is drawn over the block until the page's picture of it arrives.
    pub fn linger(&mut self, generation: u64, page: u32, revision: u64, id: u32) {
        if let Some(placed) = self.placed() {
            let covered = placed.covered();
            // Any number of commits before the picture arrives needs just one region, redrawn from the latest document.
            let previous = self.linger.take().filter(|old| old.generation == generation && old.page == page);
            let (covered, patch) = match previous {
                Some(old) => (old.covered.union(covered), old.patch),
                None => (covered, PagePatch::default()),
            };
            self.linger = Some(Linger { generation, page, revision, covered, id, shown: None, patch });
        }
        self.forget_open();
    }
}

/// The drawing as it will be once `text` is sent, and the shape that holds it there: the session's drawing itself when the text changes nothing. `None` when there is no drawing, or
/// the drawing cannot take the text.
fn preview<'a>(session: &'a Session, target: Target, text: &str) -> Option<(Cow<'a, Document>, u32)> {
    let doc = session.document()?;
    match target {
        Target::Shape { page, id } => {
            let view = shown_text_view(doc, page, id)?;
            if let Some((start, end, change)) = changed_range(&view.chars, &storable(text)) {
                let mut copy = doc.clone();
                // A refused change displays the committed drawing.
                if set_text_range(&mut copy, page, id, start, end, &change).is_ok() {
                    return Some((Cow::Owned(copy), id));
                }
            }
            Some((Cow::Borrowed(doc), id))
        }
        Target::New { page, new } => {
            let (copy, id) = session.preview_text_box(page, (new.x, new.y), (new.width, new.height), &storable(text))?;
            Some((Cow::Owned(copy), id))
        }
    }
}

/// The relative luminance of a colour, 0 to 1.
fn luminance(r: u8, g: u8, b: u8) -> f32 {
    let channel = |v: u8| f32::from(v) / 255.0;
    0.2126 * channel(r) + 0.7152 * channel(g) + 0.0722 * channel(b)
}

/// One row of the galley: the characters `start..end` of the editor's text, whether a line break ends it, and the laid line it stands on.
struct RowSpec {
    start: usize,
    end: usize,
    newline: bool,
    line: usize,
}

/// The rows of the editor's characters `chars`, one for each laid line they are on, in order. `laid` gives the laid character of the editor's character `i`.
fn rows_of(chars: &[char], laid: &dyn Fn(usize) -> usize, starts: &[usize]) -> Vec<RowSpec> {
    // The last line that starts at or before the laid character.
    let line_of = |at: usize| starts.partition_point(|start| *start <= at).saturating_sub(1);
    let mut rows = Vec::new();
    let (mut start, mut on) = (0usize, None::<usize>);
    for (i, c) in chars.iter().enumerate() {
        if *c == '\n' {
            rows.push(RowSpec { start, end: i, newline: true, line: on.unwrap_or_else(|| line_of(laid(i))) });
            (start, on) = (i + 1, None);
            continue;
        }
        let line = line_of(laid(i));
        match on {
            Some(was) if was != line => {
                rows.push(RowSpec { start, end: i, newline: false, line: was });
                (start, on) = (i, Some(line));
            }
            _ => on = Some(line),
        }
    }
    rows.push(RowSpec { start, end: chars.len(), newline: false, line: on.unwrap_or_else(|| line_of(laid(chars.len()))) });
    rows
}

/// What draws one laid character: the cluster of glyphs it is part of, from `left` to `right` along the block, the cluster's characters, and whether the glyphs are light.
#[derive(Clone, Copy)]
struct Drawing {
    left: f64,
    right: f64,
    first: usize,
    count: usize,
    light: bool,
}

/// What draws each laid character of a line, by its place among the line's characters: one walk of the line's glyphs.
fn drawings(line: &rdrawcraft_render::Line) -> Vec<Option<Drawing>> {
    let from = line.chars.start;
    let mut out: Vec<Option<Drawing>> = vec![None; line.chars.len()];
    for run in &line.runs {
        let light = luminance(run.color.r, run.color.g, run.color.b) > LIGHT;
        for glyph in &run.glyphs {
            let (left, right) = (glyph.x, glyph.x + glyph.advance);
            for at in glyph.chars.start.max(from)..glyph.chars.end.min(line.chars.end) {
                let Some(slot) = out.get_mut(at - from) else { continue };
                *slot = Some(match *slot {
                    // The glyphs of one cluster (a letter and its marks) are one box.
                    Some(held) => Drawing { left: held.left.min(left), right: held.right.max(right), ..held },
                    None => Drawing { left, right, first: glyph.chars.start, count: glyph.chars.len().max(1), light },
                });
            }
        }
    }
    out
}

/// Where each character of a row stands along the block, `(left, right)` in paper inches, and whether it is drawn light: its share of the cluster of glyphs that draws it; a
/// character with no glyph (a tab, a space at a wrap) takes the room to the next that has one.
fn boxes(line: &rdrawcraft_render::Line, row: &[char], laid: &dyn Fn(usize) -> usize, first: usize) -> Vec<(f64, f64, bool)> {
    let drawn = drawings(line);
    let rtl = |c: char| bidi_text::is_right_to_left(c) || (line.rtl && !c.is_alphanumeric());
    let found: Vec<Option<(f64, f64, bool)>> = row
        .iter()
        .enumerate()
        .map(|(k, c)| {
            if !is_storable(*c) {
                return None;
            }
            let at = laid(first + k);
            let d = drawn.get(at.checked_sub(line.chars.start)?).copied().flatten()?;
            let width = (d.right - d.left) / d.count as f64;
            let j = at.saturating_sub(d.first) as f64;
            // A right-to-left letter's characters run from the right of the cluster.
            let x = if rtl(*c) { d.right - (j + 1.0) * width } else { d.left + j * width };
            Some((x, x + width, d.light))
        })
        .collect();
    // For each character, the next one after it that is drawn.
    let mut next = vec![None; found.len()];
    let mut after = None;
    for (slot, found) in next.iter_mut().zip(&found).rev() {
        *slot = after;
        after = found.map(|(l, r, _)| (l, r)).or(after);
    }
    let mut out = Vec::with_capacity(row.len());
    let mut edge = if line.rtl { line.x + line.width } else { line.x };
    let mut omitted = 0;
    let mut trailing = edge;
    for ((slot, next), &c) in found.into_iter().zip(next).zip(row) {
        if !is_storable(c) {
            omitted += 1;
            continue;
        }
        let (left, right, light) = slot.unwrap_or_else(|| {
            let (left, right) = match next {
                Some((l, r)) if line.rtl => (r.min(edge).max(l.min(r)), edge.max(r)),
                Some((l, _)) => (edge, l.max(edge)),
                None => (edge, edge),
            };
            (left, right, false)
        });
        edge = if line.rtl { left } else { right };
        let (leading, after) = if rtl(c) { (right, left) } else { (left, right) };
        trailing = after;
        out.extend(std::iter::repeat_n((leading, leading, false), omitted));
        omitted = 0;
        out.push((left, right, light));
    }
    out.extend(std::iter::repeat_n((trailing, trailing, false), omitted));
    out
}

/// What the galley of the editor holds besides egui's: which of its characters are drawn light.
pub(super) struct Layout {
    pub galley: Arc<Galley>,
    pub light: Arc<[bool]>,
}

/// The galley of the editor's text `text`: rows and characters where `placed` has them, in points from the block's top left corner, `ppi` points to a paper inch.
pub(super) fn galley(ui: &Ui, text: &str, placed: &Placed, look: Option<&EditorLook>, ppi: f32, unseen: Color32) -> Layout {
    let chars: Vec<char> = text.chars().collect();
    // The laid characters are those of the text that is sent (`storable`): a character it leaves out stands where the next one does.
    let mut sent = Vec::with_capacity(chars.len() + 1);
    let mut n = 0usize;
    for c in &chars {
        sent.push(n);
        n += usize::from(is_storable(*c));
    }
    sent.push(n);
    let map = &placed.text.chars;
    let laid = |i: usize| sent.get(i).and_then(|s| map.get(*s)).or(map.last()).copied().unwrap_or(0);
    let lines = &placed.text.laid.lines;
    let starts: Vec<usize> = lines.iter().map(|l| l.chars.start).collect();
    let height = placed.text.size.1;
    let specs = rows_of(&chars, &laid, &starts);
    let format = TextFormat { color: unseen, ..TextFormat::default() };
    let mut parts = Vec::with_capacity(specs.len());
    for spec in &specs {
        let row: String = chars.get(spec.start..spec.end).unwrap_or_default().iter().collect();
        let mut job = LayoutJob::single_section(row, format.clone());
        job.wrap.max_width = f32::INFINITY;
        job.keep_trailing_whitespace = true;
        if let Some(look) = look {
            job.direction = look.direction;
        }
        parts.push(ui.fonts_mut(|fonts| fonts.layout_job(job)));
    }
    let mut full = LayoutJob::single_section(text.to_owned(), format);
    full.wrap.max_width = f32::INFINITY;
    full.keep_trailing_whitespace = true;
    let mut galley = Galley::concat(Arc::new(full), &parts, ui.pixels_per_point());
    let mut light = vec![false; chars.len()];
    let mut size = vec2((placed.text.size.0 as f32 * ppi).max(0.0), (height as f32 * ppi).max(0.0));
    for (placed_row, spec) in galley.rows.iter_mut().zip(&specs) {
        let Some(line) = lines.get(spec.line) else { continue };
        let row_chars = chars.get(spec.start..spec.end).unwrap_or_default();
        let at = boxes(line, row_chars, &laid, spec.start);
        for (slot, (_, _, drawn_light)) in light.iter_mut().skip(spec.start).zip(&at) {
            *slot = *drawn_light;
        }
        let x_of = |x: f64| x as f32 * ppi;
        // An empty row's caret stands where its line's text would start.
        let start = x_of(if line.rtl { line.x + line.width } else { line.x });
        let left = at.iter().map(|(l, ..)| x_of(*l)).reduce(f32::min).unwrap_or(start);
        let right = at.iter().map(|(_, r, _)| x_of(*r)).fold(left, f32::max);
        placed_row.pos = pos2(left, ((height - line.top) as f32) * ppi);
        placed_row.ends_with_newline = spec.newline;
        let row = Arc::make_mut(&mut placed_row.row);
        row.size = vec2(right - left, (line.height as f32 * ppi).max(1.0));
        for (glyph, (l, r, _)) in row.glyphs.iter_mut().zip(at) {
            glyph.pos.x = x_of(l) - left;
            glyph.advance_width = x_of(r) - x_of(l);
        }
        size = vec2(size.x.max(right), size.y.max(placed_row.pos.y + row.size.y));
    }
    galley.rect = Rect::from_min_size(Pos2::ZERO, size);
    Layout { galley: Arc::new(galley), light: light.into() }
}

/// The rectangles of the characters `from..to` of a galley, in the galley's own frame, each with whether its character is light; the break of a selected line is a stub past the
/// row's end. Neighbours on a row that are alike are joined.
fn selected(galley: &Galley, light: &[bool], (from, to): (usize, usize)) -> Vec<(Rect, bool)> {
    let mut out: Vec<(Rect, bool)> = Vec::new();
    let mut index = 0usize;
    for row in &galley.rows {
        let mut push = |rect: Rect, light: bool| match out.last_mut() {
            Some((last, was)) if *was == light && (last.top() - rect.top()).abs() < 0.5 && (last.right() - rect.left()).abs() < 0.5 => {
                last.max.x = rect.right()
            }
            _ => out.push((rect, light)),
        };
        let size = row.row.size;
        for glyph in &row.row.glyphs {
            if (from..to).contains(&index) && glyph.advance_width > 0.0 {
                let left = row.pos.x + glyph.pos.x;
                push(
                    Rect::from_min_size(pos2(left, row.pos.y), vec2(glyph.advance_width.max(0.0), size.y)),
                    light.get(index).copied().unwrap_or(false),
                );
            }
            index += 1;
        }
        if row.ends_with_newline {
            if (from..to).contains(&index) {
                push(Rect::from_min_size(pos2(row.pos.x + size.x, row.pos.y), vec2(size.y / 3.0, size.y)), false);
            }
            index += 1;
        }
    }
    out
}

/// The pixels of a screen rectangle: `rect` grown to whole device pixels and cut to `within` and to the largest picture. `None` for nothing to draw.
fn pixels(rect: Rect, within: Rect, ppp: f32) -> Option<(Rect, [u32; 4])> {
    let cut = rect.intersect(within);
    if !(ppp.is_finite() && ppp > 0.0 && cut.is_finite() && cut.width() > 0.0 && cut.height() > 0.0) {
        return None;
    }
    let (x, left, width) = pixel_axis(cut.left(), cut.right(), ppp)?;
    let (y, top, height) = pixel_axis(cut.top(), cut.bottom(), ppp)?;
    Some((Rect::from_x_y_ranges(x, y), [left, top, width, height]))
}

/// The crop used for all editor layers, limited to the backend's texture size before rasterization.
fn texture_pixels(ctx: &Context, rect: Rect, within: Rect) -> Option<(Rect, [u32; 4])> {
    let ppp = ctx.pixels_per_point();
    let (screen, [x, y, width, height]) = pixels(rect, within, ppp)?;
    let limit = ctx.input(|i| i.max_texture_side.min(MOST_SIDE_PX as usize)) as u32;
    if limit == 0 {
        return None;
    }
    let (width, height) = (width.min(limit), height.min(limit));
    let size = vec2(width as f32 / ppp, height as f32 / ppp);
    Some((Rect::from_min_size(screen.min, size), [x, y, width, height]))
}

/// The rounded screen interval and its texture key (device origin and pixel count) for one clipped axis.
fn pixel_axis(min: f32, max: f32, ppp: f32) -> Option<(RangeInclusive<f32>, u32, u32)> {
    let origin = (min * ppp).floor();
    let size = ((max * ppp).ceil() - origin).clamp(1.0, MOST_SIDE_PX);
    let start = origin / ppp;
    let end = start + size / ppp;
    if !(start.is_finite() && end.is_finite() && (1.0..=MOST_SIDE_PX).contains(&size)) {
        return None;
    }
    // A negative device origin is kept as its bits in the key.
    Some((start..=end, origin as i32 as u32, size as u32))
}

/// Keeps `slot` as the texture `name` holding `rendered`.
fn upload(ctx: &Context, slot: &mut Option<Drawn>, name: &str, of: Of, rect: Rect, rendered: rdrawcraft_render::Rendered) {
    let size = [rendered.width as usize, rendered.height as usize];
    if rendered.rgba_premul.len() != size[0].saturating_mul(size[1]).saturating_mul(4) || rendered.rgba_premul.is_empty() {
        *slot = None;
        return;
    }
    let image = ColorImage::from_rgba_premultiplied(size, &rendered.rgba_premul);
    let texture = match slot.take() {
        Some(mut old) => {
            old.texture.set(image, TextureOptions::LINEAR);
            old.texture
        }
        None => ctx.load_texture(name, image, TextureOptions::LINEAR),
    };
    *slot = Some(Drawn { of, texture, rect });
}

/// What the editor shows besides the text: its selection, and the galley the selection is read from.
pub(super) struct Marks<'a> {
    pub galley: &'a Galley,
    /// Where the galley's frame starts on the screen.
    pub at: Pos2,
    pub light: &'a [bool],
    pub selection: Option<(usize, usize)>,
}

/// What the editor paints onto: the drawing area's painter, the window's colours, the view of the page, the page on the screen, and how its grid is painted.
pub(super) struct Board<'a> {
    pub painter: &'a Painter,
    pub t: &'a Tokens,
    pub cx: &'a Cx,
    pub frame: PageFrame,
    pub grid: &'a dyn Fn(&Painter),
}

/// The page under the editor: the drawing it is drawn from and what that comes from, what it covers on the page (paper inches) and the shape whose
/// text it leaves out.
struct Under<'a> {
    doc: &'a Arc<Document>,
    key: Key,
    covered: PaperRect,
    omit: Option<&'a ShapeText>,
}

impl PagePatch {
    /// Draws the page under `under` and paints paper, grid and that picture there.
    fn paint(&mut self, board: &Board, under: &Under, renderer: &mut Renderer) {
        let Board { painter, t, cx, frame, grid } = board;
        let ctx = painter.ctx();
        let PaperRect { x0: l, y0: b, x1: r, y1: top } = under.covered;
        let rect = Rect::from_two_pos(cx.screen_at((l, b)), cx.screen_at((r, top))).expand(UNDER_MARGIN);
        let ppp = ctx.pixels_per_point();
        let Some((rect, px)) = texture_pixels(ctx, rect, cx.area) else {
            (self.under, self.foreground) = (None, None);
            return;
        };
        let page_rect = frame.rect;
        let scale = cx.view.scale() * f64::from(ppp);
        let to_px = Affine::new([
            scale,
            0.0,
            0.0,
            -scale,
            f64::from(page_rect.min.x * ppp - rect.min.x * ppp),
            f64::from(page_rect.max.y * ppp - rect.min.y * ppp),
        ]);
        let of = (under.key.clone(), px, rect, to_px, under.omit.is_some());
        if self.under.as_ref().is_none_or(|drawn| drawn.of != of) {
            renderer.set_paper(None);
            let view = View { to_px, width: px[2], height: px[3] };
            let (rendered, foreground) = match under.omit {
                Some(text) => renderer.render_around_text(under.doc, cx.page, text, &view),
                None => (renderer.render(under.doc, cx.page, &view), None),
            };
            if let Some(front) = foreground {
                upload(ctx, &mut self.foreground, "shape-text-foreground", of.clone(), rect, front);
            } else {
                self.foreground = None;
            }
            upload(ctx, &mut self.under, "shape-text-under", of, rect, rendered);
        }
        let clipped = painter.with_clip_rect(rect.intersect(painter.clip_rect()));
        clipped.rect_filled(rect, 0.0, t.canvas_fill);
        clipped.rect_filled(page_rect.intersect(rect), 0.0, t.page_fill);
        grid(&clipped);
        if let Some(drawn) = &self.under {
            clipped.image(drawn.texture.id(), drawn.rect, Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)), t.picture_tint);
        }
    }
}

impl TextCanvas {
    /// Paints the open editor's picture: the page under it, the selection, the text and the dotted outline of the block.
    pub fn paint_open(&mut self, board: &Board, marks: &Marks) {
        let Board { painter, t, cx, .. } = board;
        let ctx = painter.ctx();
        let Some((key, Some(placed))) = self.placed.clone() else { return };
        let Some((_, renderer)) = &mut self.renderer else { return };
        // The page under changes with the drawing and the view, and not with each character typed (a block that grows covers more, and so is drawn again).
        let under = Under { doc: &placed.doc, key: Key { text: String::new(), ..key.clone() }, covered: placed.covered(), omit: Some(&placed.text) };
        self.patch.paint(board, &under, renderer);
        let selection = marks.selection.map(|range| selected(marks.galley, marks.light, range)).unwrap_or_default();
        let on_screen = |rect: Rect| rect.translate(marks.at.to_vec2());
        let block = placed.block(cx);
        let PaperRect { x0: l, y0: b, x1: r, y1: top } = placed.extent;
        let ppi = cx.view.scale();
        let height = placed.text.size.1;
        let at = |x: f64, y: f64| pos2(block.left() + (x * ppi) as f32, block.top() + ((height - y) * ppi) as f32);
        let ppp = ctx.pixels_per_point();
        let place = texture_pixels(ctx, Rect::from_two_pos(at(l, b), at(r, top)), cx.area);
        let laid = &placed.text.laid;
        if let Some((rect, px)) = place {
            let k = ppi * f64::from(ppp);
            let to_px = Affine::new([
                k,
                0.0,
                0.0,
                -k,
                f64::from(block.left() * ppp - rect.left() * ppp),
                f64::from(block.top() * ppp - rect.top() * ppp) + height * k,
            ]);
            let view = View { to_px, width: px[2], height: px[3] };
            let of = (key, px, rect, to_px, true);
            // A background of the text's own lies under the selection, and the letters over it: they are two pictures.
            if let Some(background) = laid.background {
                if self.background.as_ref().is_none_or(|drawn| drawn.of != of) {
                    let alone = Laid { lines: Vec::new(), size: laid.size, overflow: laid.overflow, background: Some(background), notes: Vec::new() };
                    let rendered = renderer.render_text(&placed.doc, &alone, &view);
                    upload(ctx, &mut self.background, "shape-text-background", of.clone(), rect, rendered);
                }
            } else {
                self.background = None;
            }
            if self.layer.as_ref().is_none_or(|drawn| drawn.of != of) {
                let letters = Laid { background: None, ..(**laid).clone() };
                let rendered = renderer.render_text(&placed.doc, &letters, &view);
                upload(ctx, &mut self.layer, "shape-text-layer", of, rect, rendered);
            }
        }
        let uv = Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0));
        if let Some(drawn) = self.background.as_ref().filter(|_| place.is_some()) {
            painter.image(drawn.texture.id(), drawn.rect, uv, t.picture_tint);
        }
        for (rect, _) in &selection {
            painter.rect_filled(on_screen(*rect), 0.0, t.text_selection);
        }
        if let Some(drawn) = self.layer.as_ref().filter(|_| place.is_some()) {
            painter.image(drawn.texture.id(), drawn.rect, uv, t.picture_tint);
            // Light letters on the pale selection are drawn dark there.
            for (rect, _) in selection.iter().filter(|(_, light)| *light) {
                let clipped = painter.with_clip_rect(on_screen(*rect).intersect(painter.clip_rect()));
                clipped.image(drawn.texture.id(), drawn.rect, uv, t.text_on_selection);
            }
        }
        if let Some(front) = &self.patch.foreground {
            painter.image(front.texture.id(), front.rect, uv, t.picture_tint);
        }
        painter.extend(outline_dots(block, painter.clip_rect(), t.edit_line, MAX_OUTLINE_DOTS));
    }

    /// Paints the committed text over its block while the page's picture does not have it yet (`arrived` is the revision of the picture on the screen).
    pub fn paint_lingering(&mut self, board: &Board, source: &Source, arrived: Option<u64>) {
        let Some(linger) = &self.linger else { return };
        if linger.generation != source.generation || linger.page != board.cx.page || arrived.is_some_and(|revision| revision >= linger.revision) {
            self.linger = None;
            return;
        }
        self.renderer(source.fonts);
        let (Some(linger), Some((_, renderer))) = (&mut self.linger, &mut self.renderer) else { return };
        let revision = source.session.revision();
        let doc = match &linger.shown {
            Some((of, doc)) if *of == revision => Arc::clone(doc),
            _ => {
                let Some(held) = source.session.document() else {
                    self.linger = None;
                    return;
                };
                let doc = Arc::new(held.clone());
                // What the text covers now, with what the editor covered: a block sized from its text may have shrunk or grown.
                if let Some(text) = renderer.shape_text(&doc, linger.page, linger.id) {
                    let committed = text.to_paper.transform_rect_bbox(extent(&text));
                    if committed.is_finite() {
                        linger.covered = linger.covered.union(committed);
                    }
                }
                linger.shown = Some((revision, Arc::clone(&doc)));
                doc
            }
        };
        let (target, covered) = (Target::Shape { page: linger.page, id: linger.id }, linger.covered);
        let key = Key { generation: source.generation, revision, target, text: String::new() };
        linger.patch.paint(board, &Under { doc: &doc, key, covered, omit: None }, renderer);
    }
}

/// The visible dots of the clockwise perimeter. Carry the spacing past clipped edges so panning keeps the dots anchored to the block.
fn outline_dots(block: Rect, clip: Rect, color: Color32, limit: usize) -> Vec<Shape> {
    let mut dots = Vec::new();
    if !block.is_finite() || !block.is_positive() || !clip.is_positive() {
        return dots;
    }
    let clip = clip.expand(DOT_RADIUS);
    let corners = [block.left_top(), block.right_top(), block.right_bottom(), block.left_bottom(), block.left_top()];
    let gap = f64::from(DOT_SPACING);
    let mut phase = 0.0;
    for (edge, &[start, end]) in corners.array_windows().enumerate() {
        let axis = edge % 2;
        // Directed coordinates increase from the start of the edge to its end, also on the bottom and left.
        let direction = if edge < 2 { 1.0 } else { -1.0 };
        let along = |p: Pos2| direction * f64::from(p[axis]);
        let (a, b) = (along(start), along(end));
        // Reduce the coordinates separately: even an off-screen origin many spacings away keeps the phase of a visible dot.
        let lattice = (a.rem_euclid(gap) + phase).rem_euclid(gap);
        phase = (lattice - b.rem_euclid(gap)).rem_euclid(gap);
        let cross = 1 - axis;
        if !(clip.min[cross]..=clip.max[cross]).contains(&start[cross]) {
            continue;
        }
        let (lo, hi) = (along(clip.min), along(clip.max));
        let from = a.max(lo.min(hi));
        let to = b.min(lo.max(hi));
        let first = from + (lattice - from.rem_euclid(gap)).rem_euclid(gap);
        for i in 0..limit.saturating_sub(dots.len()) {
            let at = first + i as f64 * gap;
            if at > to || at >= b {
                break;
            }
            let mut center = start;
            center[axis] = (direction * at) as f32;
            dots.push(Shape::circle_filled(center, DOT_RADIUS, color));
        }
    }
    dots
}

/// The stroke of the caret: teal once the person has pressed a key or clicked in the editor, and none before.
pub(super) fn caret_stroke(t: &Tokens, shown: bool) -> Stroke {
    if shown { Stroke::new(2.0, t.text_caret) } else { Stroke::NONE }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn editor_crop_respects_the_adapter_before_rendering() {
        let ctx = Context::default();
        let rect = Rect::from_min_max(pos2(-1.5, 1.5), pos2(12.0, 12.0));
        let within = Rect::from_min_max(pos2(-4.0, 0.0), pos2(10.0, 6.0));
        let crop = |limit| {
            ctx.input_mut(|i| i.max_texture_side = limit);
            texture_pixels(&ctx, rect, within)
        };
        assert_eq!(crop(4), Some((Rect::from_min_max(pos2(-2.0, 1.0), pos2(2.0, 5.0)), [(-2i32) as u32, 1, 4, 4])));
        assert_eq!(crop(8), Some((Rect::from_min_max(pos2(-2.0, 1.0), pos2(6.0, 6.0)), [(-2i32) as u32, 1, 8, 5])));
        assert_eq!(crop(512), pixels(rect, within, 1.0));
        assert_eq!(crop(0), None);
    }

    #[test]
    fn editor_outline_spends_its_dots_on_visible_edges() {
        let block = Rect::from_min_max(pos2(-22.0, 3.0), pos2(19.0, 16.0));
        let clip = Rect::from_min_max(pos2(2.0, 2.0), pos2(11.0, 17.0));
        let centers = |clip, limit| {
            outline_dots(block, clip, Tokens::light().edit_line, limit)
                .into_iter()
                .map(|s| match s {
                    Shape::Circle(c) => c.center,
                    _ => panic!("expected an outline dot"),
                })
                .collect::<Vec<_>>()
        };
        // The bottom edge runs right to left. The uncut perimeter sets the phase across its corners.
        assert_eq!(centers(clip, 20), [pos2(2.0, 3.0), pos2(6.0, 3.0), pos2(10.0, 3.0), pos2(9.0, 16.0), pos2(5.0, 16.0), pos2(1.0, 16.0)]);
        assert_eq!(centers(clip, 2), [pos2(2.0, 3.0), pos2(6.0, 3.0)]);
        assert!(centers(clip.shrink(3.0), 8).is_empty());
    }

    #[test]
    fn pixels_at_the_largest_density_rounds_the_logical_extent() {
        // 4096 / ((2 - 2^-23) * 2^127) rounds to the f32 just above 2^-116.
        let rect = Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0));
        let end = f32::from_bits(0x0580_0001);
        assert_eq!(pixels(rect, rect, f32::MAX), Some((Rect::from_min_max(Pos2::ZERO, pos2(end, end)), [0, 0, 4096, 4096])));
    }

    #[test]
    fn pixels_rejects_overflow_in_device_coordinates() {
        // Both horizontal endpoints overflow. The vertical span is an ordinary two pixels.
        let rect = Rect::from_min_max(pos2(f32::MAX / 2.0, 0.0), pos2(f32::MAX, 0.5));
        assert_eq!(pixels(rect, rect, 4.0), None);
    }

    #[test]
    fn pixels_rejects_overflow_converting_one_pixel_back_to_points() {
        let rect = Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0));
        assert_eq!(pixels(rect, rect, f32::MIN_POSITIVE / 4.0), None);
    }

    #[test]
    fn pixels_rejects_overflow_adding_a_finite_logical_size() {
        // At this scale the bottom rounds up to four pixels. The logical top and
        // one-pixel height are finite separately, but their sum exceeds f32::MAX.
        let ppp = f32::MIN_POSITIVE;
        let rect = Rect::from_min_max(pos2(0.0, 3.0 / ppp), pos2(1.0, f32::MAX));
        assert_eq!(pixels(rect, rect, ppp), None);
    }

    #[test]
    fn pixels_clips_rounds_outward_and_caps_the_texture() {
        let rect = Rect::from_min_max(pos2(-20.0, -0.5), pos2(20.0, 9000.0));
        let within = Rect::from_min_max(pos2(-3.5, -1.0), pos2(3.5, 8000.0));
        let screen = Rect::from_min_max(pos2(-4.0, -0.8), pos2(4.0, 3276.0));
        assert_eq!(pixels(rect, within, 1.25), Some((screen, [(-5i32) as u32, (-1i32) as u32, 10, 4096])));
        assert_eq!(pixels(rect, within.translate(vec2(100.0, 0.0)), 1.25), None);
    }

    #[test]
    fn pixels_clips_large_projected_bounds_to_the_canvas_before_scaling() {
        let rect = Rect::from_min_max(pos2(-f32::MAX, -f32::MAX), pos2(f32::MAX, f32::MAX));
        let canvas = Rect::from_min_max(pos2(280.0, 120.0), pos2(1440.0, 1000.0));
        assert_eq!(pixels(rect, canvas, 1.25), Some((canvas, [350, 150, 1450, 1100])));
    }
}

#[cfg(kani)]
mod kani_proofs;
