//! The magnifier: with Ctrl and Shift held (Command and Shift on a Mac) the pointer over the drawing area is a
//! magnifying glass. A left click zooms in and a right click zooms out to the next preset, keeping the point clicked still, as Ctrl with the
//! wheel does (observed, run; `view::preset_step`); a left drag zooms to the rectangle dragged and a right drag moves the page
//! (documented, not observed).
//!
//! A gesture starts only with a press while both keys are held, over the drawing area, with no drag of the drawing under way and no dialog open.
//! From the press until its button is released the pointer is the magnifier's: the drawing sees none of it, and a right click opens no menu.
//! Escape or a change of page cancels the gesture. The magnifier keeps its button until release.

use egui::{CornerRadius, CursorIcon, Key, PointerButton, Pos2, Rect, Stroke, StrokeKind, Ui};

use super::view::{self, View};
use crate::app::RdrawcraftApp;
use crate::theme::Tokens;

/// How far the pointer may move from its press, in points, for the gesture still to be a click.
const CLICK_SLOP: f32 = 4.0;

/// A magnifier gesture under way: the button, where it was pressed, where the pointer was last frame, and whether it has moved past a click.
#[derive(Clone, Copy, Debug)]
struct Gesture {
    button: PointerButton,
    start: Pos2,
    last: Pos2,
    moved: bool,
    /// Drawing generation and page at press. After cancellation only the matching button release is awaited.
    origin: Option<(u64, u32)>,
    /// The views before and after a live pan. A later independent view change takes precedence over its rollback.
    pan: Option<(View, View)>,
}

impl Gesture {
    fn before_pan(&self, view: &View) -> Option<View> {
        let (before, after) = self.pan?;
        // A display change can lower the zoom ceiling without superseding the pan.
        (view.center == after.center && view.fitted == after.fitted && view.zoom == after.zoom.min(view.top)).then_some(before)
    }

    fn restore_pan(&self, view: &mut View) {
        if let Some(before) = self.before_pan(view) {
            view.center = before.center;
            view.fitted = before.fitted;
        }
    }
}

fn gesture_id() -> egui::Id {
    egui::Id::unique("canvas_magnifier_gesture")
}

/// Both keys of the magnifier are held, and no other.
fn held(i: &egui::InputState) -> bool {
    i.modifiers.command && i.modifiers.shift && !i.modifiers.alt
}

/// The pointer is a magnifying glass while both keys are held over the drawing area.
pub(super) fn cursor(ui: &Ui, response: &egui::Response) {
    if response.hovered() && ui.input(held) {
        ui.ctx().set_cursor_icon(CursorIcon::ZoomIn);
    }
}

impl RdrawcraftApp {
    pub(crate) fn magnifier_active(ctx: &egui::Context) -> bool {
        ctx.data(|d| d.get_temp::<Gesture>(gesture_id()).is_some())
    }

    /// The magnifier's part of a frame: it starts, follows or ends a gesture and changes `view`. → whether the pointer is the magnifier's this
    /// frame, in which case the drawing and its menu are left out of it.
    pub(super) fn magnifier_input(&mut self, ui: &Ui, t: &Tokens, response: &egui::Response, page: u32, area: Rect, view: &mut View) -> bool {
        let ctx = ui.ctx().clone();
        let id = gesture_id();
        let current = (self.ui.generation, page);
        let (pointer, keys, escape) = ui.input(|i| (i.pointer.latest_pos(), held(i), i.key_pressed(Key::Escape)));
        let Some(mut g) = ctx.data(|d| d.get_temp::<Gesture>(id)) else {
            let pressed = ui.input(|i| [PointerButton::Primary, PointerButton::Secondary].into_iter().find(|b| i.pointer.button_pressed(*b)));
            let free = response.hovered() && !self.ui.edit.dragging() && !self.is_modal_open();
            return match (pressed, pointer) {
                (Some(button), Some(at)) if keys && free && area.contains(at) => {
                    let gesture = Gesture { button, start: at, last: at, moved: false, origin: Some(current), pan: None };
                    ctx.data_mut(|d| d.insert_temp(id, gesture));
                    true
                }
                _ => false,
            };
        };
        let finished = ui.input(|i| i.pointer.button_released(g.button) || !i.pointer.button_down(g.button));
        if escape || g.origin != Some(current) {
            if let Some((generation, origin_page)) = g.origin.take() {
                if (generation, origin_page) == current {
                    g.restore_pan(view);
                } else if generation == self.ui.generation
                    && self.session().document().is_some_and(|doc| doc.page(origin_page).is_some())
                    && let Some(saved) = self.ui.views.get_mut(&origin_page)
                {
                    g.restore_pan(saved);
                }
            }
            if finished {
                ctx.data_mut(|d| d.remove::<Gesture>(id));
            } else {
                ctx.data_mut(|d| d.insert_temp(id, g));
            }
            return true;
        }
        let at = pointer.filter(|p| p.x.is_finite() && p.y.is_finite()).unwrap_or(g.last);
        g.moved = g.moved || (at - g.start).length() > CLICK_SLOP;
        // A right drag moves the page with the pointer, from the press on once it is a drag.
        if g.moved && g.button == PointerButton::Secondary {
            let before = g.before_pan(view).unwrap_or(*view);
            if at != g.last {
                view.pan_by(at - g.last);
            }
            g.pan = Some((before, *view));
        }
        g.last = at;
        if finished {
            match (g.button, g.moved) {
                (PointerButton::Primary, false) => view.zoom_about(area, g.start, view::preset_step(view.zoom, true, view.top)),
                (PointerButton::Primary, true) => {
                    // A rectangle too thin to zoom to changes nothing (`View::zoom_to_rect`).
                    view.zoom_to_rect(area, Rect::from_two_pos(g.start, at));
                }
                (_, false) => view.zoom_about(area, g.start, view::preset_step(view.zoom, false, view.top)),
                _ => {}
            }
            ctx.data_mut(|d| d.remove::<Gesture>(id));
            return true;
        }
        ctx.data_mut(|d| d.insert_temp(id, g));
        if g.button == PointerButton::Primary && g.moved {
            // The rectangle being dragged, over the drawing, cut to the drawing area: drawn as the selection net is (its tokens).
            let r = Rect::from_two_pos(g.start, at).intersect(area);
            let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, id)).with_clip_rect(area);
            painter.rect(r, CornerRadius::ZERO, t.net_fill, Stroke::new(crate::theme::select::NET_LINE, t.net_line), StrokeKind::Inside);
            self.note("canvas.magnifier", r, true);
        }
        true
    }
}
