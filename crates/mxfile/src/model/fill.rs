//! Fill, line and shadow: the cells that paint a shape, from the colours its style resolves to.
//!
//! * **Fill**: a colour gives `FillForegnd` and `FillPattern` 1, no colour `FillPattern` 0; `fillOpacity` and `opacity` give `FillForegndTrans`; a `gradientColor` gives a
//!   linear gradient from the fill colour to it, in the direction `gradientDirection` names (`south`, top to bottom, by default), as the cells `FillGradientEnabled`, `FillGradientDir` 0,
//!   `FillGradientAngle` and two rows of `FillGradient`. **A colour's own opacity** (`#rrggbbaa`, `rgba()`) is part of it: it is drawn with it, as a browser draws it, which does
//!   not say, and the transparency the cell holds is the share of it that is left.
//! * **Line**: a colour gives `LineColor` and a `LinePattern` (1 for solid, a dash for `dashed=1`), no colour `LinePattern` 0; `strokeWidth` gives `LineWeight`;
//!   `strokeOpacity` and `opacity` give `LineColorTrans`.
//! * **Shadow**: `shadow=1`, or the page's, gives a black shadow at a quarter's opacity offset 2 px right and 3 px down, which the model draws offset and not blurred.
//!
//! The effects that have no place (`glass`, `sketch`, `comic`, `rough`) are counted by the caller and drawn plain.

use std::sync::Arc;

use rdrawcraft_doc::{Section, Sheet};

use super::kit::{angle, length, plain, put, row, text};
use crate::style::{Colour, Direction, Key, Paints, SHADOW_COLOUR, SHADOW_OFFSET, SHADOW_OPACITY, Style};

/// The transparency of a part that has the opacity `f` of its own and the opacity `o` of the shape, both in percent: `1 - f/100 * o/100`, within 0 to 1 for every input,
/// and 0 for one that is no number.
pub fn transparency(f: f64, o: f64) -> f64 {
    let t = 1.0 - (f / 100.0) * (o / 100.0);
    if t.is_finite() { t.clamp(0.0, 1.0) } else { 0.0 }
}

/// The `LinePattern` of a `dashPattern` of two numbers, the lengths of a mark and a gap in line widths: 10 (close dot) when the mark is at most 1 and the gap at most 3, else 3
/// (dot) when the mark is at most 1, else 9 (close dash, 3 and 3) when both are at most 4, else 2 (dash, 7 and 5). The tests run in that order.
pub fn dash_code(a: f64, b: f64) -> u8 {
    if a <= 1.0 && b <= 3.0 {
        10
    } else if a <= 1.0 {
        3
    } else if a <= 4.0 && b <= 4.0 {
        9
    } else {
        2
    }
}

/// The `LinePattern` of a shape with a line: 1 for a solid one; for `dashed=1` 9 when no pattern is given (draw.io's `3 3`), the code of two numbers, 11 for four numbers
/// whose second mark is at most 1 when every number is at most 4 (else 4), and 2 for any other pattern.
fn line_pattern(style: &Style) -> u8 {
    if !style.flag(Key::Dashed) {
        return 1;
    }
    match style.dash_pattern() {
        None => 9,
        Some(pattern) => match pattern.as_slice() {
            [a, b] => dash_code(*a, *b),
            [a, b, c, d] if *c <= 1.0 => {
                if [a, b, c, d].iter().all(|n| **n <= 4.0) {
                    11
                } else {
                    4
                }
            }
            _ => 2,
        },
    }
}

/// `a` of a colour as the share of opacity it leaves: the transparency `t` given, less what the colour's own opacity takes.
pub(super) fn with_alpha(t: f64, a: u8) -> f64 {
    if a == 255 { t } else { 1.0 - (1.0 - t) * f64::from(a) / 255.0 }
}

/// The percent a style key holds, 100 when it holds none.
fn percent(style: &Style, key: Key) -> f64 {
    style.num(key).unwrap_or(100.0)
}

/// The degrees of a linear gradient's direction (the angle grows clockwise on the page, so 90 runs top to bottom with the first stop at the top).
fn degrees(direction: Direction) -> f64 {
    match direction {
        Direction::South => 90.0,
        Direction::North => 270.0,
        Direction::East => 0.0,
        Direction::West => 180.0,
    }
}

/// What a shape's paint came to: whether it has a fill and whether it has a line, which the outlines are marked with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Look {
    pub(super) fill: bool,
    pub(super) line: bool,
}

/// What the paint of a shape depends on beside its style.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Opts {
    /// The page's `shadow="1"`: every shape of it has a shadow.
    pub(super) page_shadow: bool,
    /// A `waypoint`: a disc filled with the line colour.
    pub(super) dot: bool,
}

/// The two rows of a gradient's stops: the fill colour at 0 and the gradient colour at 1.
fn stops(from: Colour, to: Colour, style: &Style) -> Arc<Section> {
    let mut section = Section::new("FillGradient", None);
    let base = transparency(percent(style, Key::FillOpacity), percent(style, Key::Opacity));
    for (ix, (colour, at)) in [(from, 0.0), (to, 1.0)].into_iter().enumerate() {
        let trans = with_alpha(base, colour.a);
        let mut cells = vec![("GradientStopColor", text(&colour.to_hex()))];
        if trans > 0.0 {
            cells.push(("GradientStopColorTrans", plain(trans)));
        }
        cells.push(("GradientStopPosition", plain(at)));
        section.rows.push(row(u32::try_from(ix).unwrap_or(0), None, cells));
    }
    Arc::new(section)
}

/// The cells of a fill, and of a gradient when there is one.
fn fill(sheet: &mut Sheet, style: &Style, paints: &Paints, fill: Option<Colour>) {
    let Some(colour) = fill else {
        put(&mut sheet.cells, "FillPattern", plain(0.0));
        return;
    };
    put(&mut sheet.cells, "FillPattern", plain(1.0));
    put(&mut sheet.cells, "FillForegnd", text(&colour.to_hex()));
    let trans = with_alpha(transparency(percent(style, Key::FillOpacity), percent(style, Key::Opacity)), colour.a);
    if trans > 0.0 {
        put(&mut sheet.cells, "FillForegndTrans", plain(trans));
    }
    if let Some(to) = paints.gradient {
        put(&mut sheet.cells, "FillGradientEnabled", plain(1.0));
        put(&mut sheet.cells, "FillGradientDir", plain(0.0));
        put(&mut sheet.cells, "FillGradientAngle", angle(degrees(style.gradient_direction()).to_radians()));
        sheet.sections.push(stops(colour, to, style));
    }
}

/// The cells of a line.
pub(super) fn line(sheet: &mut Sheet, style: &Style, stroke: Option<Colour>) {
    put(&mut sheet.cells, "LineWeight", length(style.stroke_width().max(0.0) / 100.0));
    let Some(colour) = stroke else {
        put(&mut sheet.cells, "LinePattern", plain(0.0));
        return;
    };
    put(&mut sheet.cells, "LinePattern", plain(f64::from(line_pattern(style))));
    put(&mut sheet.cells, "LineColor", text(&colour.to_hex()));
    let trans = with_alpha(transparency(percent(style, Key::StrokeOpacity), percent(style, Key::Opacity)), colour.a);
    if trans > 0.0 {
        put(&mut sheet.cells, "LineColorTrans", plain(trans));
    }
}

/// The cells of a shadow: black at a quarter's opacity, 2 px right and 3 px down (the model's y is up).
fn shadow(sheet: &mut Sheet) {
    put(&mut sheet.cells, "ShdwPattern", plain(1.0));
    put(&mut sheet.cells, "ShapeShdwType", plain(1.0));
    put(&mut sheet.cells, "ShdwForegnd", text(&SHADOW_COLOUR.to_hex()));
    put(&mut sheet.cells, "ShdwForegndTrans", plain(1.0 - SHADOW_OPACITY));
    put(&mut sheet.cells, "ShapeShdwOffsetX", length(SHADOW_OFFSET.0 / 100.0));
    put(&mut sheet.cells, "ShapeShdwOffsetY", length(-SHADOW_OFFSET.1 / 100.0));
}

/// Writes the paint of a shape into `sheet` and says what it has.
pub(super) fn write(sheet: &mut Sheet, style: &Style, paints: &Paints, opts: Opts) -> Look {
    // A waypoint is filled with the line colour.
    let fill_colour = if opts.dot { paints.stroke } else { paints.fill };
    fill(sheet, style, paints, fill_colour);
    line(sheet, style, paints.stroke);
    if style.flag(Key::Shadow) || opts.page_shadow {
        shadow(sheet);
    }
    Look { fill: fill_colour.is_some(), line: paints.stroke.is_some() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_transparency_is_within_zero_and_one_for_every_input() {
        assert_eq!(transparency(100.0, 100.0), 0.0);
        assert_eq!(transparency(50.0, 50.0), 0.75);
        assert_eq!(transparency(0.0, 100.0), 1.0);
        assert_eq!(transparency(-50.0, 100.0), 1.0);
        assert_eq!(transparency(500.0, 500.0), 0.0);
        for (f, o) in [(f64::NAN, 1.0), (1.0, f64::INFINITY), (f64::INFINITY, f64::NEG_INFINITY), (f64::MAX, f64::MAX)] {
            let t = transparency(f, o);
            assert!((0.0..=1.0).contains(&t), "{f} {o}: {t}");
        }
    }

    #[test]
    fn a_dash_of_two_numbers_is_one_of_four_codes_by_the_order_of_the_tests() {
        assert_eq!([dash_code(1.0, 1.0), dash_code(1.0, 3.0), dash_code(1.0, 4.0), dash_code(0.0, 0.0)], [10, 10, 3, 10]);
        assert_eq!([dash_code(2.0, 4.0), dash_code(4.0, 4.0), dash_code(4.5, 1.0), dash_code(2.0, 5.0)], [9, 9, 2, 2]);
        for (a, b) in [(f64::NAN, 1.0), (1.0, f64::NAN), (f64::INFINITY, 0.0)] {
            assert!([2, 3, 9, 10].contains(&dash_code(a, b)));
        }
    }

    #[test]
    fn an_opacity_of_the_colour_is_part_of_the_transparency() {
        assert_eq!(with_alpha(0.0, 255), 0.0);
        assert_eq!(with_alpha(0.5, 255), 0.5);
        assert!((with_alpha(0.0, 128) - (1.0 - 128.0 / 255.0)).abs() < 1e-12);
        assert_eq!(with_alpha(1.0, 0), 1.0);
    }
}
