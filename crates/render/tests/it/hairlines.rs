//! Strokes thinner than a device pixel (a project rule).
//! A raster target draws one a pixel wide in the line's own colour, a writer of SVG or PDF keeps its true width, the dashes keep
//! the line's pattern as it is seen, and the line ends keep their size. A closed rectangle at the window's 100%:
//! its sides are as wide as the weights files hold, its corners hold the ink of their joins, and its dashes run on round
//! the corners from the first vertex at the pattern's lengths. The target app's screen at 125% and 100% display scaling (zoom 100%), each
//! measured on its own: thin straight runs along the pixel grid on the middles of pixels (up to 1 point at 100%, 0.75 at 125%, where 1 point
//! falls where it is), and a dashed rectangle's start, corners and cut gap.

use std::collections::HashSet;
use std::ops::Range;
use std::sync::Arc;

use rdrawcraft_doc::Document;
use rdrawcraft_render::export::{export_png, unpremultiply};
use rdrawcraft_render::{Paint, Pixmap, Rendered, Renderer, Target, View};
use rdrawcraft_testkit::build::ShapeBuilder;
use kurbo::{Affine, BezPath, PathEl, Rect, Shape as _, Stroke};

use crate::support::*;

/// One point in paper inches.
const PT: f64 = 1.0 / 72.0;

/// The paper height at which a line is centred on the middle of pixel row 100 at 96 pixels to the inch on a 4 inch page.
const MIDDLE_OF_ROW_100: f64 = 4.0 - 100.5 / 96.0;

/// The paper height at which a line is centred on the edge between pixel rows 99 and 100 at 96 pixels to the inch.
fn edge_of_row_100() -> f64 {
    4.0 - 100.0 / 96.0
}

/// A horizontal black line 3 inches long from x = 0.5 at paper height `y`, no fill, of this weight (inches), pattern and cap.
fn hline(y: f64, weight: f64, pattern: u32, cap: u32) -> ShapeBuilder {
    geometry_of(shape_at(1, 0.5, y, 3.0, 0.0), vec![("MoveTo", vec![("X", 0.0), ("Y", 0.0)]), ("LineTo", vec![("X", 3.0), ("Y", 0.0)])])
        .cell("FillPattern", "0")
        .cell("LineWeight", &weight.to_string())
        .cell("LinePattern", &pattern.to_string())
        .cell("LineCap", &cap.to_string())
        .cell("LineColor", "#000000")
}

fn render(doc: &Document, ppi: f64) -> Rendered {
    let view = View::fit_page(doc, 1, ppi).expect("the page has a size");
    Renderer::new().render(doc, 1, &view)
}

fn rgba(r: &Rendered, x: u32, y: u32) -> [u8; 4] {
    let i = ((y * r.width + x) * 4) as usize;
    [r.rgba_premul[i], r.rgba_premul[i + 1], r.rgba_premul[i + 2], r.rgba_premul[i + 3]]
}

/// How much of a pixel black ink covers, 0 for the white paper and 1 for black, read from the red channel.
fn ink(r: &Rendered, x: u32, y: u32) -> f64 {
    1.0 - f64::from(rgba(r, x, y)[0]) / 255.0
}

/// The ink of a column over these rows, in pixels: how wide a horizontal line is there.
fn column_ink(r: &Rendered, x: u32, rows: Range<u32>) -> f64 {
    rows.map(|y| ink(r, x, y)).sum()
}

/// The ink of a row over these columns, in pixels: how long the marks of a horizontal line are there.
fn row_ink(r: &Rendered, y: u32, columns: Range<u32>) -> f64 {
    columns.map(|x| ink(r, x, y)).sum()
}

#[test]
fn a_line_of_a_quarter_point_is_one_pixel_wide_and_black_at_96_dpi() {
    // 0.24 points is 0.32 pixel at 96 to the inch. Drawn at its true width it would be a grey of a third.
    let r = render(&one_page(vec![hline(MIDDLE_OF_ROW_100, 0.24 * PT, 1, 0)]), 96.0);
    for x in [100, 200, 300] {
        assert!(ink(&r, x, 100) >= 0.99, "the row the line is centred on is black: {:?}", rgba(&r, x, 100));
        assert!(ink(&r, x, 99) <= 0.01 && ink(&r, x, 101) <= 0.01, "and the rows beside it are paper");
    }
}

#[test]
fn a_thin_line_along_the_rows_is_one_whole_row_of_its_colour_wherever_it_falls() {
    // A thin straight line along the pixel rows is drawn on the middle of the row its own middle falls in, so it is one row of full colour
    // and still one pixel of ink, wherever it falls; a line whose middle is on the edge of two rows takes the row below, as the target app's
    // screen does at 120 to the inch. Before, a line on the edge of two rows was half on each: two rows at half its darkness.
    for row in [100.0, 100.25, 100.5, 100.8] {
        let y = 4.0 - row / 96.0;
        let r = render(&one_page(vec![hline(y, 0.24 * PT, 1, 0)]), 96.0);
        let wide = column_ink(&r, 200, 94..108);
        assert!((wide - 1.0).abs() < 0.04, "centred on row {row}: {wide} pixels wide");
        assert!(ink(&r, 200, 100) >= 0.99 && ink(&r, 200, 99) <= 0.01 && ink(&r, 200, 101) <= 0.01, "centred on row {row}: {:?}", rgba(&r, 200, 100));
    }
    let r = render(&one_page(vec![hline(edge_of_row_100(), 0.24 * PT, 1, 0)]), 96.0);
    assert!(ink(&r, 200, 100) >= 0.99 && ink(&r, 200, 99) <= 0.01, "on the edge: {} {}", ink(&r, 200, 99), ink(&r, 200, 100));
}

#[test]
fn a_raster_is_told_a_thin_line_along_the_grid_on_the_middles_of_pixels_and_a_file_is_told_where_it_is() {
    // The move is the raster's alone: an SVG or a PDF keeps the line where the drawing has it, and its ends along it stay where they are.
    // A slanted line is not moved, and a line as wide as one the screen was seen to leave where it falls (1.67 pixels: 1 point at 120 to
    // the inch) keeps where it falls.
    let at_edge = one_page(vec![hline(edge_of_row_100(), 0.24 * PT, 1, 0)]);
    let start = |probe: &Probe| match probe.paths[0].elements().first() {
        Some(PathEl::MoveTo(p)) => *p,
        other => panic!("the path starts with {other:?}"),
    };
    let file = start(&Probe::draw(&at_edge, 96.0, 0.0));
    assert!(near(file.x, 0.5) && near(file.y, edge_of_row_100()), "{file:?}");
    let raster = start(&Probe::draw(&at_edge, 96.0, 1.0));
    assert!(near(raster.x, 0.5) && near(raster.y, MIDDLE_OF_ROW_100), "{raster:?}");
    let slanted =
        geometry_of(shape_at(1, 0.5, 2.0, 3.0, 0.3), vec![("MoveTo", vec![("X", 0.0), ("Y", 0.0)]), ("LineTo", vec![("X", 3.0), ("Y", 0.3)])])
            .cell("FillPattern", "0")
            .cell("LineWeight", &(0.24 * PT).to_string())
            .cell("LineColor", "#000000");
    let doc = one_page(vec![slanted]);
    assert_eq!(Probe::draw(&doc, 96.0, 1.0).paths, Probe::draw(&doc, 96.0, 0.0).paths, "a slanted line is where it is");
    let one_point = letter_rect(2.0, 1.0, 1.0, 1.0, 1, 0);
    assert_eq!(Probe::draw_page(&one_point, 120.0, 11.0, 1.0).paths, Probe::draw_page(&one_point, 120.0, 11.0, 0.0).paths, "1 point at 120");
    let three_quarters = letter_rect(2.0, 1.0, 1.0, 0.75, 1, 0);
    assert_ne!(Probe::draw_page(&three_quarters, 120.0, 11.0, 1.0).paths, Probe::draw_page(&three_quarters, 120.0, 11.0, 0.0).paths);
}

#[test]
fn a_thin_line_and_a_line_of_exactly_one_pixel_draw_the_same_pixels() {
    // The rule is "a pixel wide", not "something near": the frame of a 0.24 point line is the frame of a line whose weight is 1/96 inch.
    for y in [MIDDLE_OF_ROW_100, 4.0 - 100.3 / 96.0] {
        let thin = render(&one_page(vec![hline(y, 0.24 * PT, 1, 0)]), 96.0);
        let one = render(&one_page(vec![hline(y, 1.0 / 96.0, 1, 0)]), 96.0);
        assert_eq!(thin.rgba_premul, one.rgba_premul);
    }
}

#[test]
fn a_line_a_pixel_wide_or_wider_is_not_changed() {
    // 2 points are 2.667 pixels and 1.125 points are 1.5: the width is the weight, as before.
    for (weight, pixels) in [(2.0 * PT, 2.0 * 96.0 / 72.0), (1.125 * PT, 1.5), (3.0 * PT, 4.0)] {
        for y in [MIDDLE_OF_ROW_100, edge_of_row_100(), 4.0 - 100.3 / 96.0] {
            let r = render(&one_page(vec![hline(y, weight, 1, 0)]), 96.0);
            let wide = column_ink(&r, 200, 90..112);
            assert!((wide - pixels).abs() < 0.05, "weight {weight} is {pixels} pixels, got {wide}");
        }
    }
}

#[test]
fn the_colour_and_the_see_through_share_of_the_line_stay_its_own_however_thin_it_is() {
    // Full opacity: the widening does not fade the colour, and a line that says 50% clear is that and no clearer.
    let red = hline(MIDDLE_OF_ROW_100, 0.24 * PT, 1, 0).cell("LineColor", "#FF0000");
    let r = render(&one_page(vec![red]), 96.0);
    assert_eq!(rgba(&r, 200, 100), [255, 0, 0, 255]);
    let clear = hline(MIDDLE_OF_ROW_100, 0.24 * PT, 1, 0).cell("LineColor", "#FF0000").cell("LineColorTrans", "0.5");
    let r = render(&one_page(vec![clear]), 96.0);
    let p = rgba(&r, 200, 100);
    assert!(p[0] >= 252 && (125..=131).contains(&p[1]) && (125..=131).contains(&p[2]), "half red over white paper: {p:?}");
}

#[test]
fn a_zero_weight_is_one_pixel_at_every_zoom() {
    // The hairline is one device pixel at any zoom on screen.
    for ppi in [24.0, 96.0, 300.0] {
        let y = 4.0 - (2.0 * ppi + 0.5) / ppi;
        let r = render(&one_page(vec![hline(y, 0.0, 1, 0)]), ppi);
        let centre = (2.0 * ppi) as u32;
        let wide = column_ink(&r, (2.0 * ppi) as u32, centre - 6..centre + 7);
        assert!((wide - 1.0).abs() < 0.05, "at {ppi} pixels to the inch: {wide}");
    }
}

#[test]
fn a_dashed_thin_line_keeps_the_marks_of_its_own_pattern_not_a_pixel_wide_ones() {
    // Pattern 16 is a mark of 15 weights and a gap of 9. At 0.24 points and 96 pixels to the inch a weight is 0.32 pixel, so a
    // period is 7.68 pixels and the three inches (288 pixels) hold about 37 marks. Dashes laid out in the 1 pixel the line is drawn at would
    // be 24 pixels to the period: 12 marks.
    for cap in [0, 1] {
        let r = render(&one_page(vec![hline(MIDDLE_OF_ROW_100, 0.24 * PT, 16, cap)]), 96.0);
        let mut marks = 0;
        let mut inside = false;
        for x in 50..334 {
            let dark = ink(&r, x, 100) > 0.5;
            if dark && !inside {
                marks += 1;
            }
            inside = dark;
        }
        assert!((36..=39).contains(&marks), "cap {cap}: {marks} marks");
    }
}

#[test]
fn a_dashed_thin_line_shows_marks_as_long_as_the_pattern_says() {
    // A flat cap adds nothing to a mark, so its ink is the pattern's: 16 weights of every 24, over 288 pixels.
    let r = render(&one_page(vec![hline(MIDDLE_OF_ROW_100, 0.24 * PT, 16, 1)]), 96.0);
    let inked = row_ink(&r, 100, 0..384);
    let expected = 288.0 * 16.0 / 24.0;
    assert!((inked - expected).abs() < 8.0, "the marks add up to {inked} pixels of ink, the pattern says {expected}");
}

fn png_pixels(renderer: &mut Renderer, doc: &Document, ppi: f64) -> Vec<u8> {
    let out = export_png(renderer, doc, 1, ppi).expect("exports");
    let mut reader = png::Decoder::new(std::io::Cursor::new(out.bytes)).read_info().expect("a PNG");
    let mut pixels = vec![0; reader.output_buffer_size().expect("a size")];
    reader.next_frame(&mut pixels).expect("pixels");
    pixels
}

#[test]
fn png_centres_a_thin_stroke_on_its_paper_coordinate() {
    // At both resolutions the centreline is between two rows. The PNG should cover them equally.
    // The second shape also lets an eager parallel renderer walk the page in two shares.
    let wide = rect(2, 0.5, 0.5, 2.0, 0.5)
        .cell("FillPattern", "0")
        .cell("LinePattern", "1")
        .cell("LineWeight", &(4.0 * PT).to_string())
        .cell("LineColor", "#000000");
    let doc = one_page(vec![hline(2.0, PT, 1, 1), wide]);
    for ppi in [72_u32, 96] {
        let view = View::fit_page(&doc, 1, f64::from(ppi)).unwrap();
        for threads in [1, 2] {
            let mut renderer = Renderer::new();
            renderer.set_parallel(rdrawcraft_render::Parallel::eager(threads));
            let pixels = png_pixels(&mut renderer, &doc, f64::from(ppi));
            assert_eq!(renderer.par_stats().walks_shared > 0, renderer.parallel().usable_threads() > 1);
            let column = ppi;
            let pixel = |row| pixels[((row * view.width + column) * 4) as usize];
            let row = 2 * ppi;
            let expected = 255.0 * (1.0 - f64::from(ppi) * PT / 2.0);
            for value in [pixel(row - 1), pixel(row)] {
                assert!((f64::from(value) - expected).abs() <= 1.0, "{ppi} dpi, {threads} threads: expected {expected}, found {value}");
            }
            assert_eq!([pixel(row - 2), pixel(row + 1)], [255, 255]);

            let window = renderer.render(&doc, 1, &view);
            assert_eq!(rgba(&window, column, row)[0], 0, "the screen still aligns its thin stroke");
            assert_eq!(pixel(3 * ppi), 0, "the wide rectangle's top edge");
            for y in 3 * ppi - 5..3 * ppi + 5 {
                assert_eq!(pixel(y), rgba(&window, column, y)[0], "a wide stroke keeps its place on both targets");
            }
        }
    }
}

#[test]
fn the_window_and_the_png_agree_on_a_hairline_already_centred_on_a_pixel() {
    let doc = one_page(vec![hline(MIDDLE_OF_ROW_100, 0.24 * PT, 1, 0)]);
    let mut renderer = Renderer::new();
    let view = View::fit_page(&doc, 1, 96.0).expect("a size");
    let window = renderer.render(&doc, 1, &view);
    let pixels = png_pixels(&mut renderer, &doc, 96.0);
    assert_eq!(pixels, unpremultiply(&window.rgba_premul), "the PNG is the window's picture");
    assert!(ink(&window, 200, 100) >= 0.99 && ink(&window, 200, 99) <= 0.01);
    // Panned by a whole number of pixels: the line is on row 50 now, as wide and as dark.
    let panned = View { to_px: Affine::translate((-40.0, -50.0)) * view.to_px, width: 300, height: 300 };
    let moved = renderer.render(&doc, 1, &panned);
    assert!(ink(&moved, 100, 50) >= 0.99 && ink(&moved, 100, 49) <= 0.01 && ink(&moved, 100, 51) <= 0.01, "{:?}", rgba(&moved, 100, 50));
}

/// A target that keeps the strokes and the fills it is told, on a 4 inch page at `ppi` pixels to the inch, with a minimum stroke it names.
struct Probe {
    to_px: Affine,
    size: (f64, f64),
    min_stroke: f64,
    strokes: Vec<Stroke>,
    /// The paths of the strokes, in paper inches, in the same order.
    paths: Vec<BezPath>,
    fills: Vec<Rect>,
    skipped: Vec<rdrawcraft_render::Skipped>,
}

impl Probe {
    /// What the walk tells a target of this resolution and minimum, with nothing left out.
    fn draw(doc: &Document, ppi: f64, min_stroke: f64) -> Probe {
        let probe = Probe::draw_loose(doc, ppi, min_stroke);
        assert!(probe.skipped.is_empty(), "{:?}", probe.skipped);
        probe
    }

    /// The same, for a page that reports something.
    fn draw_loose(doc: &Document, ppi: f64, min_stroke: f64) -> Probe {
        Probe::draw_sized(doc, ppi, (4.0, 4.0), min_stroke)
    }

    /// What the walk tells a target of a page `height` inches tall (and 8.5 wide), with nothing left out.
    fn draw_page(doc: &Document, ppi: f64, height: f64, min_stroke: f64) -> Probe {
        let probe = Probe::draw_sized(doc, ppi, (8.5, height), min_stroke);
        assert!(probe.skipped.is_empty(), "{:?}", probe.skipped);
        probe
    }

    /// What the walk tells a target the size of a page of `width` by `height` inches.
    fn draw_sized(doc: &Document, ppi: f64, (width, height): (f64, f64), min_stroke: f64) -> Probe {
        let mut probe = Probe {
            to_px: Affine::new([ppi, 0.0, 0.0, -ppi, 0.0, height * ppi]),
            size: (width * ppi, height * ppi),
            min_stroke,
            strokes: Vec::new(),
            paths: Vec::new(),
            fills: Vec::new(),
            skipped: Vec::new(),
        };
        probe.skipped = Renderer::new().draw_onto(doc, 1, &mut probe);
        probe
    }

    /// The widths of the strokes, in the order they were told.
    fn widths(&self) -> Vec<f64> {
        self.strokes.iter().map(|s| s.width).collect()
    }
}

impl Target for Probe {
    fn to_px(&self) -> Affine {
        self.to_px
    }
    fn size(&self) -> (f64, f64) {
        self.size
    }
    fn min_stroke(&self) -> f64 {
        self.min_stroke
    }
    fn fill(&mut self, path: &BezPath, _: &Paint, _: bool) {
        self.fills.push(path.bounding_box());
    }
    fn fill_with_paint_transform(&mut self, path: &BezPath, paint: &Paint, even_odd: bool, _: Affine) {
        self.fill(path, paint, even_odd);
    }
    fn stroke(&mut self, path: &BezPath, stroke: &Stroke, _: &Paint) {
        self.strokes.push(stroke.clone());
        self.paths.push(path.clone());
    }
    fn blurred<F: FnOnce(&mut Self)>(&mut self, _: f64, draw: F) {
        draw(self);
    }
    fn push_clip(&mut self, _: &BezPath) {}
    fn pop_clip(&mut self) {}
    fn image(&mut self, _: &Arc<Pixmap>, _: Affine) {}
    fn mark(&self) -> usize {
        0
    }
    fn rewind(&mut self, _: usize) {}
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-9
}

#[test]
fn a_target_that_writes_a_file_is_told_the_true_width_however_thin() {
    // A reader of an SVG or a PDF rasterises it at a resolution of its own: the file holds the width the line has.
    let doc = one_page(vec![hline(2.0, 0.24 * PT, 1, 0)]);
    assert!(near(Probe::draw(&doc, 96.0, 0.0).widths()[0], 0.24 * PT));
    assert!(near(Probe::draw(&doc, 72.0, 0.0).widths()[0], 0.24 * PT));
}

#[test]
fn a_target_that_rasterises_is_told_a_pixel_when_the_line_is_thinner_and_the_true_width_when_it_is_not() {
    let doc = one_page(vec![hline(2.0, 0.24 * PT, 1, 0)]);
    assert!(near(Probe::draw(&doc, 96.0, 1.0).widths()[0], 1.0 / 96.0), "0.32 pixel is drawn as 1");
    assert!(near(Probe::draw(&doc, 300.0, 1.0).widths()[0], 1.0 / 300.0), "1 pixel at 300 to the inch is 0.24 points less");
    assert!(near(Probe::draw(&doc, 600.0, 1.0).widths()[0], 0.24 * PT), "2 pixels at 600 to the inch: the weight stands");
    // A stroke of 2 pixels is not 1.
    let wide = one_page(vec![hline(2.0, 0.24 * PT * 6.0, 1, 0)]);
    assert!(near(Probe::draw(&wide, 96.0, 1.0).widths()[0], 1.44 * PT));
}

#[test]
fn a_zero_weight_is_a_pixel_on_a_raster_and_a_quarter_point_in_a_file() {
    // One device pixel at any zoom on screen, and 0.25 points in a vector export.
    let doc = one_page(vec![hline(2.0, 0.0, 1, 0)]);
    assert!(near(Probe::draw(&doc, 96.0, 0.0).widths()[0], 0.25 * PT), "a file");
    assert!(near(Probe::draw(&doc, 72.0, 0.0).widths()[0], 0.25 * PT), "a file in points");
    assert!(near(Probe::draw(&doc, 96.0, 1.0).widths()[0], 1.0 / 96.0), "a raster");
    assert!(near(Probe::draw(&doc, 300.0, 1.0).widths()[0], 1.0 / 300.0), "a raster, zoomed in");
}

#[test]
fn the_dashes_of_a_thin_line_are_laid_out_in_its_own_weight_and_the_caps_do_not_lengthen_them() {
    // Pattern 2 under a round cap is a list of 7 and 5 weights, seen as marks of 8 and gaps of 4. The line is drawn a pixel wide
    // (1/96 inch) and is 0.24 points (u) in weight: the cap adds a pixel to a mark, so the list gives that pixel back, and the period is
    // still 12 weights. Marks and gaps are as long as the pattern makes them.
    let u = 0.24 * PT;
    let d = 1.0 / 96.0;
    let doc = one_page(vec![hline(2.0, u, 2, 0)]);
    let file = Probe::draw(&doc, 96.0, 0.0);
    assert!(near(file.strokes[0].dash_pattern[0], 7.0 * u) && near(file.strokes[0].dash_pattern[1], 5.0 * u), "{:?}", file.strokes[0].dash_pattern);
    let pixels = Probe::draw(&doc, 96.0, 1.0);
    let list = &pixels.strokes[0].dash_pattern;
    assert_eq!(list.len(), 2);
    assert!(near(list[0] + d, 8.0 * u), "a mark is seen as 8 weights: {list:?}");
    assert!(near(list[1] - d, 4.0 * u), "a gap is seen as 4: {list:?}");
    assert!(near(list[0] + list[1], 12.0 * u), "the period is 12 weights");
    // A flat cap adds nothing: the list is the flat form whatever the width drawn.
    let flat = one_page(vec![hline(2.0, u, 2, 1)]);
    let list = &Probe::draw(&flat, 96.0, 1.0).strokes[0].dash_pattern;
    assert!(near(list[0], 8.0 * u) && near(list[1], 4.0 * u), "{list:?}");
}

#[test]
fn a_dot_of_a_thin_line_is_a_dot_of_the_pixel_it_is_drawn_at_and_the_period_is_kept() {
    // Pattern 3 is a dot and a gap of 5 weights. The dot is drawn as wide as the line is (a pixel), and the dots stay 5 weights apart.
    let u = 0.24 * PT;
    let doc = one_page(vec![hline(2.0, u, 3, 0)]);
    let list = &Probe::draw(&doc, 96.0, 1.0).strokes[0].dash_pattern;
    assert!(list[0] < u * 0.01, "no length of its own: {list:?}");
    assert!((list[0] + list[1] - 5.0 * u).abs() < u * 0.01, "{list:?}");
}

#[test]
fn a_line_end_keeps_its_size_whatever_the_line_is_drawn_at() {
    // S is the size class's base plus the weight, on paper. A raster draws the shaft a pixel wide; the head is the same head.
    let u = 0.24 * PT;
    let arrow = hline(2.0, u, 1, 0).cell("EndArrow", "4").cell("EndArrowSize", "2");
    let doc = one_page(vec![arrow]);
    let file = Probe::draw(&doc, 96.0, 0.0);
    let pixels = Probe::draw(&doc, 96.0, 1.0);
    assert_eq!(file.fills.len(), 2, "the paper and a head: {:?}", file.fills);
    assert_eq!(file.fills, pixels.fills, "the same head");
    let head = file.fills[1];
    let s = 0.035 + u;
    assert!((head.width() - 2.0 * s).abs() < 1e-6 && (head.height() - 2.0 * s).abs() < 1e-6, "2 units of {s}: {head:?}");
}

#[test]
fn the_unit_of_a_line_end_takes_the_weight_zero_at_every_zoom() {
    // "S taking weight 0". The head of a line of weight 0 is the size class's base, and does not grow as the view shrinks.
    let arrow = hline(2.0, 0.0, 1, 0).cell("EndArrow", "4").cell("EndArrowSize", "2");
    let doc = one_page(vec![arrow]);
    for (ppi, min_stroke) in [(24.0, 1.0), (100.0, 1.0), (1000.0, 1.0), (96.0, 0.0)] {
        let head = Probe::draw(&doc, ppi, min_stroke).fills[1];
        assert!((head.width() - 0.07).abs() < 1e-6 && (head.height() - 0.07).abs() < 1e-6, "at {ppi}: {head:?}");
    }
}

#[test]
fn the_hollow_mark_of_a_thin_line_is_stroked_a_pixel_wide_too() {
    // Number 16 is a hollow head: its outline is a stroke, at the width the shaft is drawn.
    let arrow = hline(2.0, 0.24 * PT, 1, 0).cell("EndArrow", "16");
    let doc = one_page(vec![arrow]);
    let widths = Probe::draw(&doc, 96.0, 1.0).widths();
    assert!(widths.len() >= 2 && widths.iter().all(|w| near(*w, 1.0 / 96.0)), "{widths:?}");
    let widths = Probe::draw(&doc, 96.0, 0.0).widths();
    assert!(widths.iter().all(|w| near(*w, 0.24 * PT)), "{widths:?}");
}

#[test]
fn the_shadow_of_a_thin_line_is_as_wide_as_the_line() {
    let boxed = rect(1, 1.0, 1.0, 2.0, 1.0)
        .cell("FillPattern", "0")
        .cell("LineWeight", &(0.24 * PT).to_string())
        .cell("ShdwPattern", "1")
        .cell("ShapeShdwType", "1")
        .cell("ShapeShdwOffsetX", "0.1")
        .cell("ShapeShdwOffsetY", "-0.1")
        .cell("ShdwForegnd", "#808080");
    let doc = one_page(vec![boxed]);
    let pixels = Probe::draw(&doc, 96.0, 1.0).widths();
    assert_eq!(pixels.len(), 2, "the shadow's outline and the outline");
    assert!(pixels.iter().all(|w| near(*w, 1.0 / 96.0)), "{pixels:?}");
    let file = Probe::draw(&doc, 96.0, 0.0).widths();
    assert!(file.iter().all(|w| near(*w, 0.24 * PT)), "{file:?}");
}

#[test]
fn the_placeholder_of_a_picture_that_is_not_drawn_is_stroked_a_pixel_wide_at_least() {
    // A hundredth of an inch is half a pixel at 50 to the inch.
    let noise: Vec<u8> = (0..300u32).map(|i| (i * 7 + 3) as u8).collect();
    let doc = one_page(vec![crate::pictures::picture(1.0, 1.0, 2.0, 2.0, crate::pictures::foreign("Bitmap", "image/png", noise))]);
    let pixels = Probe::draw_loose(&doc, 50.0, 1.0).widths();
    assert!(pixels.len() >= 2 && pixels.iter().all(|w| near(*w, 0.02)), "{pixels:?}");
    let file = Probe::draw_loose(&doc, 50.0, 0.0).widths();
    assert!(file.iter().all(|w| near(*w, 0.01)), "{file:?}");
}

// ---- A rectangle at the window's 100% -----------------------------------------------------------------------------------------------------

/// 96 pixels to the inch: the window's 100%, at which a point is 4/3 of a pixel.
const PPI: f64 = 96.0;

/// Ink above this is a pixel the line reaches: half of one step of a byte.
const INKED: f64 = 0.002;

/// A shape of these rows, from (`x`, `y`) in the pixels of a frame of the 4 inch page at [`PPI`] (y down), `w` by `h` pixels: no fill, black,
/// `points` in weight, with this pattern and cap.
fn shape_px(rows: Vec<(&str, Vec<(&str, f64)>)>, (x, y): (f64, f64), (w, h): (f64, f64), points: f64, pattern: u32, cap: u32) -> ShapeBuilder {
    geometry_of(shape_at(1, x / PPI, 4.0 - y / PPI, w / PPI, h / PPI), rows)
        .cell("FillPattern", "0")
        .cell("LineWeight", &(points * PT).to_string())
        .cell("LinePattern", &pattern.to_string())
        .cell("LineCap", &cap.to_string())
        .cell("LineColor", "#000000")
}

/// A rectangle `w` by `h` pixels whose first vertex, its lower-left corner, is at (`x`, `y`): its path runs right, up, left and down.
fn rect_px(x: f64, y: f64, w: f64, h: f64, points: f64, pattern: u32, cap: u32) -> ShapeBuilder {
    shape_px(rect_rows(w / PPI, h / PPI), (x, y), (w, h), points, pattern, cap)
}

/// A straight segment `length` pixels long, from (`x`, `y`) to the right.
fn segment_px(x: f64, y: f64, length: f64, points: f64, pattern: u32, cap: u32) -> ShapeBuilder {
    let rows = vec![("MoveTo", vec![("X", 0.0), ("Y", 0.0)]), ("LineTo", vec![("X", length / PPI), ("Y", 0.0)])];
    shape_px(rows, (x, y), (length, 0.0), points, pattern, cap)
}

/// The pixels from `centre - reach` to `centre + reach`, both whole numbers.
fn span(centre: f64, reach: f64) -> Range<u32> {
    ((centre - reach).round() as u32)..((centre + reach).round() as u32)
}

/// The ink of a block of pixels, in square pixels.
fn ink_in(r: &Rendered, columns: Range<u32>, rows: Range<u32>) -> f64 {
    rows.flat_map(|y| columns.clone().map(move |x| (x, y))).map(|(x, y)| ink(r, x, y)).sum()
}

/// The ink of the patch of inked pixels that holds pixel (`x`, `y`), pixels that touch at a corner counted as touching, in square pixels.
fn patch_ink(r: &Rendered, x: u32, y: u32) -> f64 {
    let mut met = HashSet::new();
    let mut todo = vec![(x, y)];
    let mut total = 0.0;
    while let Some((px, py)) = todo.pop() {
        if px >= r.width || py >= r.height || !met.insert((px, py)) || ink(r, px, py) <= INKED {
            continue;
        }
        total += ink(r, px, py);
        for (dx, dy) in [(-1, -1), (0, -1), (1, -1), (-1, 0), (1, 0), (-1, 1), (0, 1), (1, 1)] {
            if let (Some(nx), Some(ny)) = (px.checked_add_signed(dx), py.checked_add_signed(dy)) {
                todo.push((nx, ny));
            }
        }
    }
    total
}

/// The ink along the middle of the rectangle of [`rect_px`] whose first vertex is on the centre of pixel (`x`, `y`), `w` by `h` pixels: for
/// each whole pixel of the path from that vertex, the ink of the pixel whose centre is that far along it.
fn along_rectangle(r: &Rendered, (x, y): (u32, u32), (w, h): (u32, u32)) -> Vec<f64> {
    let bottom = (0..w).map(|s| (x + s, y));
    let right = (0..h).map(|s| (x + w, y - s));
    let top = (0..w).map(|s| (x + w - s, y - h));
    let left = (0..h).map(|s| (x, y - h + s));
    bottom.chain(right).chain(top).chain(left).map(|(column, row)| ink(r, column, row)).collect()
}

/// The runs of ink of a profile, a pixel to each place along a path: for each run its ink, which is its length in pixels, and its middle
/// weighted by the ink, in pixels along the path.
fn runs_of(profile: &[f64]) -> Vec<(f64, f64)> {
    let mut out = Vec::new();
    let (mut total, mut moment) = (0.0, 0.0);
    for (s, v) in profile.iter().copied().chain([0.0]).enumerate() {
        if v > INKED {
            total += v;
            moment += v * s as f64;
        } else if total > 0.0 {
            out.push((total, moment / total));
            (total, moment) = (0.0, 0.0);
        }
    }
    out
}

/// One mark along a path: where it begins and where it ends, in pixels from the path's first vertex.
type Run = (f64, f64);

/// The marks of a pattern list (the row, marks and gaps in weights) along a path `length` pixels long, for a weight of `unit` pixels
/// under this cap: each as seen, and as the stroke's list lays it (its caps left out). The list starts on the first vertex and is not
/// fitted to the path. Under a flat cap a mark is a weight longer and a gap a weight shorter, and a round or projecting cap reaches
/// half a weight past each end of a mark, so a mark as seen is as long under all three.
fn marks_along(list: &[f64], unit: f64, cap: u32, length: f64) -> Vec<(Run, Run)> {
    let flat = cap == 1;
    let mut out = Vec::new();
    let mut at = 0.0;
    while at < length {
        for pair in list.chunks(2) {
            let (mark, gap) = (pair[0], pair[1]);
            if at >= length {
                break;
            }
            let weights = if flat { mark + 1.0 } else { mark };
            let laid = (at, at + weights * unit);
            assert!(laid.1 <= length, "the sizes are chosen so that the path's end cuts no mark");
            out.push((if flat { laid } else { (laid.0 - unit / 2.0, laid.1 + unit / 2.0) }, laid));
            at += (mark + gap) * unit;
        }
    }
    out
}

/// Checks the runs of a profile against the marks a pattern lays along the path, away from the places in `away` (corners and ends), by
/// `unit` and a pixel: each such mark is one run, as long as it is seen and with its middle where the pattern puts it, and no run there is
/// other than a mark. Returns how many marks it checked.
fn check_cadence(runs: &[(f64, f64)], marks: &[(Run, Run)], away: &[f64], unit: f64, at: &str) -> usize {
    let clear = |(a, b): Run| away.iter().all(|c| !(a - unit - 1.0..=b + unit + 1.0).contains(c));
    let mut checked = 0;
    for &(seen, _) in marks.iter().filter(|(seen, _)| clear(*seen)) {
        let middle = (seen.0 + seen.1) / 2.0;
        let found: Vec<_> = runs.iter().filter(|(_, m)| (m - middle).abs() < unit).collect();
        assert_eq!(found.len(), 1, "{at}: one run at the mark from {} to {}: {found:?}", seen.0, seen.1);
        let (ink, m) = *found[0];
        assert!((m - middle).abs() < 0.25, "{at}: the mark from {} to {} has its middle at {m}, not {middle}", seen.0, seen.1);
        assert!((ink - (seen.1 - seen.0)).abs() < 0.25, "{at}: the mark from {} to {} is {ink} pixels long", seen.0, seen.1);
        checked += 1;
    }
    for &(ink, m) in runs.iter().filter(|(ink, m)| clear((m - ink / 2.0, m + ink / 2.0))) {
        assert!(marks.iter().any(|((a, b), _)| (m - (a + b) / 2.0).abs() < unit), "{at}: a run of {ink} pixels at {m} that is no mark");
    }
    checked
}

#[test]
fn a_rectangle_outline_is_its_weight_wide_on_every_side_and_at_every_corner() {
    // A weight is on paper, a point is 4/3 of a pixel at 96 to the inch, and a line under a pixel is drawn one pixel
    // wide (the project's hairline rule); 0.24, 0.75 and 1 point are the weights files hold most. A closed
    // outline shows no cap, and its corners join round under `LineCap` 0 and with a mitre under 1 and 2, the first vertex as the others.
    // Measured as ink: across a side it is the width; in a square `a` either side of a corner it is the two arms, 2wa, less the outer corner
    // a round join leaves out, (w/2)²(1 - π/4). The rasteriser adds a little where a stroke's outline overlaps itself inside a corner, the
    // same at every weight (0.23 square pixels at a round join, 0.31 at a mitre, measured on an open corner of two segments too), so a corner
    // is held to a third of a pixel and the shape of the join is read off the pixel diagonally outside it, where a mitre's square reaches and a
    // round join's arc does not. A line of 1.5 pixels or less runs on the middles of pixels (the raster's move of a thin line), so its
    // corners are measured where it is drawn.
    let (w, h) = (200.0, 98.0);
    for (x, y) in [(60.5, 300.5), (60.0, 300.0)] {
        // The first vertex on the centre of a pixel and on the corner of four: the lines fall on whole pixels, and half on each of two.
        let (middle_x, middle_y) = ((x + w / 2.0) as u32, (y - h / 2.0) as u32);
        for points in [0.24, 0.75, 1.0, 1.5] {
            let width = (points * PPI / 72.0).max(1.0);
            let drawn = |v: f64| if points * PPI / 72.0 <= 1.5 { v.floor() + 0.5 } else { v };
            let corners = [(drawn(x), drawn(y)), (drawn(x + w), drawn(y)), (drawn(x + w), drawn(y - h)), (drawn(x), drawn(y - h))];
            let a = if drawn(x).fract() == 0.5 { 5.5 } else { 6.0 };
            for cap in [0, 1, 2] {
                let at = format!("{points} points, cap {cap}, first vertex at ({x}, {y})");
                let r = render(&one_page(vec![rect_px(x, y, w, h, points, 1, cap)]), PPI);
                let sides = [
                    column_ink(&r, middle_x, span(y, 8.0)),
                    row_ink(&r, middle_y, span(x + w, 8.0)),
                    column_ink(&r, middle_x, span(y - h, 8.0)),
                    row_ink(&r, middle_y, span(x, 8.0)),
                ];
                for (side, wide) in sides.iter().enumerate() {
                    assert!((wide - width).abs() < 0.05, "{at}: side {side} is {wide} pixels wide, not {width}");
                }
                let join = if cap == 0 { width * width / 4.0 * (1.0 - std::f64::consts::FRAC_PI_4) } else { 0.0 };
                for (cx, cy) in corners {
                    let held = ink_in(&r, span(cx, a), span(cy, a));
                    let expected = 2.0 * width * a - join;
                    assert!((held - expected).abs() < 0.35, "{at}: the corner at ({cx}, {cy}) holds {held} square pixels of ink, not {expected}");
                }
                if points == 1.5 && x.fract() == 0.5 {
                    // A weight of 2 pixels with each vertex on a pixel's centre: the pixel diagonally outside a corner holds a quarter of a pixel
                    // of a mitre's square and less than a twentieth of a round join (the arc of radius 1 about the vertex).
                    let outside = [(-1, 1), (1, 1), (1, -1), (-1, -1)];
                    for ((cx, cy), (dx, dy)) in corners.iter().zip(outside) {
                        let (px, py) = ((*cx as u32).saturating_add_signed(dx), (*cy as u32).saturating_add_signed(dy));
                        let beyond = ink(&r, px, py);
                        let as_joined = if cap == 0 { beyond < 0.15 } else { beyond > 0.2 };
                        assert!(as_joined, "{at}: outside the corner at ({cx}, {cy}) the pixel holds {beyond}");
                    }
                }
            }
        }
    }
}

#[test]
fn the_dashes_of_a_rectangle_run_on_round_its_corners_from_its_first_vertex_at_the_lengths_of_the_pattern() {
    // Pattern 2 is a mark of 7 weights and a gap of 5 and pattern 9 is 3 and 3, as a round or projecting cap draws them;
    // under a flat cap each mark is a weight longer and each gap a weight shorter, so a mark as seen is as long under all three. The
    // first mark starts on the first vertex, its cap reaching half a weight before it, and the pattern runs on round the corners (our rule:
    // one closed path stroked with one list): nothing stretches it to fit. At 1.5 points and 96 to the inch a weight is 2
    // pixels, so pattern 2 repeats every 24 pixels and 9 every 12. Measured as ink, along the middle of the line and on its own: between the
    // corners each run is a mark as long as the pattern says where it says, and a plain segment of the same weight is the control; a corner
    // inside a mark is inked and that mark's ink is whole (its length in the list times the weight, its caps, and its join, to the
    // rasteriser's own error: its round caps a little inside the circle and its joins overlapping themselves, under a tenth of the ink of one
    // weight of a mark's length); a corner inside a gap is paper. Where the pattern ends at the first vertex is the open question and is
    // not checked.
    let unit = 2.0;
    let (x, y, w, h) = (60_u32, 300_u32, 200_u32, 98_u32);
    let length = f64::from(2 * (w + h));
    let corners = [f64::from(w), f64::from(w + h), f64::from(2 * w + h)];
    let vertices = [(x + w, y), (x + w, y - h), (x, y - h)];
    let (mut in_marks, mut in_gaps, mut along) = (0, 0, 0);
    for (pattern, list) in [(2, [7.0, 5.0]), (9, [3.0, 3.0])] {
        for cap in [0, 1, 2] {
            let at = format!("pattern {pattern}, cap {cap}");
            // The control: a plain segment 288 pixels long, its first vertex on a pixel's centre.
            let r = render(&one_page(vec![segment_px(60.5, 100.5, 288.0, 1.5, pattern, cap)]), PPI);
            let profile: Vec<f64> = (60..348).map(|column| ink(&r, column, 100)).collect();
            let marks = marks_along(&list, unit, cap, 288.0);
            along += check_cadence(&runs_of(&profile), &marks, &[0.0, 288.0], unit, &format!("{at}, the segment"));
            let shape = rect_px(f64::from(x) + 0.5, f64::from(y) + 0.5, f64::from(w), f64::from(h), 1.5, pattern, cap);
            let r = render(&one_page(vec![shape]), PPI);
            let marks = marks_along(&list, unit, cap, length);
            let away = [0.0, corners[0], corners[1], corners[2], length];
            along += check_cadence(&runs_of(&along_rectangle(&r, (x, y), (w, h))), &marks, &away, unit, &format!("{at}, the rectangle"));
            for (&c, &(vx, vy)) in corners.iter().zip(&vertices) {
                let holding = marks.iter().find(|(_, (a, b))| c - a >= 1.5 && b - c >= 1.5);
                let between = marks.windows(2).any(|pair| c - pair[0].0.1 >= 1.0 && pair[1].0.0 - c >= 1.0);
                if let Some(&(_, (a, b))) = holding {
                    let caps = match cap {
                        0 => std::f64::consts::PI * unit * unit / 4.0 - unit * unit / 4.0 * (1.0 - std::f64::consts::FRAC_PI_4),
                        1 => 0.0,
                        _ => unit * unit,
                    };
                    let expected = unit * (b - a) + caps;
                    assert!(ink(&r, vx, vy) >= 0.99, "{at}: the corner {c} pixels along is inside a mark: {}", ink(&r, vx, vy));
                    let held = patch_ink(&r, vx, vy);
                    assert!((held - expected).abs() < 0.4, "{at}: the mark round the corner {c} pixels along holds {held}, not {expected}");
                    in_marks += 1;
                } else if between {
                    assert!(ink(&r, vx, vy) <= 0.01, "{at}: the corner {c} pixels along is inside a gap: {}", ink(&r, vx, vy));
                    in_gaps += 1;
                }
            }
        }
    }
    assert!(in_marks >= 6 && in_gaps >= 6 && along >= 150, "corners in marks {in_marks}, in gaps {in_gaps}, marks along the sides {along}");
}

#[test]
fn a_file_is_told_the_rectangle_as_one_closed_path_from_its_first_vertex_and_the_lists_the_window_draws() {
    // A writer of SVG or PDF dashes the path it is told with the list it is told, as the raster does: one closed path from the first vertex
    // and no offset, so its reader runs the pattern on round the corners from there as the window does, with the list for
    // the cap. At 1.5 points the line is wider than a pixel, so the raster is told the same list.
    let u = 1.5 * PT;
    for (cap, list) in [(0, [7.0, 5.0]), (1, [8.0, 4.0]), (2, [7.0, 5.0])] {
        let doc = one_page(vec![rect_px(60.5, 300.5, 200.0, 98.0, 1.5, 2, cap)]);
        for min_stroke in [0.0, 1.0] {
            let probe = Probe::draw(&doc, PPI, min_stroke);
            let at = format!("cap {cap}, narrowest stroke {min_stroke}");
            assert_eq!((probe.strokes.len(), probe.paths.len()), (1, 1), "{at}");
            let stroke = &probe.strokes[0];
            assert!(near(stroke.dash_offset, 0.0), "{at}: {}", stroke.dash_offset);
            let told = &stroke.dash_pattern;
            assert!(told.len() == 2 && near(told[0], list[0] * u) && near(told[1], list[1] * u), "{at}: {told:?}");
            let elements = probe.paths[0].elements();
            let start = match elements.first() {
                Some(PathEl::MoveTo(p)) => *p,
                other => panic!("{at}: the path starts with {other:?}"),
            };
            assert!(near(start.x, 60.5 / PPI) && near(start.y, 4.0 - 300.5 / PPI), "{at}: the path starts at {start:?}");
            assert_eq!(elements.iter().filter(|el| matches!(el, PathEl::MoveTo(_))).count(), 1, "{at}: one subpath");
            assert!(matches!(elements.last(), Some(PathEl::ClosePath)), "{at}: closed: {elements:?}");
        }
    }
}

// ---- The rectangle on the screen at 125% and 100% display scaling, zoom 100% -------------------------------------------------------------

/// A Letter page at 1:1 holding one rectangle `w` by `h` inches, black and unfilled, its first vertex (its lower-left corner) at
/// (1, `bottom`) inches, of `points` in weight, with this pattern and cap: the drawings the target app's screen was measured on.
fn letter_rect(w: f64, h: f64, bottom: f64, points: f64, pattern: u32, cap: u32) -> Document {
    let shape = geometry_of(shape_at(1, 1.0, bottom, w, h), rect_rows(w, h))
        .cell("FillPattern", "0")
        .cell("LineWeight", &(points * PT).to_string())
        .cell("LinePattern", &pattern.to_string())
        .cell("LineCap", &cap.to_string())
        .cell("LineColor", "#000000");
    base().page(1, page(8.5, 11.0).shape(shape)).build()
}

/// A screen the rectangles are drawn on: its pixels to the inch, and how far its pixel grid lies from the page's lower-left corner (a
/// fraction of a pixel, the same across and up), which decides where a line falls among its pixels.
#[derive(Clone, Copy)]
struct Screen {
    ppi: f64,
    offset: f64,
}

/// The 125% screen: Windows at 125% display scaling, 120 dots to the inch, zoom 100%, the page's whole inches on the edges of pixels (its
/// 1 point line, which falls where it is, is two equal rows on its edge at 1 inch).
const AT_125: Screen = Screen { ppi: 120.0, offset: 0.0 };

/// The 100% screen: Windows at 100%, 96 dots to the inch, zoom 100%, whose view its own readings calibrate at 95 pixels to the inch, with
/// the page's whole inches on the middles of pixels (its projected corners, and lines that keep their row when moved up half a pixel).
const AT_100: Screen = Screen { ppi: 95.0, offset: 0.5 };

/// RDrawCraft's own window at 100% zoom and a display scaling of 1 (egui's pixels per point): 96 points to the inch, the same phase.
const OWN_100: Screen = Screen { ppi: 96.0, offset: 0.5 };

impl Screen {
    fn draw(self, doc: &Document) -> Rendered {
        let fit = View::fit_page(doc, 1, self.ppi).expect("the page has a size");
        let view = View { to_px: Affine::translate((self.offset, self.offset)) * fit.to_px, width: fit.width + 1, height: fit.height + 1 };
        Renderer::new().render(doc, 1, &view)
    }

    /// The first vertex, (1, 1) inches, in this screen's pixels.
    fn origin(self) -> (f64, f64) {
        (self.ppi + self.offset, 10.0 * self.ppi + self.offset)
    }

    /// The pixel a line at `v` falls in, which the measurements are read from.
    fn pixel(v: f64) -> u32 {
        v.floor() as u32
    }
}

/// The grey of a pixel, 0 black to 255 white: the red byte over the white paper.
fn grey(r: &Rendered, x: u32, y: u32) -> u8 {
    rgba(r, x, y)[0]
}

/// Greys a side's pixel may differ by from the screen's: both draw a straight line's area exactly, so what is left is the rounding of a
/// share of a pixel to a byte, here and in the screenshot.
const SIDE_GREYS: i32 = 4;

/// Greys a corner's pixel may differ by from the screen's where two lines' fringes meet: each rasteriser covers the overlap of the two
/// lines in its own way (`a_rectangle_outline_is_...` measures ours); a sixteenth of a pixel's ink.
const CORNER_GREYS: i32 = 16;

/// Greys a pixel outside a 1 point corner at 125%, which only the round join reaches, may differ by from the screen's: the join's radius is
/// 0.83 of a pixel there, and the rasteriser flattens an arc that small to its chord, so it covers 0.35 of the pixel where the screen's arc
/// covers about 0.53 (grey 166 to 121). A difference of the drawing of a round join, not of where the line is.
const SMALL_JOIN_GREYS: i32 = 48;

fn check_greys(found: &[u8], expected: &[u8], tolerance: i32, at: &str) {
    let close = found.len() == expected.len() && found.iter().zip(expected).all(|(f, e)| (i32::from(*f) - i32::from(*e)).abs() <= tolerance);
    assert!(close, "{at}: {found:?}, not {expected:?}");
}

/// One weight at one place: the weight in points, whether the rectangle is moved up 1/192 inch, the row of the bottom side's first grey
/// counted from the row its line falls in, those greys (top to bottom, at the middle of the side), and the greys that are not paper across
/// the left side at its middle (left to right).
type Profile = (f64, bool, i32, &'static [u8], &'static [u8]);

/// The 125% screen, the rectangle 2 by 1 inches from (1, 1) inches, then moved up 1/192 inch (0.625 of its pixel). The screen's rows are
/// counted from the row the bottom line's middle falls in: the one below its edge at 1 inch, and the one above that once moved.
const R1_125: [Profile; 6] = [
    (0.24, false, -1, &[255, 0, 255], &[0]),
    (0.24, true, -1, &[255, 0, 255], &[0]),
    (0.75, false, -2, &[255, 223, 0, 223, 255], &[223, 0, 223]),
    (0.75, true, -2, &[255, 223, 0, 223, 255], &[223, 0, 223]),
    (1.0, false, -2, &[255, 43, 43, 255], &[43, 43]),
    (1.0, true, -2, &[255, 139, 0, 202, 255], &[43, 43]),
];

/// The 100% screen, the same rectangle and move (0.495 of its pixel). Its rows are counted from the row its 1 inch line falls in, which the
/// move leaves where it is at every weight.
const R1_100: [Profile; 6] = [
    (0.24, false, -1, &[255, 1, 254, 255], &[0]),
    (0.24, true, -1, &[255, 2, 253, 255], &[0]),
    (0.75, false, -1, &[255, 1, 254, 255], &[0]),
    (0.75, true, -1, &[255, 1, 254, 255], &[0]),
    (1.0, false, -2, &[255, 214, 1, 213, 255], &[214, 0, 214]),
    (1.0, true, -2, &[255, 214, 1, 213, 255], &[214, 0, 214]),
];

/// One weight at one place, at the corners: for each (lower left, lower right, upper right, upper left) the grey of the pixel the corner's
/// lines fall in (at 125% the one below and to the right of the corner's point), the darkest of the 3 by 3 pixels round it, and how close
/// the first must be.
type Corners = (f64, bool, [(u8, u8, i32); 4]);

const R1_CORNERS_125: [Corners; 6] = [
    (0.24, false, [(0, 0, CORNER_GREYS); 4]),
    (0.24, true, [(0, 0, CORNER_GREYS); 4]),
    (0.75, false, [(0, 0, CORNER_GREYS); 4]),
    (0.75, true, [(0, 0, CORNER_GREYS); 4]),
    (1.0, false, [(20, 7, CORNER_GREYS), (121, 7, SMALL_JOIN_GREYS), (43, 7, CORNER_GREYS), (7, 7, CORNER_GREYS)]),
    (1.0, true, [(0, 0, CORNER_GREYS), (56, 0, SMALL_JOIN_GREYS), (43, 0, SMALL_JOIN_GREYS), (0, 0, CORNER_GREYS)]),
];

const R1_CORNERS_100: [Corners; 6] = [
    (0.24, false, [(0, 0, CORNER_GREYS), (0, 0, CORNER_GREYS), (1, 0, CORNER_GREYS), (1, 0, CORNER_GREYS)]),
    (0.24, true, [(0, 0, CORNER_GREYS); 4]),
    (0.75, false, [(0, 0, CORNER_GREYS), (0, 0, CORNER_GREYS), (1, 0, CORNER_GREYS), (1, 0, CORNER_GREYS)]),
    (0.75, true, [(0, 0, CORNER_GREYS); 4]),
    (1.0, false, [(0, 0, CORNER_GREYS), (0, 0, CORNER_GREYS), (1, 0, CORNER_GREYS), (1, 0, CORNER_GREYS)]),
    (1.0, true, [(0, 0, CORNER_GREYS); 4]),
];

/// The rectangle of R1 on a screen, at its place, and where its bottom and left lines fall (the rows and columns of their pixels).
fn r1(screen: Screen, points: f64, moved: bool) -> (Rendered, (u32, u32, u32, u32)) {
    let up = if moved { 1.0 / 192.0 } else { 0.0 };
    let r = screen.draw(&letter_rect(2.0, 1.0, 1.0 + up, points, 1, 0));
    let (x0, y0) = screen.origin();
    let (bottom, top) = (y0 - up * screen.ppi, y0 - (1.0 + up) * screen.ppi);
    (r, (Screen::pixel(x0), Screen::pixel(x0 + 2.0 * screen.ppi), Screen::pixel(bottom), Screen::pixel(top)))
}

/// Checks the sides on a screen against a table: the bottom side's greys at its middle, and the left side's across it at its middle.
fn check_sides(screen: Screen, table: &[Profile], at: &str) {
    for &(points, moved, first, bottom, left) in table {
        let (r, (x0, x1, y0, y1)) = r1(screen, points, moved);
        let at = format!("{at}, {points} points{}", if moved { ", moved" } else { "" });
        let middle = (x0 + x1) / 2;
        let start = y0.saturating_add_signed(first);
        let rows = start..start + bottom.len() as u32;
        let found: Vec<u8> = rows.clone().map(|y| grey(&r, middle, y)).collect();
        check_greys(&found, bottom, SIDE_GREYS, &format!("{at}: the bottom side from row {start}"));
        assert!((start - 4..start).chain(rows.end..rows.end + 4).all(|y| grey(&r, middle, y) == 255), "{at}: paper round the bottom side");
        let across: Vec<u8> = (x0 - 10..x0 + 11).map(|x| grey(&r, x, (y0 + y1) / 2)).filter(|g| *g < 252).collect();
        check_greys(&across, left, SIDE_GREYS, &format!("{at}: the left side"));
    }
}

/// Checks the corners on a screen against a table. `closing` is the grey RDrawCraft holds the 125% screen's closing pixel to, where it
/// differs ([`at_125_percent_the_corners_...`]).
fn check_corners(screen: Screen, table: &[Corners], closing: Option<u8>, at: &str) {
    for &(points, moved, corners) in table {
        let (r, (x0, x1, y0, y1)) = r1(screen, points, moved);
        let at = format!("{at}, {points} points{}", if moved { ", moved" } else { "" });
        let places = [(x0, y0), (x1, y0), (x1, y1), (x0, y1)];
        for (k, (&(x, y), &(at_pixel, darkest, tolerance))) in places.iter().zip(&corners).enumerate() {
            let expected = match closing {
                Some(held) if k == 0 && points > 0.9 && !moved => held,
                _ => at_pixel,
            };
            check_greys(&[grey(&r, x, y)], &[expected], tolerance, &format!("{at}: the corner at ({x}, {y})"));
            let round = (y - 1..=y + 1).flat_map(|yy| (x - 1..=x + 1).map(move |xx| (xx, yy))).map(|(xx, yy)| grey(&r, xx, yy)).min();
            check_greys(&[round.unwrap_or(255)], &[darkest], CORNER_GREYS, &format!("{at}: the darkest round ({x}, {y})"));
        }
    }
}

#[test]
fn at_125_percent_thin_sides_sit_on_whole_pixels_with_their_own_fringes_and_a_1_point_side_falls_where_it_is() {
    // The 125% screen draws lines of 0.40 and 1.25 pixels (0.24 and 0.75 points) on the middle of a row at both places: the first one row of
    // black, the second a black row with an eighth of its colour each side (grey 223), its own weight's ink centred. A line of 1.67 pixels
    // (1 point) falls where it is: two rows of 43 on the edge of two rows, and 139, 0 and 202 when 0.625 of a pixel above it. Before, every
    // weight fell where it was: 0.24 points was two rows of half its darkness on the edge, and 0.75 points two rows of 96.
    check_sides(AT_125, &R1_125, "125%");
}

#[test]
fn at_125_percent_the_corners_hold_the_sides_colour_and_a_1_point_corner_its_fringes() {
    // At 0.24 and 0.75 points each corner's pixel and its neighbours are black, as the sides are; at 0.75 points the pixel diagonally inside a
    // corner holds both sides' fringes (grey 195 on the screen, where a side's is 223). At 1 point the corners are where the sides' halves meet,
    // and the darkest pixel of each is the screen's within `CORNER_GREYS`. Two kinds of pixel differ more: those outside a corner that only the
    // round join reaches (`SMALL_JOIN_GREYS`), and the pixel where the outline closes, the lower left, which the screen draws darker (20) than
    // the side it lies on (43), as though the outline's two ends overlapped there. RDrawCraft joins that corner as it joins the others,
    // so that pixel is held to the side's 43.
    check_corners(AT_125, &R1_CORNERS_125, Some(43), "125%");
    for moved in [false, true] {
        let (r, (x0, x1, y0, y1)) = r1(AT_125, 0.75, moved);
        for (x, y) in [(x0 + 1, y0 - 1), (x1 - 1, y0 - 1), (x1 - 1, y1 + 1), (x0 + 1, y1 + 1)] {
            check_greys(&[grey(&r, x, y)], &[195], SIDE_GREYS * 2, &format!("125%, 0.75 points: inside the corner at ({x}, {y})"));
        }
    }
}

#[test]
fn at_100_percent_every_measured_weight_sits_on_whole_pixels_and_1_point_with_its_own_fringes() {
    // The 100% screen keeps one darkest row at all three weights through the half-pixel move: 0.24 and 0.75 points (0.32 and 0.99 of its
    // pixel) a single near-black row, 1 point (1.32 pixels) a black row with grey 214 each side, its own weight's ink centred, at both places;
    // all four corners reach black. Unlike 125%, where 1 point is 1.67 pixels and falls where it is. RDrawCraft's own window at a display
    // scaling of 1 draws 96 pixels to the inch (0.32, 1.00 and 1.33 pixels) and sits on the same rows with fringes a byte or two apart.
    for screen in [AT_100, OWN_100] {
        let at = format!("{} pixels to the inch", screen.ppi);
        check_sides(screen, &R1_100, &at);
        check_corners(screen, &R1_CORNERS_100, None, &at);
    }
}

/// What scans along the sides of the dashed rectangle of R2 read, in pixels along its path from the first vertex ([`read_cadence`]).
#[derive(Debug)]
struct Cadence {
    /// How far before the first vertex the first mark's ink reaches.
    lead: f64,
    /// Along the bottom from the first vertex: the first mark, then a gap, a mark, a gap, a mark and a gap.
    runs: [f64; 6],
    /// At the lower right, upper right and upper left corners: the piece of the mark before the corner and the piece after it.
    corners: [(f64, f64); 3],
    /// The gap after the piece past the upper left corner.
    gap_past_upper_left: f64,
    /// Where the path closes: the last whole mark on the left side, the gap the path leaves from it to the first vertex, the white the left
    /// side's scan sees of that gap, and the first mark's ink at the foot of the scan.
    closure: [f64; 4],
    /// The repeat, from one mark's start to the next, along the middle of the bottom side.
    cycles: Vec<f64>,
}

/// The dashed rectangle of R2 on a screen: 2.05 by 1.05 inches from (1, 1) inches, 1.5 points, pattern 2.
fn r2(screen: Screen, cap: u32) -> Rendered {
    screen.draw(&letter_rect(2.05, 1.05, 1.0, 1.5, 2, cap))
}

/// Where a scan's ink crosses a half (grey 127.5), read along a straight line between neighbouring pixels: the place and whether it rises.
fn halves(scan: &[(f64, f64)]) -> Vec<(f64, bool)> {
    scan.windows(2)
        .filter_map(|w| {
            let ((s0, a), (s1, b)) = (w[0], w[1]);
            ((a < 0.5) != (b < 0.5)).then(|| (s0 + (0.5 - a) / (b - a) * (s1 - s0), b >= 0.5))
        })
        .collect()
}

/// The first crossing after `from` that rises (or falls), and the last before `to`.
fn first_after(found: &[(f64, bool)], from: f64, rising: bool) -> f64 {
    found.iter().find(|(s, r)| *s > from && *r == rising).map_or(f64::NAN, |(s, _)| *s)
}
fn last_before(found: &[(f64, bool)], to: f64, rising: bool) -> f64 {
    found.iter().rev().find(|(s, r)| *s < to && *r == rising).map_or(f64::NAN, |(s, _)| *s)
}

/// Reads the dashes of R2 off a screen's frame, as the screen was read: along each side, the row or column of pixels its line falls in, each
/// pixel at its middle's distance along the path from the first vertex.
fn read_cadence(r: &Rendered, screen: Screen) -> Cadence {
    let ((x0, y0), w, h) = (screen.origin(), 2.05 * screen.ppi, 1.05 * screen.ppi);
    let (x1, y1) = (x0 + w, y0 - h);
    let perimeter = 2.0 * (w + h);
    let at = Screen::pixel;
    let columns = || (x0 - 6.0) as u32..(x1 + 6.0) as u32;
    let rows = || (y1 - 6.0) as u32..(y0 + 6.0) as u32;
    let middle = |k: u32| f64::from(k) + 0.5;
    let bottom: Vec<_> = columns().map(|c| (middle(c) - x0, ink(r, c, at(y0)))).collect();
    let right: Vec<_> = rows().rev().map(|k| (w + y0 - middle(k), ink(r, at(x1), k))).collect();
    let top: Vec<_> = columns().rev().map(|c| (w + h + x1 - middle(c), ink(r, c, at(y1)))).collect();
    let left: Vec<_> = rows().map(|k| (2.0 * w + h + middle(k) - y1, ink(r, at(x0), k))).collect();
    let (bottom, right, top, left) = (halves(&bottom), halves(&right), halves(&top), halves(&left));
    let start = first_after(&bottom, -5.0, true);
    let mut along = [first_after(&bottom, start, false), 0.0, 0.0, 0.0, 0.0, 0.0];
    let mut last = along[0];
    for (k, rising) in [(1, true), (2, false), (3, true), (4, false), (5, true)] {
        let next = first_after(&bottom, last, rising);
        along[k] = next - last;
        last = next;
    }
    let (c1, c2, c3) = (w, w + h, 2.0 * w + h);
    let past_upper_left = first_after(&left, c3, false);
    let end_of_last = last_before(&left, perimeter - 1.0, false);
    let foot = first_after(&left, end_of_last, true);
    let rises: Vec<f64> = bottom.iter().filter(|(s, rising)| *rising && *s > 5.0 && *s < w - 30.0).map(|(s, _)| *s).collect();
    Cadence {
        lead: -start,
        runs: along,
        corners: [
            (c1 - last_before(&bottom, c1, true), first_after(&right, c1, false) - c1),
            (c2 - last_before(&right, c2, true), first_after(&top, c2, false) - c2),
            (c3 - last_before(&top, c3, true), past_upper_left - c3),
        ],
        gap_past_upper_left: first_after(&left, past_upper_left, true) - past_upper_left,
        closure: [end_of_last - last_before(&left, end_of_last, true), perimeter - end_of_last, foot - end_of_last, perimeter - foot],
        cycles: rises.windows(2).map(|p| p[1] - p[0]).collect(),
    }
}

/// What the dashes of R2 are by the line specs on a screen (the rule: no fitting, the path's end
/// cuts what it falls on): the marks as seen, the corners' pieces, the gap the path leaves at its end, with the first mark's band covering
/// half a weight of the left side's scan.
fn cadence_by_the_specs(screen: Screen, cap: u32) -> Cadence {
    let u = 1.5 * screen.ppi / 72.0;
    let (w, h) = (2.05 * screen.ppi, 1.05 * screen.ppi);
    let perimeter = 2.0 * (w + h);
    let period = 12.0 * u;
    let seen = |k: f64| if cap == 1 { (k * period, k * period + 8.0 * u) } else { (k * period - u / 2.0, k * period + 7.5 * u) };
    let piece = |c: f64| {
        let (a, b) = seen((c / period).floor());
        assert!(a <= c && c <= b, "the sizes put every corner in a mark: {c} is not in {a} to {b}");
        (c - a, b - c)
    };
    let last = seen(((perimeter - 8.0 * u) / period).floor());
    let gap = perimeter - last.1;
    Cadence {
        lead: -seen(0.0).0,
        runs: [seen(0.0).1, 4.0 * u, 8.0 * u, 4.0 * u, 8.0 * u, 4.0 * u],
        corners: [piece(w), piece(w + h), piece(2.0 * w + h)],
        gap_past_upper_left: 4.0 * u,
        closure: [8.0 * u, gap, gap - u / 2.0, u / 2.0],
        cycles: vec![period],
    }
}

/// How close a reading must be to what it should be: each length, the piece before the upper right corner, the two the left side's scan
/// reads at the closure (the white it sees of the cut gap and the first mark's ink at its foot), and each repeat (a repeat that is no whole
/// number of pixels meets them at another place each time; on average it is held to a twentieth of a pixel).
#[derive(Clone, Copy)]
struct Slack {
    lengths: f64,
    upper_right: f64,
    closure_scan: f64,
    repeat: f64,
}

/// One of the screen's pixels everywhere, its stated accuracy, and the repeat exact: what a reading is held to unless a test says otherwise.
const SCREEN_PIXEL: Slack = Slack { lengths: 1.0, upper_right: 1.0, closure_scan: 1.0, repeat: 0.05 };

fn check_cadence_against(found: &Cadence, expected: &Cadence, slack: Slack, at: &str) {
    let t = slack.lengths;
    let mut pairs: Vec<(f64, f64, f64)> = vec![
        (found.lead, expected.lead, t),
        (found.gap_past_upper_left, expected.gap_past_upper_left, t),
        (found.corners[0].0, expected.corners[0].0, t),
        (found.corners[0].1, expected.corners[0].1, t),
        (found.corners[1].0, expected.corners[1].0, slack.upper_right),
        (found.corners[1].1, expected.corners[1].1, t),
        (found.corners[2].0, expected.corners[2].0, t),
        (found.corners[2].1, expected.corners[2].1, t),
        (found.closure[0], expected.closure[0], t),
        (found.closure[1], expected.closure[1], t),
        (found.closure[2], expected.closure[2], slack.closure_scan),
        (found.closure[3], expected.closure[3], slack.closure_scan),
    ];
    pairs.extend(found.runs.iter().zip(expected.runs).map(|(f, e)| (*f, e, t)));
    for (f, e, t) in pairs {
        assert!((f - e).abs() <= t, "{at}: {f} where {e} (tolerance {t})\nfound {found:?}\nexpected {expected:?}");
    }
    let period = expected.cycles[0];
    let mean = found.cycles.iter().sum::<f64>() / found.cycles.len().max(1) as f64;
    assert!(found.cycles.len() >= 3 && (mean - period).abs() < 0.05, "{at}: the repeat {:?}, not {period}", found.cycles);
    assert!(found.cycles.iter().all(|c| (c - period).abs() <= slack.repeat), "{at}: the repeat {:?}, not {period}", found.cycles);
}

/// The dashes on the 125% screen, in its pixels, for `LineCap` 0 and 1. Its lengths come from half-grey crossings read as these are, and are
/// good to about one of its pixels.
fn r2_measured_125(cap: u32) -> Cadence {
    if cap == 1 {
        Cadence {
            lead: 0.50,
            runs: [19.50, 10.00, 20.00, 10.00, 20.00, 10.00],
            corners: [(6.50, 14.50), (11.50, 8.50), (17.50, 1.50)],
            gap_past_upper_left: 10.00,
            closure: [20.00, 4.50, 2.83, 1.67],
            cycles: vec![30.0],
        }
    } else {
        Cadence {
            lead: 0.53,
            runs: [18.11, 10.36, 19.64, 10.36, 19.64, 10.36],
            corners: [(7.53, 13.11), (12.54, 7.11), (18.54, 0.67)],
            gap_past_upper_left: 9.83,
            closure: [19.61, 5.89, 4.22, 1.67],
            cycles: vec![30.0],
        }
    }
}

/// The dashes on the 100% screen (its view at 95 pixels to the inch), in its pixels, for `LineCap` 0 and 1, read the same way and good to
/// about one of its pixels.
fn r2_measured_100(cap: u32) -> Cadence {
    if cap == 1 {
        Cadence {
            lead: 0.50,
            runs: [15.40, 7.95, 15.80, 7.87, 15.74, 7.93],
            corners: [(5.25, 11.54), (8.09, 6.89), (13.66, 1.18)],
            gap_past_upper_left: 7.92,
            closure: [15.89, 3.60, 2.11, 1.49],
            cycles: vec![23.75],
        }
    } else {
        Cadence {
            lead: 0.50,
            runs: [14.13, 8.33, 15.33, 8.42, 15.31, 8.32],
            corners: [(6.13, 10.37), (8.81, 5.61), (14.47, 0.36)],
            gap_past_upper_left: 7.97,
            closure: [15.46, 4.80, 3.30, 1.49],
            cycles: vec![23.75],
        }
    }
}

#[test]
fn at_125_percent_a_dashed_rectangle_starts_on_its_first_vertex_runs_on_round_every_corner_and_cuts_its_last_gap() {
    // The 125% screen: 1.5 points is 2.5 pixels, so pattern 2 repeats every 30. Under both caps the first mark covers the first vertex, the
    // pattern runs on round all four corners, and the perimeter (744 pixels, 24 repeats and 24 pixels) ends in a cut gap: 5.89 pixels of path
    // under `LineCap` 0, of which the left side's scan sees 4.22 white, the first horizontal mark covering the last 1.67 of it. RDrawCraft reads
    // within one of the screen's pixels of every length, the screen's own accuracy, and repeats at exactly 30: it already drew this before the
    // thin-line change, which leaves a 2.5 pixel line alone. What is left is half a pixel along each side, one way on the sides drawn right
    // and down and the other on the sides drawn up and left, and a first round cap that reaches half a pixel less far on the screen.
    for cap in [0, 1] {
        let found = read_cadence(&r2(AT_125, cap), AT_125);
        check_cadence_against(&found, &r2_measured_125(cap), SCREEN_PIXEL, &format!("125%, cap {cap}, against the screen"));
        check_cadence_against(&found, &cadence_by_the_specs(AT_125, cap), SCREEN_PIXEL, &format!("125%, cap {cap}, against the specs"));
    }
}

#[test]
fn at_100_percent_a_dashed_rectangle_starts_on_its_first_vertex_runs_on_round_every_corner_and_cuts_its_last_gap() {
    // The 100% screen, its view at 95 pixels to the inch: 1.5 points is 1.98 pixels, a repeat of 23.75 that meets the pixels at another place
    // each time, a perimeter of 589 (24 repeats and 19 pixels) and a cut gap of 4.80 pixels of path under `LineCap` 0 and 3.60 under 1, of
    // which the left side's scan sees 3.30 and 2.11 white. RDrawCraft reads within one of the screen's pixels of every length but these, each
    // where the screen's own readings depart from its pattern or from where the line specs put an end:
    // - the piece of mark before the upper right corner (8.81 and 8.09 on the screen, about 10.3 and 9.4 here): the screen's first marks put
    //   the start of that mark, the thirteenth, at 283.7 along the path and its corner reading puts it at 285.7, 2 pixels off its own repeat,
    //   and RDrawCraft's is where the repeat puts it; held to 2 pixels;
    // - under `LineCap` 1, what the left side's scan reads at the closure (2.11 white and a foot of 1.49 on the screen): RDrawCraft's first mark
    //   starts on the vertex, so its flat end lies on the middle of the scan's pixel there and covers half of it, and the
    //   white and the foot are read off a half-grey; they are not compared, and that half is checked instead. The screen draws a flat cap's
    //   mark from half a pixel before the vertex (its lead of 0.50), so it covers the whole pixel.
    for cap in [0, 1] {
        let found = read_cadence(&r2(AT_100, cap), AT_100);
        let closure_scan = if cap == 1 { f64::INFINITY } else { 1.0 };
        let against_screen = Slack { upper_right: 2.0, closure_scan, repeat: 0.3, ..SCREEN_PIXEL };
        check_cadence_against(&found, &r2_measured_100(cap), against_screen, &format!("100%, cap {cap}, against the screen"));
        let against_specs = Slack { closure_scan, repeat: 0.3, ..SCREEN_PIXEL };
        check_cadence_against(&found, &cadence_by_the_specs(AT_100, cap), against_specs, &format!("100%, cap {cap}, against the specs"));
    }
    let r = r2(AT_100, 1);
    let (x0, y0) = AT_100.origin();
    let half = ink(&r, Screen::pixel(x0), Screen::pixel(y0));
    assert!((half - 0.5).abs() < 0.02, "100%, cap 1: the first mark covers half of the left side's pixel at the vertex: {half}");
    // RDrawCraft's own window at a display scaling of 1 (96 pixels to the inch) draws the same dashes by the specs: 1.5 points is 2 pixels. At
    // the same phase a flat cap's first mark again covers half of the left side's pixel at the vertex.
    for cap in [0, 1] {
        let found = read_cadence(&r2(OWN_100, cap), OWN_100);
        let slack = Slack { closure_scan: if cap == 1 { f64::INFINITY } else { 1.0 }, ..SCREEN_PIXEL };
        check_cadence_against(&found, &cadence_by_the_specs(OWN_100, cap), slack, &format!("96 to the inch, cap {cap}, against the specs"));
    }
}
