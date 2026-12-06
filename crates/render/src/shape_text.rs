//! One shape's text on its own: its layout, where its text block stands on the page, and a picture of it alone.
//!
//! **What it is for.** The window edits a shape's text in place. The characters the person sees while typing are drawn by the code that draws the page ([`Renderer::shape_text`] lays
//! them out as a frame does and [`Renderer::render_text`] paints them), and the caret and the selection are placed on the same layout, so what is typed stands where, and looks as,
//! the label committed from it. [`Renderer::render_around_text`] leaves the label out and returns the drawing behind and in front of it separately.
//!
//! **The layout is the page's**, but for two things the editor needs: the text is laid out though `HideText` hides it (the person must see what they type), and vertical text
//! (`TextDirection` 1) is laid out across the block (a caret that runs down a column is not one this layout places).

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;

use rdrawcraft_doc::{Document, Owner, ShapeRef, SheetRef};
use rdrawcraft_text::Laid;
use kurbo::Affine;

use crate::canvas::Canvas;
use crate::frame::{Flips, Frame, local_transform};
use crate::layers::{LayerTable, members_of};
use crate::read::{Cx, eval_ctx, sheet_of};
use crate::{PageId, Rendered, Renderer, SkipKind, View};

/// A shape's text, laid out as a frame lays it out, and where its block stands.
#[derive(Clone, Debug)]
pub struct ShapeText {
    /// The edited instance in the document that supplied this layout, including its path through groups.
    pub(crate) shape: ShapeRef,
    /// The lines of glyphs, in the block's own frame: paper inches, the origin at the block's lower left, y up.
    pub laid: Arc<Laid>,
    /// The block's width and height in paper inches, none of them negative.
    pub size: (f64, f64),
    /// Takes the block's frame to the page's paper inches (the block's pin, turn and flips, the shape's and its groups').
    pub to_paper: Affine,
    /// For each character of the shape's editable text (its characters, fields and markers left out), the laid character it starts at, and one entry more for the end of the
    /// text. The laid characters are the ones [`rdrawcraft_text::Line::chars`] counts.
    pub chars: Vec<usize>,
}

impl Renderer {
    /// The text of shape `id` on `page`, laid out as a frame draws it ([`ShapeText`]): the shape's own text, or its master's when it has none, in the faces, sizes, colours
    /// and paragraph formats of its cells, and in the colour of a layer that colours it. A shape that shows no text is laid out as an empty line in the format its text would
    /// start in. `None` for a page or shape that is not there, a block whose size or place is not a number, or a bug met while laying it out.
    pub fn shape_text(&mut self, doc: &Document, page: PageId, id: u32) -> Option<ShapeText> {
        let at = doc.find_shape(Owner::Page(page), id)?;
        match catch_unwind(AssertUnwindSafe(|| self.lay_out_shape(doc, page, &at))) {
            Ok(text) => text,
            Err(_) => {
                self.caches.clear();
                None
            }
        }
    }

    fn lay_out_shape(&mut self, doc: &Document, page: PageId, at: &ShapeRef) -> Option<ShapeText> {
        let mut eval = eval_ctx();
        let cx = Cx::new(doc, &mut eval).with_kept(self.worked.as_ref());
        // A target for the frame the layout needs; nothing is drawn on it.
        let mut canvas = Canvas::new(1, 1, Affine::IDENTITY);
        let mut frame = Frame::new(&cx, &mut canvas, &self.fonts, &mut self.caches, self.limits);
        let page_sheet = SheetRef::Page(page);
        let scale = frame.page_scale(&page_sheet);
        // The transforms and flips of the groups the shape is in, as the walk carries them down (`Frame::enter`).
        let (mut affine, mut flips) = (Affine::IDENTITY, Flips::default());
        for depth in 1..=at.path.len() {
            let step = ShapeRef { owner: at.owner, path: at.path.get(..depth)?.to_vec() };
            let sheet = sheet_of(&step);
            affine *= local_transform(&cx, &sheet);
            if depth < at.path.len() {
                flips = flips.then(Flips::of(&cx, &sheet));
            }
        }
        let table = LayerTable::read(&cx, &page_sheet);
        let layer = if table.is_empty() {
            None
        } else {
            let members = members_of(&cx, &sheet_of(at), &table, &mut Default::default());
            table.verdict(&members, false).colour
        };
        frame.edited_text(at, affine, flips, scale, layer.as_ref())
    }

    /// A picture of `view`'s size holding the glyphs of `laid` (a [`ShapeText::laid`]) on nothing: no paper, no shapes, the text's background and lines with them. `view.to_px`
    /// takes the block's frame (paper inches, y up) to the pixels. Never panics: a view that is refused, and a bug met while painting, give a result with the reason in
    /// [`Rendered::skipped`].
    pub fn render_text(&mut self, doc: &Document, laid: &Laid, view: &View) -> Rendered {
        let (w, h) = match view.raster_size() {
            Ok(size) => size,
            Err(refused) => return refused,
        };
        let drawn = catch_unwind(AssertUnwindSafe(|| {
            let mut eval = eval_ctx();
            let cx = Cx::new(doc, &mut eval);
            let mut canvas = Canvas::new(w, h, view.to_px);
            let mut frame = Frame::new(&cx, &mut canvas, &self.fonts, &mut self.caches, self.limits);
            frame.paint_laid(laid, Affine::IDENTITY, None, &|| "the text being edited".to_owned());
            (canvas.finish(), cx.take_skips())
        }));
        match drawn {
            Ok((rgba_premul, skips)) => Rendered { rgba_premul, width: view.width, height: view.height, skipped: skips.into_list() },
            Err(_) => {
                self.caches.clear();
                Rendered::refused("the text met a bug".to_owned())
            }
        }
    }

    /// Draws the page through the edited shape's own geometry, then everything in front of its text on transparency. `text` is the layout from this document and page.
    /// The editor can insert its selection and letters between the two. Both pictures share one walk and its budgets.
    /// A last label needs only the first picture. The first picture carries the whole walk's skip report.
    pub fn render_around_text(&mut self, doc: &Document, page: PageId, text: &ShapeText, view: &View) -> (Rendered, Option<Rendered>) {
        let (w, h) = match view.raster_size() {
            Ok(size) => size,
            Err(refused) => return (refused, None),
        };
        if doc.page(page).is_none() {
            return (self.render(doc, page, view), None);
        }
        let drawn = catch_unwind(AssertUnwindSafe(|| {
            let started = self.clock.now();
            let empty = || Canvas::new(w, h, view.to_px);
            let mut canvas = empty();
            let mut rear = None;
            let split = crate::frame::TextSplit { shape: &text.shape, rear: &mut rear, empty: &empty };
            let skips = self.walk_started(doc, page, &mut canvas, started, Some(split));
            let picture = |rgba_premul, skipped| Rendered { rgba_premul, width: view.width, height: view.height, skipped };
            if skips.has(SkipKind::Cancelled) {
                return (picture(Vec::new(), skips.into_list()), None);
            }
            let skipped = skips.into_list();
            match rear {
                Some(rear) => (picture(rear.finish(), skipped), Some(picture(canvas.finish(), Vec::new()))),
                None => (picture(canvas.finish(), skipped), None),
            }
        }));
        drawn.unwrap_or_else(|_| {
            self.caches.clear();
            (Rendered::refused("the drawing around the edited text met a bug".to_owned()), None)
        })
    }

    /// Leaves the text of shape `id` of page `page` (and the background of its block) out of the frames drawn from now on, until it is replaced or cleared with `None`: the page
    /// under the window's text editor, which draws that text itself.
    pub fn set_omitted_text(&mut self, omit: Option<(PageId, u32)>) {
        self.omit_text = omit;
    }
}
