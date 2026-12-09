//! Layers (S-R34).
//!
//! A page with one layer (all but 36 of the census's 2,468 pages) gets no `Layer` row and its shapes no `LayerMember`. A page with more gets one `Layer` row for each layer, in order,
//! with `Name` the layer's `value` (an empty one is `Layer N` for its place from 1), made unique as a page's name is, `Visible` 0 when the layer cell has `visible="0"`, `Lock` 1 when
//! its style has `locked=1`, and `Print` as `Visible`; every shape on the page, a group's members too, then names its layer's row in its `LayerMember`. The page's shapes are written
//! layer by layer, so the first layer's are first: the model's layers do not order drawing, and draw.io draws a later layer over an earlier one.
//!
//! **The five names an OpenDocument drawing reserves** (`layout`, `background`, `backgroundobjects`, `controls`, `measurelines`) are taken before any layer is named: a layer of one of
//! them would be lost in a save in that format, which reads them as no layer. The mapping spec does not say so; it is the rule the model's own layers keep.

use std::sync::Arc;

use rdrawcraft_doc::{MAX_NAME_CHARS, MAX_ROWS_PER_SECTION, Section};

use super::Builder;
use super::cost;
use super::kit::{plain, row, text};
use super::pages::Names;
use crate::cells::Graph;
use crate::error::DrawioError;
use crate::report::{Reading, Unit};
use crate::style::{CellKind, Key};

/// The names an OpenDocument drawing reserves for its own layers.
const RESERVED: [&str; 5] = ["layout", "background", "backgroundobjects", "controls", "measurelines"];

/// What the layers of a page came to.
pub(super) struct Plan {
    /// A sole layer has no row. When it is hidden, its shapes carry that visibility themselves.
    pub(super) hidden_sole_layer: bool,
    /// The `Layer` section, when the page has more than one layer.
    pub(super) section: Option<Arc<Section>>,
}

/// The name a layer is given before it is made unique: its `value` with the white space at its ends taken off and a control character made a space, cut to the model's 255
/// characters, or `Layer N` for its place N counting from 1 when it has none.
pub(super) fn layer_name(value: Option<&str>, position: usize) -> String {
    let cut: String = value.unwrap_or_default().chars().map(|c| if c.is_control() { ' ' } else { c }).take(MAX_NAME_CHARS).collect();
    let trimmed = cut.trim();
    if trimmed.is_empty() { format!("Layer {position}") } else { trimmed.to_owned() }
}

impl Builder {
    /// The layers of a page: a `Layer` section of a row for each when there are two or more. Each row is charged to the model before it is kept.
    pub(super) fn plan_layers(&mut self, reading: &mut Reading<'_>, graph: &Graph) -> Result<Plan, DrawioError> {
        let layers = graph.layers();
        if layers.len() <= 1 {
            let hidden_sole_layer = layers.first().and_then(|id| graph.cell(*id)).is_some_and(|cell| !cell.visible);
            return Ok(Plan { hidden_sole_layer, section: None });
        }
        if layers.len() > MAX_ROWS_PER_SECTION {
            return Err(DrawioError::too_complex(format!(
                "The page \"{}\" has {} layers, more than the {MAX_ROWS_PER_SECTION} that RDrawCraft reads.",
                crate::error::shown(&self.label, crate::report::NAME_CHARS),
                layers.len()
            )));
        }
        let mut names = Names::with_taken(&RESERVED);
        let mut section = Section::new("Layer", None);
        section.rows.reserve(layers.len());
        for (ix, id) in layers.iter().enumerate() {
            reading.charge(Unit::ModelCells, 1)?;
            let Some(cell) = graph.cell(*id) else { continue };
            let style = self.styles.resolve(Some(&cell.style), CellKind::Shape, reading)?;
            let name = names.unique(layer_name(cell.label.as_deref(), ix + 1), reading)?;
            let on = |yes: bool| plain(if yes { 1.0 } else { 0.0 });
            let layer = row(
                u32::try_from(ix).unwrap_or(u32::MAX),
                None,
                vec![
                    ("Name", text(&name)),
                    ("NameUniv", text(&name)),
                    ("Visible", on(cell.visible)),
                    ("Print", on(cell.visible)),
                    ("Lock", on(style.flag(Key::Locked))),
                ],
            );
            let (bytes, items) = cost::row(&layer);
            reading.charge(Unit::ModelItems, u64::try_from(items).unwrap_or(u64::MAX))?;
            self.tally.charge(bytes)?;
            section.rows.push(layer);
        }
        self.tally.charge(cost::section())?;
        Ok(Plan { hidden_sole_layer: false, section: Some(Arc::new(section)) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_layers_name_is_its_value_trimmed_or_its_place() {
        assert_eq!(layer_name(Some("  Notes "), 3), "Notes");
        assert_eq!(layer_name(Some(""), 4), "Layer 4");
        assert_eq!(layer_name(None, 1), "Layer 1");
        assert_eq!(layer_name(Some(" \t "), 2), "Layer 2");
        assert_eq!(layer_name(Some("a\u{1b}b"), 1), "a b");
        assert_eq!(layer_name(Some(&"x".repeat(300)), 1).chars().count(), 255);
    }
}
