//! The menus of the Shapes window: **More Shapes**, the stencil title's right-click menu
//! The master's and the menu of the pane that Alt+Spacebar opens.
//!
//! **A command RDrawCraft does not have yet is drawn disabled, in its place** (and -21). The menus' items answer what the person
//! chose, and the window does it after the menu is drawn.

use std::collections::BTreeSet;

use egui::{CornerRadius, Painter, Pos2, Response, Sense, Stroke, Ui, pos2, vec2};

use crate::app::RdrawcraftApp;
use crate::stencils::{AvailableStencil, Kind, StencilInfo};
use crate::theme::{self, Tokens, size};
use crate::widgets::{self, label_colour, paint_button_bg};

/// The rounding of a row of the window's lists.
pub(super) const ROUND: CornerRadius = CornerRadius::same(6);
/// How wide a menu of the window is, in points.
pub(super) const MENU_WIDTH: f32 = 220.0;
/// The height of a row.
const ROW: f32 = 24.0;
/// The room at a row's left for a check mark.
const MARK: f32 = 26.0;

/// What a row of a menu shows besides its words.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Marks {
    /// A check mark: the stencil is open.
    pub checked: bool,
    /// A chevron: the row opens a menu.
    pub opens: bool,
}

/// A row of a menu, `label`, usable or not.
pub(super) fn row(ui: &mut Ui, t: &Tokens, label: &str, enabled: bool, marks: Marks) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), if enabled { Sense::click() } else { Sense::hover() });
    widgets::name_button(&resp, enabled, label);
    paint_button_bg(ui, rect, &resp, enabled, false, t, 3);
    if marks.checked {
        let c = pos2(rect.left() + MARK / 2.0, rect.center().y);
        ui.painter().line_segment([c + vec2(-4.0, 0.0), c + vec2(-1.0, 3.0)], Stroke::new(1.5, t.accent));
        ui.painter().line_segment([c + vec2(-1.0, 3.0), c + vec2(5.0, -4.0)], Stroke::new(1.5, t.accent));
    }
    let text = rect.with_min_x(rect.left() + MARK).with_max_x(rect.right() - if marks.opens { 20.0 } else { 6.0 });
    super::single_line(ui, text, label, theme::font(size::LABEL), label_colour(t, enabled));
    if marks.opens {
        chevron_right(ui.painter(), pos2(rect.right() - 10.0, rect.center().y), 3.0, label_colour(t, enabled));
    }
    if !enabled {
        resp.clone().on_hover_text(widgets::tip(label, false));
    }
    resp
}

/// A chevron pointing right with its middle at `c`, `s` points high on each side.
pub(super) fn chevron_right(painter: &Painter, c: Pos2, s: f32, colour: egui::Color32) {
    painter.line_segment([c + vec2(-s * 0.5, -s), c + vec2(s * 0.5, 0.0)], Stroke::new(1.2, colour));
    painter.line_segment([c + vec2(s * 0.5, 0.0), c + vec2(-s * 0.5, s)], Stroke::new(1.2, colour));
}

/// A thin line between groups of rows.
fn line(ui: &mut Ui, t: &Tokens) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 7.0), Sense::hover());
    ui.painter().hline(r.left() + 6.0..=r.right() - 6.0, r.center().y, Stroke::new(1.0, t.separator));
}

/// What More Shapes was asked to do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum MoreChoice {
    /// Show an open stencil.
    Show(String),
    /// Open a built-in stencil that is not open, and show it.
    Open(String),
    /// Open Stencil: a file.
    OpenFile,
}

/// A built-in stencil that More Shapes lists: its id and name, and whether it is open.
struct Offered<'a> {
    id: &'a str,
    name: &'a str,
    open: bool,
}

/// The built-in stencils of `category` (`None`: those with no category), the open ones first, each in the engine's order.
fn offered<'a>(stencils: &'a [StencilInfo], available: &'a [AvailableStencil], category: Option<&str>) -> Vec<Offered<'a>> {
    let open = stencils.iter().filter(|s| s.builtin && !s.is_gathered() && s.category.as_deref() == category).map(|s| Offered {
        id: &s.id,
        name: &s.name,
        open: true,
    });
    let closed = available.iter().filter(|a| a.category.as_deref() == category).map(|a| Offered { id: &a.id, name: &a.name, open: false });
    open.chain(closed).collect()
}

/// The categories of the built-in stencils, in alphabetical order.
fn categories<'a>(stencils: &'a [StencilInfo], available: &'a [AvailableStencil]) -> BTreeSet<&'a str> {
    stencils
        .iter()
        .filter(|s| s.builtin && !s.is_gathered())
        .filter_map(|s| s.category.as_deref())
        .chain(available.iter().filter_map(|a| a.category.as_deref()))
        .collect()
}

impl RdrawcraftApp {
    /// A row that does nothing yet, noted as `name`.
    fn quiet_row(&mut self, ui: &mut Ui, t: &Tokens, label: &str, name: &str, marks: Marks) {
        let resp = row(ui, t, label, false, marks);
        self.note(name, resp.rect, false);
    }

    /// The rows of the stencils `listed`: a click shows one that is open, and opens one that is not.
    fn stencil_rows(&mut self, ui: &mut Ui, t: &Tokens, listed: &[Offered<'_>]) -> Option<MoreChoice> {
        let mut chosen = None;
        for s in listed {
            let resp = row(ui, t, s.name, true, Marks { checked: s.open, opens: false });
            let r = resp.rect;
            self.note(format!("shapes.more.{}", s.name), r, true);
            if s.open {
                let c = pos2(r.left() + MARK / 2.0, r.center().y);
                self.note(format!("shapes.open.{}", s.name), egui::Rect::from_center_size(c, vec2(12.0, 12.0)), true);
            }
            if resp.clicked() {
                chosen = Some(if s.open { MoreChoice::Show(s.id.to_owned()) } else { MoreChoice::Open(s.id.to_owned()) });
            }
        }
        chosen
    }

    /// The More Shapes menu: My Shapes, RDrawCraft's categories in alphabetical order, each a menu of its stencils, then the
    /// stencil commands. It lists no stencil file and no Reset Stencil.
    pub(super) fn more_menu(&mut self, ui: &mut Ui, t: &Tokens, stencils: &[StencilInfo], available: &[AvailableStencil]) -> Option<MoreChoice> {
        ui.set_width(MENU_WIDTH.min((ui.ctx().content_rect().width() - 32.0).max(120.0)));
        let mut chosen = None;
        self.quiet_row(ui, t, "My Shapes", "shapes.moreMenu.myShapes", Marks { checked: false, opens: true });
        // A list that names no category (a list the app was given) shows its stencils here, in a list of its own.
        let plain = offered(stencils, available, None);
        if !plain.is_empty() {
            let most = (ui.ctx().content_rect().height() * 0.55).clamp(44.0, 440.0);
            let list = egui::ScrollArea::vertical()
                .id_salt("stencil_choices")
                .min_scrolled_height(0.0)
                .max_height(most)
                .show(ui, |ui| self.stencil_rows(ui, t, &plain));
            self.note("shapes.catalogue", list.inner_rect, true);
            chosen = list.inner;
        }
        for category in categories(stencils, available) {
            let resp = row(ui, t, category, true, Marks { checked: false, opens: true });
            self.note(format!("shapes.category.{category}"), resp.rect, true);
            let listed = offered(stencils, available, Some(category));
            let inner = egui::containers::menu::SubMenu::new().show(ui, &resp, |ui| {
                ui.set_width(MENU_WIDTH.min((ui.ctx().content_rect().width() - 32.0).max(120.0)));
                let most = crate::ribbon::controls::submenu_height(ui.ctx().content_rect().height());
                let list = egui::ScrollArea::vertical().max_height(most).show(ui, |ui| self.stencil_rows(ui, t, &listed));
                self.note("shapes.submenu", list.inner_rect, true);
                list.inner
            });
            chosen = inner.and_then(|i| i.inner).or(chosen);
        }
        line(ui, t);
        let can = self.can_pick_stencil();
        let open = row(ui, t, "Open Stencil", can, Marks::default());
        self.note("shapes.more.open", open.rect, can);
        if can && open.clicked() {
            chosen = Some(MoreChoice::OpenFile);
        }
        for (label, name) in [
            ("New Stencil (Metric)", "shapes.moreMenu.newMetric"),
            ("New Stencil (US Units)", "shapes.moreMenu.newUs"),
            ("Show Document Stencil", "shapes.moreMenu.documentStencil"),
        ] {
            self.quiet_row(ui, t, label, name, Marks::default());
        }
        chosen
    }

    /// The strip's menu behind its More Shapes icon: the open stencils, then
    /// More Shapes.
    pub(super) fn strip_menu(&mut self, ui: &mut Ui, t: &Tokens, stencils: &[StencilInfo], available: &[AvailableStencil]) -> Option<MoreChoice> {
        ui.set_width(MENU_WIDTH);
        let current = self.current_stencil();
        let mut chosen = None;
        let rows: Vec<&StencilInfo> = crate::stencils::stack::rows(stencils).collect();
        let most = (ui.ctx().content_rect().height() * 0.4).clamp(44.0, 320.0);
        egui::ScrollArea::vertical().id_salt("strip_stencils").max_height(most).show(ui, |ui| {
            for s in rows {
                let on = current.as_deref() == Some(s.id.as_str());
                let resp = row(ui, t, &s.name, true, Marks { checked: on, opens: false });
                self.note(format!("shapes.stripMenu.{}", s.name), resp.rect, true);
                if resp.clicked() {
                    chosen = Some(MoreChoice::Show(s.id.clone()));
                }
            }
        });
        line(ui, t);
        self.more_menu(ui, t, stencils, available).or(chosen)
    }

    /// What the More Shapes menu chose.
    pub(super) fn do_more_choice(&mut self, choice: MoreChoice) {
        let result = match choice {
            MoreChoice::Show(id) => self.execute("window.stencil", &serde_json::json!({ "stencil": id })),
            MoreChoice::Open(id) => self
                .execute("stencil.open", &serde_json::json!({ "id": id }))
                .and_then(|_| self.execute("window.stencil", &serde_json::json!({ "stencil": id }))),
            MoreChoice::OpenFile => self.execute("shapes.openStencil", &serde_json::json!({})),
        };
        if let Err(e) = result {
            self.set_notice(&e.to_string());
        }
    }

    /// The menu of the title row of `stencil`. `place` is its place among the stencils that move, and how many there are.
    /// RDrawCraft has one view of masters, so there is no View item.
    pub(super) fn title_menu(&mut self, ui: &mut Ui, t: &Tokens, stencil: &StencilInfo, place: Option<(usize, usize)>) -> Option<TitleChoice> {
        ui.set_width(MENU_WIDTH);
        let mut chosen = None;
        for (label, name) in [
            ("Edit Stencil", "shapes.titleMenu.edit"),
            ("Save", "shapes.titleMenu.save"),
            ("Save As...", "shapes.titleMenu.saveAs"),
            ("Properties...", "shapes.titleMenu.properties"),
        ] {
            self.quiet_row(ui, t, label, name, Marks::default());
        }
        line(ui, t);
        let order = row(ui, t, "Order", place.is_some(), Marks { checked: false, opens: true });
        self.note("shapes.titleMenu.order", order.rect, place.is_some());
        if let Some((at, count)) = place {
            let inner = egui::containers::menu::SubMenu::new().show(ui, &order, |ui| {
                ui.set_width(MENU_WIDTH / 1.5);
                let mut chosen = None;
                for (label, name, enabled, by) in
                    [("Move Up", "shapes.orderMenu.moveUp", at > 0, -1), ("Move Down", "shapes.orderMenu.moveDown", at + 1 < count, 1)]
                {
                    let resp = row(ui, t, label, enabled, Marks::default());
                    self.note(name, resp.rect, enabled);
                    if enabled && resp.clicked() {
                        chosen = Some(TitleChoice::Move(by));
                    }
                }
                chosen
            });
            chosen = inner.and_then(|i| i.inner);
        }
        let real = stencil.kind == Kind::Normal;
        let rows = [
            ("Reset Stencil", "shapes.titleMenu.reset", real && self.session.document().is_some(), TitleChoice::Reset),
            ("Float Window", "shapes.titleMenu.float", self.ui.stencils.pane.floating.is_none(), TitleChoice::Float),
            ("Close", "shapes.titleMenu.close", real || stencil.kind == Kind::Search, TitleChoice::Close),
        ];
        for (label, name, enabled, choice) in rows {
            let resp = row(ui, t, label, enabled, Marks::default());
            self.note(name, resp.rect, enabled);
            if enabled && resp.clicked() {
                chosen = Some(choice);
            }
        }
        chosen
    }

    /// The menu of a master's tile: `in_group` says whether it is one of the Quick Shapes of the stencil `stencil`. → `Some(true)`
    /// for Add to Quick Shapes, `Some(false)` for Remove from Quick Shapes.
    pub(super) fn master_menu(&mut self, ui: &mut Ui, t: &Tokens, in_group: bool) -> Option<bool> {
        ui.set_width(MENU_WIDTH);
        for (label, name) in [
            ("Cut", "shapes.tileMenu.cut"),
            ("Copy", "shapes.tileMenu.copy"),
            ("Paste", "shapes.tileMenu.paste"),
            ("Paste Shortcut", "shapes.tileMenu.pasteShortcut"),
        ] {
            self.quiet_row(ui, t, label, name, Marks::default());
        }
        line(ui, t);
        self.quiet_row(ui, t, "Add to My Shapes", "shapes.tileMenu.addToMyShapes", Marks { checked: false, opens: true });
        let (label, name, command, add) = if in_group {
            ("Remove from Quick Shapes", "shapes.tileMenu.remove", "stencil.remove_quick", false)
        } else {
            ("Add to Quick Shapes", "shapes.tileMenu.add", "stencil.add_quick", true)
        };
        let verdict = self.command_enabled(command);
        let resp = row(ui, t, label, verdict.is_ok(), Marks::default());
        self.note(name, resp.rect, verdict.is_ok());
        if let Err(why) = &verdict {
            resp.clone().on_hover_text(format!("{label} ({why})"));
        }
        let chosen = (verdict.is_ok() && resp.clicked()).then_some(add);
        line(ui, t);
        for (label, name, opens) in [
            ("New Master...", "shapes.tileMenu.newMaster", false),
            ("Delete Master", "shapes.tileMenu.deleteMaster", false),
            ("Rename Master", "shapes.tileMenu.renameMaster", false),
            ("Edit Master", "shapes.tileMenu.editMaster", true),
        ] {
            self.quiet_row(ui, t, label, name, Marks { checked: false, opens });
        }
        line(ui, t);
        self.quiet_row(ui, t, "Help", "shapes.tileMenu.help", Marks::default());
        chosen
    }

    /// The pane's own menu (Alt+Spacebar): Float Window, and Dock Window for a floating pane. → whether to float it.
    pub(super) fn pane_menu_rows(&mut self, ui: &mut Ui, t: &Tokens) -> Option<bool> {
        ui.set_width(MENU_WIDTH);
        let floating = self.ui.stencils.pane.floating.is_some();
        let mut chosen = None;
        for (label, name, enabled, float) in
            [("Float Window", "shapes.paneMenu.float", !floating, true), ("Dock Window", "shapes.paneMenu.dock", floating, false)]
        {
            let resp = row(ui, t, label, enabled, Marks::default());
            self.note(name, resp.rect, enabled);
            if enabled && std::mem::take(&mut self.ui.stencils.pane.focus_pane_menu) {
                resp.request_focus();
            }
            if enabled && resp.clicked() {
                chosen = Some(float);
            }
        }
        chosen
    }
}

/// What a title's menu was asked to do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum TitleChoice {
    /// Move the stencil by so many places (negative: up).
    Move(i64),
    Reset,
    Float,
    Close,
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    fn builtin(id: &str, category: Option<&str>) -> StencilInfo {
        StencilInfo {
            id: id.into(),
            name: id.to_uppercase(),
            builtin: true,
            category: category.map(str::to_owned),
            masters: Vec::new(),
            kind: Kind::Normal,
            quick: 0,
            customized: false,
        }
    }

    fn closed(id: &str, category: Option<&str>) -> AvailableStencil {
        AvailableStencil { id: id.into(), name: id.to_uppercase(), category: category.map(str::to_owned), masters: 1 }
    }

    #[test]
    fn the_categories_are_in_alphabetical_order_with_the_open_stencils_first_and_no_files() {
        let mut file = builtin("file-1", None);
        file.builtin = false;
        let mut gathered = builtin("quick", Some("Zed"));
        gathered.kind = Kind::Quick;
        let stencils = [builtin("basic", Some("General")), builtin("flow", Some("Flowchart")), file, gathered, builtin("plain", None)];
        let available = [closed("arrows", Some("General")), closed("net", Some("Business")), closed("loose", None)];
        assert_eq!(categories(&stencils, &available).into_iter().collect::<Vec<_>>(), ["Business", "Flowchart", "General"]);
        let names = |c: Option<&str>| offered(&stencils, &available, c).iter().map(|o| (o.id.to_owned(), o.open)).collect::<Vec<_>>();
        assert_eq!(names(Some("General")), [("basic".to_owned(), true), ("arrows".to_owned(), false)]);
        assert_eq!(names(None), [("plain".to_owned(), true), ("loose".to_owned(), false)], "a file is in no list of More Shapes");
    }
}
