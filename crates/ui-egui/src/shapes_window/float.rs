//! Where the Shapes window stands: docked at the left of the drawing area with a divider that sizes it, floating over the drawing, or minimised
//! to a strip (and -24 to -27).
//!
//! The docked pane is an egui panel, whose width egui keeps while the strip or the floating window stands in its place, so that the pane comes
//! back as wide as it was. **Floating**: a drag of the heading let go over the drawing, or Float Window, makes the pane a window of its own over
//! the drawing, as large as it was docked; the heading moves it and a double-click on the heading docks it again. The floating window is kept
//! inside the screen only so far that its heading can be reached.

use egui::{Frame, Id, Order, Rect, Sense, Shadow, Stroke, StrokeKind, Ui, UiBuilder, Vec2, pos2, vec2};

use crate::app::RdrawcraftApp;
use crate::stencils::metrics::{self, MIN_WIDTH, Metrics};
use crate::theme::Tokens;
use crate::widgets::{self, paint_button_bg};

/// Where a floating pane stands.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Floating {
    pub pos: egui::Pos2,
    pub size: Vec2,
}

/// The least of a floating pane's heading that stays on the screen, in points.
const REACH: f32 = 60.0;
/// The size a floating pane has when it was never docked (a command floated it before the first frame).
const DEFAULT_HEIGHT: f32 = 600.0;
/// Space round the strip's tiles, in points.
const STRIP_GAP: f32 = 2.0;

/// `pos` moved so that a window `size` large keeps its heading within `screen`.
fn within(pos: egui::Pos2, size: Vec2, screen: Rect) -> egui::Pos2 {
    let x = pos.x.clamp(screen.left() + REACH - size.x, (screen.right() - REACH).max(screen.left() + REACH - size.x));
    let y = pos.y.clamp(screen.top(), (screen.bottom() - REACH / 2.0).max(screen.top()));
    pos2(x, y)
}

impl RdrawcraftApp {
    /// The pane docked at the left, `left` points from the window's edge, as wide as the person made it.
    pub(super) fn shapes_docked(&mut self, ui: &mut Ui, t: &Tokens) {
        let m = metrics::at(ui.ctx().pixels_per_point());
        let screen = ui.ctx().content_rect().width();
        let panel = egui::Panel::left("shapes")
            .resizable(true)
            .default_size(m.left + m.starting_width(screen))
            .size_range((m.left + MIN_WIDTH)..=(m.left + Metrics::widest(screen)))
            .show_separator_line(false)
            .frame(Frame::new().fill(t.panel_fill))
            .show(ui, |ui| {
                let area = ui.max_rect();
                // A child lays the pane out beside the gap at the left, and the panel is told it is full, or it would shrink to nothing.
                ui.set_min_size(area.size());
                let pane = area.with_min_x((area.left() + m.left).min(area.right()));
                self.ui.stencils.pane.docked = Some(pane.size());
                let mut child = ui.new_child(UiBuilder::new().max_rect(pane));
                child.set_clip_rect(pane.intersect(ui.clip_rect()));
                self.pane_body(&mut child, t, &m, pane);
            });
        let rect = panel.response.rect;
        ui.painter().vline(rect.right(), rect.y_range(), Stroke::new(1.0, t.separator));
        self.note("shapes.resize", Rect::from_center_size(pos2(rect.right(), rect.center().y), vec2(4.0, rect.height())), true);
    }

    /// The pane floating over the drawing.
    pub(super) fn shapes_floating(&mut self, ctx: &egui::Context, t: &Tokens) {
        let Some(float) = self.ui.stencils.pane.floating else { return };
        let m = metrics::at(ctx.pixels_per_point());
        let pos = within(float.pos, float.size, ctx.content_rect());
        let rect = Rect::from_min_size(pos, float.size);
        egui::Area::new(Id::unique("shapes_float")).order(Order::Middle).fixed_pos(pos).constrain(false).show(ctx, |ui| {
            // The window takes the pointer where its own controls do not, so that nothing under it is clicked or dragged.
            let (_, back) = ui.allocate_exact_size(float.size, Sense::click_and_drag());
            widgets::name_button(&back, true, "Shapes window");
            let shadow = Shadow { offset: [0, 2], blur: 10, spread: 0, color: t.page_shadow };
            ui.painter().add(shadow.as_shape(rect, 4.0));
            ui.painter().rect(rect, 4.0, t.panel_fill, Stroke::new(1.0, t.separator), StrokeKind::Outside);
            let mut child = ui.new_child(UiBuilder::new().max_rect(rect));
            child.set_clip_rect(rect);
            self.pane_body(&mut child, t, &m, rect);
        });
        if let Some(float) = &mut self.ui.stencils.pane.floating {
            float.pos = within(float.pos, float.size, ctx.content_rect());
        }
    }

    /// Floats the pane at `pos`, or docks it (`None`).
    pub(crate) fn float_shapes(&mut self, at: Option<egui::Pos2>) {
        match at {
            Some(pos) => {
                let m = metrics::at(1.0);
                let size = self.ui.stencils.pane.docked.unwrap_or_else(|| vec2(m.width, DEFAULT_HEIGHT));
                self.ui.stencils.pane.floating = Some(Floating { pos, size });
                self.ui.shapes_collapsed = false;
            }
            None => self.ui.stencils.pane.floating = None,
        }
    }

    /// The `window.shapesFloat` command: floats the pane over the drawing, at its top and a little in from its left, where a pane of the docked
    /// size stands whole in the window, or docks it.
    pub(crate) fn command_float_shapes(&mut self, floating: Option<bool>) {
        let floating = floating.unwrap_or(self.ui.stencils.pane.floating.is_none());
        let at = self.ui.canvas_rect.map_or(pos2(80.0, 160.0), |c| c.min + vec2(24.0, 0.0));
        match (floating, self.ui.stencils.pane.floating) {
            (true, Some(_)) => {}
            (true, None) => self.float_shapes(Some(at)),
            (false, _) => self.float_shapes(None),
        }
    }

    /// The heading as the handle of the pane: dragged out over the drawing it floats the pane; a floating pane moves with it, and a double-click
    /// docks it.
    pub(super) fn heading_input(&mut self, ui: &Ui, response: &egui::Response, pane: Rect) {
        let pointer = response.interact_pointer_pos();
        if response.drag_started() {
            let press = ui.input(|i| i.pointer.press_origin()).or(pointer);
            self.ui.stencils.pane.grab = press.map(|p| p - pane.min);
        }
        let Some(grab) = self.ui.stencils.pane.grab else {
            if response.double_clicked() && self.ui.stencils.pane.floating.is_some() {
                self.float_shapes(None);
            }
            return;
        };
        if let (true, Some(at), Some(float)) = (response.dragged(), pointer, &mut self.ui.stencils.pane.floating) {
            float.pos = at - grab;
        }
        if response.dragged() && self.ui.stencils.pane.floating.is_none() {
            // While the pane is dragged out, its outline follows the pointer.
            if let Some(at) = pointer.filter(|at| !pane.contains(*at)) {
                let painter = ui.ctx().layer_painter(egui::LayerId::new(Order::Tooltip, Id::unique("shapes_drag")));
                let t = Tokens::get(ui.ctx());
                painter.rect_stroke(Rect::from_min_size(at - grab, pane.size()), 4.0, Stroke::new(1.0, t.accent), StrokeKind::Inside);
            }
        }
        if response.drag_stopped() {
            self.ui.stencils.pane.grab = None;
            let released = ui.input(|i| i.pointer.latest_pos()).or(pointer);
            let over_drawing = released.is_some_and(|at| self.ui.canvas_rect.is_some_and(|c| c.contains(at)) && !pane.contains(at));
            if self.ui.stencils.pane.floating.is_none()
                && over_drawing
                && let Some(at) = released
            {
                self.float_shapes(Some(at - grab));
            }
        }
    }

    /// The pane minimised to a strip: the arrow that expands it, the More Shapes icon, and one column of the masters of the
    /// stencil on view, as large as the strip holds.
    pub(super) fn shapes_strip(&mut self, ui: &mut Ui, t: &Tokens) {
        let m = metrics::at(ui.ctx().pixels_per_point());
        let panel =
            egui::Panel::left("shapes_strip").exact_size(m.strip).show_separator_line(false).frame(Frame::new().fill(t.panel_fill)).show(ui, |ui| {
                let area = ui.max_rect();
                ui.set_min_size(area.size());
                self.note("shapes.strip", area, true);
                self.strip_expand(ui, t, area);
                let below = self.strip_more(ui, t, area);
                let tiles = Rect::from_min_max(pos2(area.left(), below), area.max);
                let mut child = ui.new_child(UiBuilder::new().max_rect(tiles));
                child.set_clip_rect(tiles.intersect(ui.clip_rect()));
                let side = (area.width() - 2.0 * (m.left + STRIP_GAP)).max(8.0);
                self.strip_tiles(&mut child, t, side);
            });
        let rect = panel.response.rect;
        ui.painter().vline(rect.right(), rect.y_range(), Stroke::new(1.0, t.separator));
    }

    /// The arrow at the top of the strip.
    fn strip_expand(&mut self, ui: &mut Ui, t: &Tokens, area: Rect) {
        let r = Rect::from_center_size(pos2(area.center().x, area.top() + 15.0), vec2(24.0, 22.0));
        let resp = ui.interact(r, ui.scope_id().with("shapes_expand"), Sense::click());
        widgets::name_button(&resp, true, "Expand the Shapes window");
        paint_button_bg(ui, r, &resp, true, false, t, 4);
        super::paint_chevron(ui, r.center(), false, t.text);
        self.note("shapes.expand", r, true);
        self.pane_focusable(ui, &resp, super::keys::Part::Expand);
        self.shapes_pane_menu(&resp, t);
        if resp.on_hover_text("Expand the Shapes window").clicked() {
            self.ui.shapes_collapsed = false;
        }
    }

    /// The More Shapes icon under the arrow; → the bottom of the strip's heading.
    fn strip_more(&mut self, ui: &mut Ui, t: &Tokens, area: Rect) -> f32 {
        let r = Rect::from_center_size(pos2(area.center().x, area.top() + 43.0), vec2(28.0, 26.0));
        let resp = ui.interact(r, ui.scope_id().with("shapes_strip_more"), Sense::click());
        widgets::name_button(&resp, true, "More Shapes");
        paint_button_bg(ui, r, &resp, true, false, t, 4);
        paint_more_icon(ui, r.center(), t);
        self.note("shapes.stripMore", r, true);
        self.pane_focusable(ui, &resp, super::keys::Part::More);
        let stencils = self.stencil_list();
        let available = std::sync::Arc::clone(&self.ui.stencils.available);
        let mut chosen = None;
        egui::Popup::menu(&resp.on_hover_text("More Shapes"))
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .show(|ui| chosen = self.strip_menu(ui, t, &stencils, &available));
        if let Some(choice) = chosen {
            egui::Popup::close_all(ui.ctx());
            self.do_more_choice(choice);
        }
        let bottom = r.bottom() + 6.0;
        ui.painter().hline(area.left() + 6.0..=area.right() - 6.0, bottom, Stroke::new(1.0, t.separator));
        bottom + 4.0
    }
}

/// A stencil drawn as three shapes: the icon of More Shapes.
fn paint_more_icon(ui: &Ui, c: egui::Pos2, t: &Tokens) {
    let ink = Stroke::new(1.3, t.text);
    let painter = ui.painter();
    painter.rect_stroke(Rect::from_center_size(c + vec2(-4.5, -4.0), vec2(8.0, 6.0)), 1.0, ink, StrokeKind::Middle);
    painter.circle_stroke(c + vec2(5.0, -4.0), 3.5, ink);
    painter.add(egui::Shape::closed_line(vec![c + vec2(0.0, 1.0), c + vec2(5.0, 8.0), c + vec2(-5.0, 8.0)], ink));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_floating_pane_keeps_its_heading_on_the_screen() {
        let screen = Rect::from_min_size(egui::Pos2::ZERO, vec2(1000.0, 800.0));
        let size = vec2(258.0, 700.0);
        assert_eq!(within(pos2(100.0, 100.0), size, screen), pos2(100.0, 100.0));
        assert_eq!(within(pos2(-900.0, -50.0), size, screen), pos2(60.0 - 258.0, 0.0));
        assert_eq!(within(pos2(5000.0, 5000.0), size, screen), pos2(940.0, 770.0));
        // A screen smaller than the reach gives a place, not a panic.
        let tiny = Rect::from_min_size(egui::Pos2::ZERO, vec2(20.0, 10.0));
        let at = within(pos2(100.0, 100.0), size, tiny);
        assert!(at.x.is_finite() && at.y.is_finite());
    }
}
