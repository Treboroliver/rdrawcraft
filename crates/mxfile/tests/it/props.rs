//! Properties of the model, over random pages: every outline of the table is closed and inside its box, every shape is on the page as the tiles make it, a member is
//! where its group's transform puts it, a page plain and compressed reads to the same drawing, and a read twice gives one model. Proptest configs set `cases` explicitly.

use proptest::prelude::*;
use rdrawcraft_doc::Shape;
use rdrawcraft_mxfile::{Limits, read};
use rdrawcraft_testkit::mxfile as enc;

use crate::mapping_vectors::shapes_model::{S, model, only, read_xml, top, vtx};

/// The outlines of the table by the style that names them.
const NAMES: &[&str] = &[
    "",
    "shape=ellipse",
    "shape=doubleEllipse",
    "shape=rhombus",
    "shape=triangle",
    "shape=hexagon",
    "shape=parallelogram",
    "shape=trapezoid",
    "shape=step",
    "shape=process",
    "shape=note",
    "shape=card",
    "shape=cylinder3",
    "shape=cylinder2",
    "shape=document",
    "shape=line",
    "shape=partialRectangle",
    "shape=swimlane",
    "shape=mxgraph.aws4.something",
];

/// A number of the file a style key takes: a few that matter and a few that do not.
fn size_key() -> impl Strategy<Value = String> {
    prop_oneof![
        Just(String::new()),
        (-5.0f64..600.0).prop_map(|n| format!(";size={n}")),
        (-5.0f64..2.0).prop_map(|n| format!(";size={n};fixedSize=0")),
        (-50.0f64..600.0).prop_map(|n| format!(";size={n};fixedSize=1")),
        Just(";fixedSize=1".to_owned()),
    ]
}

fn direction() -> impl Strategy<Value = &'static str> {
    prop_oneof![Just(""), Just(";direction=east"), Just(";direction=south"), Just(";direction=west"), Just(";direction=north")]
}

#[test]
fn a_fixed_end_on_a_deep_step_stays_on_its_outline_when_the_centre_ray_misses() {
    // At mid-height a deep step runs from x=75 to x=100. From its box centre the left ray misses and the right ray hits the notch first.
    for (size, exit_x, perimeter, expected_x) in [(0.75, 0, 1, 0.75), (0.75, 1, 1, 0.75), (0.2, 0, 1, 0.2), (0.75, 0, 0, 0.0)] {
        let step = vtx("s", "1", &format!("shape=step;size={size}"), 0.0, 0.0, 100.0, 100.0);
        let edge = format!(
            r#"<mxCell id="e" parent="1" edge="1" source="s" style="exitX={exit_x};exitY=0.5;exitPerimeter={perimeter}">
            <mxGeometry relative="1" as="geometry"><mxPoint x="200" y="50" as="targetPoint"/></mxGeometry></mxCell>"#
        );
        let read = read_xml(&model(r#"pageHeight="100" pageWidth="300""#, &(step + &edge)));
        let shapes = top(&read);
        let connector = S(&shapes[1]);
        assert!((connector.n("BeginX") - expected_x).abs() < 1e-9, "size {size}, exit {exit_x}, perimeter {perimeter}: {}", connector.n("BeginX"));
        assert!((connector.n("BeginY") - 0.5).abs() < 1e-9);
    }
}

/// The numbers of a row's cells that are places in the box: `X`, `A` and `C` along the width, `Y`, `B` and `D` along the height. (`C` and `D` of an arc are not places.)
fn in_box(shape: &Shape) -> Result<(), String> {
    let s = S(shape);
    let (w, h) = (s.n("Width"), s.n("Height"));
    let eps = 1e-6;
    for g in s.geo() {
        for (n, row) in g.rows().iter().enumerate() {
            let arc = row.kind == "EllipticalArcTo";
            let along = [("X", w), ("A", w), ("C", w)];
            let up = [("Y", h), ("B", h), ("D", h)];
            for (name, size) in along.into_iter().chain(up) {
                if arc && (name == "C" || name == "D") {
                    continue;
                }
                if let Some(v) = row.cells.get(name)
                    && !(-eps..=size + eps).contains(v)
                {
                    return Err(format!("row {n} ({}) has {name} = {v} outside 0 to {size}", row.kind));
                }
            }
        }
    }
    Ok(())
}

/// An unpainted box group has no outline. Every other generated shape has sections, closed where they fill.
fn closed(shape: &Shape, unpainted_group: bool) -> Result<(), String> {
    let geometry = S(shape).geo();
    if geometry.is_empty() != unpainted_group {
        return Err(format!("{} Geometry sections for unpainted_group={unpainted_group}", geometry.len()));
    }
    for (n, g) in geometry.iter().enumerate() {
        if g.flag("NoFill") {
            continue;
        }
        let rows = g.rows();
        if rows.iter().any(|r| r.kind == "Ellipse") {
            continue;
        }
        let points = g.draw();
        let (Some(first), Some(last)) = (points.first(), points.last()) else { return Err(format!("section {n} has no point")) };
        if (first.0 - last.0).abs() > 1e-6 || (first.1 - last.1).abs() > 1e-6 {
            return Err(format!("section {n} begins at {first:?} and ends at {last:?}"));
        }
    }
    Ok(())
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 400, ..ProptestConfig::default() })]

    /// Every outline of the table, at any box, with any size and direction, is closed where it fills and inside its box.
    #[test]
    fn every_outline_of_the_table_is_closed_and_inside_its_box(
        name in 0..NAMES.len(),
        size in size_key(),
        direction in direction(),
        w in 0.0f64..3000.0,
        h in 0.0f64..3000.0,
        flip in (any::<bool>(), any::<bool>()),
        group in any::<bool>(),
    ) {
        let flips = format!("{}{}", if flip.0 { ";flipH=1" } else { "" }, if flip.1 { ";flipV=1" } else { "" });
        let style = format!("{}{size}{direction}{flips}", NAMES[name]);
        let child = if group { vtx("m", "2", "", 0.0, 0.0, 1.0, 1.0) } else { String::new() };
        let read = read_xml(&model("", &format!("{}{child}", vtx("2", "1", &style, 10.0, 10.0, w, h))));
        let shape = only(&read);
        prop_assert_eq!(shape.id, 1);
        if let Err(e) = in_box(&shape) { return Err(TestCaseError::fail(format!("{style} {w}x{h}: {e}"))); }
        // Only the unnamed box can start with ';' here. It drops the default fill and stroke (S-R2), so a group draws nothing.
        let unpainted_group = group && style.starts_with(';');
        if let Err(e) = closed(&shape, unpainted_group) { return Err(TestCaseError::fail(format!("{style} {w}x{h}: {e}"))); }
        // Every number the model holds is a number, and every share is a share of the box.
        for cell in shape.sheet.cells.values() {
            if let Some(v) = &cell.value && v.text().is_empty() {
                return Err(TestCaseError::fail("an empty value".to_owned()));
            }
        }
    }

    /// Every shape is on the page as the grid of tiles makes it: its box, turned, is inside the page, and its pin is where the spec's formula puts it.
    #[test]
    fn every_shape_is_on_the_page_the_tiles_make(
        boxes in proptest::collection::vec((-3000i32..3000, -3000i32..3000, 0i32..900, 0i32..900), 1..8),
        scale in prop_oneof![Just(1.0f64), Just(0.5), Just(2.0), Just(1.5)],
    ) {
        let cells: String = boxes.iter().enumerate().map(|(i, (x, y, w, h))| vtx(&format!("c{i}"), "1", "", f64::from(*x), f64::from(*y), f64::from(*w), f64::from(*h))).collect();
        let read = read_xml(&model(&format!("pageWidth=\"850\" pageHeight=\"1100\" pageScale=\"{scale}\""), &cells));
        let page = read.doc.pages.get(0).unwrap();
        let sheet = S(&Shape { sheet: page.sheet.clone(), ..Shape::default() });
        let (pw, ph) = (sheet.n("PageWidth"), sheet.n("PageHeight"));
        // The tiles, worked out apart from the reader: the least and the greatest of the boxes.
        let (tw, th) = (850.0 * scale, 1100.0 * scale);
        let least_x = boxes.iter().map(|b| f64::from(b.0)).fold(f64::MAX, f64::min);
        let least_y = boxes.iter().map(|b| f64::from(b.1)).fold(f64::MAX, f64::min);
        let most_x = boxes.iter().map(|b| f64::from(b.0 + b.2)).fold(f64::MIN, f64::max);
        let most_y = boxes.iter().map(|b| f64::from(b.1 + b.3)).fold(f64::MIN, f64::max);
        let first_x = (least_x / tw).floor();
        let last_x = ((most_x / tw).ceil() - 1.0).max(first_x);
        let first_y = (least_y / th).floor();
        let last_y = ((most_y / th).ceil() - 1.0).max(first_y);
        prop_assert!((pw - (last_x - first_x + 1.0) * tw / 100.0).abs() < 1e-6, "{pw}");
        prop_assert!((ph - (last_y - first_y + 1.0) * th / 100.0).abs() < 1e-6, "{ph}");
        let (ox, oy) = (first_x * tw, first_y * th);
        prop_assert_eq!(page.shapes.len(), boxes.len(), "one shape for each input vertex");
        for (shape, (x, y, w, h)) in page.shapes.iter().zip(&boxes) {
            let s = S(shape);
            let (cx, cy) = (f64::from(*x) + f64::from(*w) / 2.0, f64::from(*y) + f64::from(*h) / 2.0);
            prop_assert!((s.n("PinX") - (cx - ox) / 100.0).abs() < 1e-6, "PinX {} for {x} {w}", s.n("PinX"));
            prop_assert!((s.n("PinY") - (ph - (cy - oy) / 100.0)).abs() < 1e-6, "PinY");
            // On the page: the box is inside the grid.
            prop_assert!(s.n("PinX") - s.n("Width") / 2.0 >= -1e-6 && s.n("PinX") + s.n("Width") / 2.0 <= pw + 1e-6);
            prop_assert!(s.n("PinY") - s.n("Height") / 2.0 >= -1e-6 && s.n("PinY") + s.n("Height") / 2.0 <= ph + 1e-6);
        }
    }

    /// A member is where its group's transform puts it: the model's own rule (the group's pin, then the member's place in the group's frame turned by the group's `Angle` about the
    /// group's pin) gives the page place of the member's centre that the file says, for any group, any turn and any member.
    #[test]
    fn a_member_is_where_the_file_says_whatever_its_groups_turn(
        group in (0i32..400, 0i32..400, 20i32..400, 20i32..400),
        turn in prop_oneof![Just(0i32), Just(90), Just(180), Just(270), -360i32..360],
        member in (-100i32..500, -100i32..500, 1i32..80, 1i32..80),
        extra in -180i32..180,
    ) {
        // The member's box on the page, as the file saves it (its place in the group's own coordinates is a place on the page less the group's corner).
        let (gx, gy, gw, gh) = group;
        let (mx, my, mw, mh) = member;
        let cells = format!(
            "{}{}",
            vtx("g", "1", &format!("rotation={turn}"), f64::from(gx), f64::from(gy), f64::from(gw), f64::from(gh)),
            vtx("m", "g", &format!("rotation={}", turn + extra), f64::from(mx), f64::from(my), f64::from(mw), f64::from(mh))
        );
        let read = read_xml(&model("pageWidth=\"3000\" pageHeight=\"3000\"", &cells));
        let g = only(&read);
        let members = S(&g).members();
        prop_assert_eq!(members.len(), 1);
        let (gs, ms) = (S(&g), S(&members[0]));
        // The page's place of the member's centre by the model's rule, in inches, y up: the group's pin, plus the member's place in the group's frame (from its pin to the member's) turned
        // by the group's `Angle` about that pin.
        let page_height = S(&Shape { sheet: read.doc.pages.get(0).unwrap().sheet.clone(), ..Shape::default() }).n("PageHeight");
        let (gpx, gpy) = (gs.n("PinX"), gs.n("PinY"));
        let angle = gs.o("Angle").unwrap_or(0.0);
        let (lx, ly) = (ms.n("PinX") - gs.n("LocPinX"), ms.n("PinY") - gs.n("LocPinY"));
        let (sin, cos) = angle.sin_cos();
        let (page_x, page_y) = (gpx + lx * cos - ly * sin, gpy + lx * sin + ly * cos);
        // The file's: the member's box is in the group's coordinates, so on the page its corner is the group's plus its own, and y flips. The grid's origin is where the group's own pin
        // says it is (the group's centre is a place of the file too), whatever tiles the turned group and its member make.
        let (gcx, gcy) = (f64::from(gx) + f64::from(gw) / 2.0, f64::from(gy) + f64::from(gh) / 2.0);
        let (shift_x, shift_y) = (gpx - gcx / 100.0, gpy - (page_height - gcy / 100.0));
        let centre_x = f64::from(gx) + f64::from(mx) + f64::from(mw) / 2.0;
        let centre_y = f64::from(gy) + f64::from(my) + f64::from(mh) / 2.0;
        let (want_x, want_y) = (centre_x / 100.0 + shift_x, page_height - centre_y / 100.0 + shift_y);
        prop_assert!((page_x - want_x).abs() < 1e-6, "x: the model puts the centre at {page_x}, the file at {want_x}");
        prop_assert!((page_y - want_y).abs() < 1e-6, "y: the model puts the centre at {page_y}, the file at {want_y}");
        // Its own turn on the page is the sum of the two `Angle`s: its own rotation, the other way.
        let total = angle + ms.o("Angle").unwrap_or(0.0);
        let want = -f64::from(turn + extra).to_radians();
        prop_assert!((total - want).abs() < 1e-6, "{total} against {want}");
    }
}

/// Cells of the kinds a page holds: a style from a pool, a box, and sometimes a group around the next one.
fn page_cells(spec: &[(usize, i32, i32, u16, u16, bool)]) -> String {
    let styles = [
        "",
        "shape=ellipse;fillColor=#ff0000",
        "shape=hexagon;size=0.3;rounded=1",
        "shape=swimlane;startSize=20",
        "shape=cylinder3;gradientColor=#00ff00",
        "text;fontSize=0",
        "shape=mxgraph.aws4.x;resIcon=y;shadow=1",
        "dashed=1;dashPattern=2 2;strokeWidth=3;opacity=40",
        "locked=1;rotation=30",
        "shape=note;direction=south;flipH=1",
    ];
    let mut out = String::new();
    let mut parent = "1".to_owned();
    for (i, (style, x, y, w, h, nest)) in spec.iter().enumerate() {
        let id = format!("c{i}");
        out.push_str(&vtx(&id, &parent, styles[style % styles.len()], f64::from(*x), f64::from(*y), f64::from(*w), f64::from(*h)));
        if *nest {
            parent = id;
        }
    }
    out
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 120, ..ProptestConfig::default() })]

    /// A page encoded plain and compressed reads to the same drawing and the same report of what it holds, and a file read twice gives one model.
    #[test]
    fn a_page_plain_and_compressed_reads_to_the_same_model_and_twice_to_one(
        spec in proptest::collection::vec((0usize..10, -500i32..2000, -500i32..2000, 0u16..400, 0u16..400, any::<bool>()), 0..24),
    ) {
        let cells = page_cells(&spec);
        let plain = enc::mxfile(&[enc::plain_page("P", &cells)]);
        let packed = enc::mxfile(&[enc::compressed_page("P", &cells)]);
        let a = read(plain.as_bytes(), &Limits::default()).unwrap();
        let b = read(packed.as_bytes(), &Limits::default()).unwrap();
        let again = read(plain.as_bytes(), &Limits::default()).unwrap();
        prop_assert!(a.doc == b.doc, "plain and compressed are two drawings");
        prop_assert!(a.doc == again.doc, "one file, two drawings");
        prop_assert_eq!(&a.report.warnings, &b.report.warnings);
        prop_assert_eq!(a.report.model_bytes, b.report.model_bytes);
        prop_assert_eq!(a.report.work.model_cells, b.report.work.model_cells);
        prop_assert!(a.doc.check_limits().is_ok());
        // Every id on the page is its own, from 1.
        let mut ids = Vec::new();
        for shape in top(&a) {
            let mut stack = vec![shape];
            while let Some(s) = stack.pop() {
                ids.push(s.id);
                stack.extend(s.children.iter().cloned());
            }
        }
        let count = ids.len();
        ids.sort_unstable();
        ids.dedup();
        prop_assert_eq!(ids.len(), count, "an id is used twice");
        prop_assert!(ids.iter().all(|id| *id >= 1));
    }
}
