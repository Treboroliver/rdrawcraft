//! The vectors of the mapping specification, each test named after the vector or the rule it holds the reader to.
//!
//! This file has one section for each task that maps a construct to the model: the first is ' (M-UNIT, M-LAYER, M-SHAPE, M-PROTECT, M-GEO, M-FILL),
//! as the module `shapes_model`. Every input is a page that a test writes by hand from the spec; every
//! drawing a read gives is held to `Document::check_limits`.

// =====: pages, layers, shapes, outlines, fill and groups ===========================================================================================

pub(crate) mod shapes_model {
    use std::collections::BTreeMap;
    use std::sync::Arc;

    use rdrawcraft_doc::{Links, Row, Section, Shape, ShapeType};
    use rdrawcraft_mxfile::{Limits, Read, read};

    /// A tolerance for numbers that went through a division by 100.
    const EPS: f64 = 1e-9;

    pub(crate) fn close(a: f64, b: f64, what: &str) {
        assert!((a - b).abs() < EPS, "{what}: {a} is not {b}");
    }

    /// A file of one page named `P` with the model settings `settings` and the cells `cells` behind the root cell and the first layer, `1`.
    pub(crate) fn model(settings: &str, cells: &str) -> String {
        format!(
            "<mxfile><diagram id=\"p\" name=\"P\"><mxGraphModel {settings}><root><mxCell id=\"0\"/><mxCell id=\"1\" parent=\"0\"/>{cells}</root></mxGraphModel></diagram></mxfile>"
        )
    }

    /// A vertex `id` in `parent` with `style` and the box (`x`, `y`, `w`, `h`), and an empty label.
    pub(crate) fn vtx(id: &str, parent: &str, style: &str, x: f64, y: f64, w: f64, h: f64) -> String {
        format!(
            "<mxCell id=\"{id}\" value=\"\" style=\"{style}\" vertex=\"1\" parent=\"{parent}\"><mxGeometry x=\"{x}\" y=\"{y}\" width=\"{w}\" height=\"{h}\" as=\"geometry\"/></mxCell>"
        )
    }

    /// A read of `xml` with the real limits, whose drawing holds the model's caps.
    pub(crate) fn read_xml(xml: &str) -> Read {
        let read = read(xml.as_bytes(), &Limits::default()).unwrap_or_else(|e| panic!("refused: {e:?}"));
        read.doc.check_limits().expect("the drawing holds the model's caps");
        read
    }

    /// A page of US Letter with `cells` on its first layer.
    pub(crate) fn read_cells(cells: &str) -> Read {
        read_xml(&model("pageWidth=\"850\" pageHeight=\"1100\" pageScale=\"1\"", cells))
    }

    /// A read with the model's `settings`.
    pub(crate) fn read_with(settings: &str, cells: &str) -> Read {
        read_xml(&model(settings, cells))
    }

    /// The shapes of the first page, in order.
    pub(crate) fn top(read: &Read) -> Vec<Arc<Shape>> {
        read.doc.pages.get(0).map(|p| p.shapes.iter().cloned().collect()).unwrap_or_default()
    }

    /// The only shape of the first page.
    pub(crate) fn only(read: &Read) -> Arc<Shape> {
        let shapes = top(read);
        assert_eq!(shapes.len(), 1, "one shape on the page");
        shapes[0].clone()
    }

    /// What a count of a warning class says: `(count, cases)`.
    pub(crate) fn warning(read: &Read, class: &str) -> (u64, Vec<String>) {
        read.report.warnings.get(class).map_or((0, Vec::new()), |n| (n.count, n.cases.clone()))
    }

    /// A shape's cells, read as numbers and text.
    pub(crate) struct S<'a>(pub(crate) &'a Shape);

    impl S<'_> {
        pub(crate) fn has(&self, name: &str) -> bool {
            self.0.sheet.cells.contains_key(name)
        }

        pub(crate) fn o(&self, name: &str) -> Option<f64> {
            self.0.sheet.cells.get(name).and_then(|c| c.value.as_ref()).and_then(rdrawcraft_doc::Value::number)
        }

        pub(crate) fn n(&self, name: &str) -> f64 {
            self.o(name).unwrap_or_else(|| panic!("no number in {name}: {:?}", self.0.sheet.cells.get(name)))
        }

        pub(crate) fn t(&self, name: &str) -> Option<String> {
            self.0.sheet.cells.get(name).and_then(|c| c.value.as_ref()).map(|v| v.text().to_owned())
        }

        pub(crate) fn f(&self, name: &str) -> Option<String> {
            self.0.sheet.cells.get(name).and_then(|c| c.formula.text()).map(str::to_owned)
        }

        pub(crate) fn u(&self, name: &str) -> Option<String> {
            self.0.sheet.cells.get(name).and_then(|c| c.unit.as_deref()).map(str::to_owned)
        }

        /// The `Geometry` sections in the order of their `IX`.
        pub(crate) fn geo(&self) -> Vec<G> {
            let (w, h) = (self.o("Width").unwrap_or(0.0), self.o("Height").unwrap_or(0.0));
            let mut sections: Vec<&Arc<Section>> = self.0.sheet.sections.iter().filter(|s| s.name.as_str() == "Geometry").collect();
            sections.sort_by_key(|s| s.ix);
            sections.into_iter().map(|s| G { section: s.clone(), w, h }).collect()
        }

        /// The rows of the `User` section, by name, as text.
        pub(crate) fn user(&self) -> BTreeMap<String, String> {
            let mut out = BTreeMap::new();
            for s in self.0.sheet.sections.iter().filter(|s| s.name.as_str() == "User") {
                for row in &s.rows {
                    let value = row.cells.get("Value").and_then(|c| c.value.as_ref()).map(|v| v.text().to_owned()).unwrap_or_default();
                    out.insert(row.name.as_deref().unwrap_or("").to_owned(), value);
                }
            }
            out
        }

        pub(crate) fn members(&self) -> Vec<Arc<Shape>> {
            self.0.children.iter().cloned().collect()
        }
    }

    /// One `Geometry` section.
    pub(crate) struct G {
        pub(crate) section: Arc<Section>,
        w: f64,
        h: f64,
    }

    /// A row of a path: its type and the numbers of its cells.
    #[derive(Debug, Clone)]
    pub(crate) struct R {
        pub(crate) kind: String,
        pub(crate) cells: BTreeMap<String, f64>,
        pub(crate) formulas: BTreeMap<String, String>,
    }

    impl G {
        /// `NoFill`, `NoLine` and `NoShow`: 1 only when the section holds the cell with value 1.
        pub(crate) fn flag(&self, name: &str) -> bool {
            self.section.cells.get(name).and_then(|c| c.value.as_ref()).and_then(rdrawcraft_doc::Value::number) == Some(1.0)
        }

        pub(crate) fn rows(&self) -> Vec<R> {
            self.section
                .rows
                .iter()
                .map(|row: &Arc<Row>| R {
                    kind: row.row_type.as_deref().unwrap_or("").to_owned(),
                    cells: row
                        .cells
                        .iter()
                        .filter_map(|(k, c)| c.value.as_ref().and_then(rdrawcraft_doc::Value::number).map(|n| (k.as_str().to_owned(), n)))
                        .collect(),
                    formulas: row.cells.iter().filter_map(|(k, c)| c.formula.text().map(|f| (k.as_str().to_owned(), f.to_owned()))).collect(),
                })
                .collect()
        }

        /// The rows' own points as shares of the box in draw.io's frame (y down), for the rows that are a point: `MoveTo`, `LineTo` and the end of an arc.
        pub(crate) fn draw(&self) -> Vec<(f64, f64)> {
            self.rows()
                .iter()
                .filter(|r| matches!(r.kind.as_str(), "MoveTo" | "LineTo" | "EllipticalArcTo"))
                .map(|r| (share(r.cells["X"], self.w), 1.0 - share(r.cells["Y"], self.h)))
                .collect()
        }

        pub(crate) fn kinds(&self) -> Vec<String> {
            self.rows().into_iter().map(|r| r.kind).collect()
        }
    }

    fn share(v: f64, size: f64) -> f64 {
        if size == 0.0 { 0.0 } else { v / size }
    }

    pub(crate) fn same_points(got: &[(f64, f64)], want: &[(f64, f64)], what: &str) {
        assert_eq!(got.len(), want.len(), "{what}: {got:?} against {want:?}");
        for (g, w) in got.iter().zip(want) {
            assert!((g.0 - w.0).abs() < 1e-6 && (g.1 - w.1).abs() < 1e-6, "{what}: {got:?} against {want:?}");
        }
    }

    // ------------------------------------------------------------------------------------------------------------------------------------------------ pages and frames

    #[test]
    fn v1_a_shape_is_in_inches_with_its_y_flipped_on_a_page_that_is_one_tile() {
        let read = read_cells(&vtx("2", "1", "", 100.0, 200.0, 120.0, 60.0));
        let page = read.doc.pages.get(0).unwrap();
        let sheet = S(&Shape { sheet: page.sheet.clone(), ..Shape::default() });
        close(sheet.n("PageWidth"), 8.5, "PageWidth");
        close(sheet.n("PageHeight"), 11.0, "PageHeight");
        assert_eq!((sheet.u("PageWidth").as_deref(), sheet.u("PageHeight").as_deref()), (Some("IN"), Some("IN")));
        let shape = only(&read);
        let s = S(&shape);
        close(s.n("Width"), 1.2, "Width (a Width of 1.25 is 96 px to the inch)");
        close(s.n("Height"), 0.6, "Height");
        close(s.n("PinX"), 1.6, "PinX");
        close(s.n("PinY"), 8.7, "PinY (2.3 is a y that was not flipped)");
        assert_eq!(
            [s.u("Width"), s.u("Height"), s.u("PinX"), s.u("PinY")],
            [Some("IN".to_owned()), Some("IN".to_owned()), Some("IN".to_owned()), Some("IN".to_owned())]
        );
        assert_eq!(
            (s.f("LocPinX").as_deref(), s.f("LocPinY").as_deref()),
            (Some("Width*0.5"), Some("Height*0.5")),
            "the pin is a formula of the size"
        );
        close(s.n("LocPinX"), 0.6, "LocPinX");
        assert_eq!((shape.id, shape.kind.clone(), shape.name.is_none()), (1, ShapeType::Shape, true), "no name: the model shows its own");
        assert_eq!(
            shape.sheet.links,
            Links { line: Some(0), fill: Some(0), text: Some(0) },
            "linked to the root style, as every reader's shapes are"
        );
        assert!(!s.has("Angle") && !s.has("FlipX") && !s.has("FlipY"), "no turn and no flip is no cell");
        assert_eq!(read.doc.styles.len(), 1, "the root style, `No Style`");
        assert_eq!(read.doc.styles.get(0).map(|s| s.id), Some(0));
    }

    #[test]
    fn v2_a_shape_off_the_first_tile_makes_the_page_the_grid_that_holds_every_shape() {
        let cells = format!("{}{}", vtx("2", "1", "", 100.0, 200.0, 120.0, 60.0), vtx("3", "1", "", -50.0, 1150.0, 100.0, 100.0));
        let read = read_cells(&cells);
        let page = read.doc.pages.get(0).unwrap();
        let sheet = S(&Shape { sheet: page.sheet.clone(), ..Shape::default() });
        close(sheet.n("PageWidth"), 17.0, "two tiles across");
        close(sheet.n("PageHeight"), 22.0, "two tiles down");
        let shapes = top(&read);
        let first = S(&shapes[0]);
        close(first.n("PinX"), 10.1, "PinX: 0.01 * (160 + 850), the origin at (-850, 0)");
        close(first.n("PinY"), 19.7, "PinY: 22 - 2.3");
        let second = S(&shapes[1]);
        close(second.n("PinX"), 8.5, "the second shape is centred on x 0, which is the first tile's left side");
        close(second.n("PinY"), 22.0 - 12.0, "PinY");
        assert!(second.n("PinX") - second.n("Width") / 2.0 >= 0.0, "no shape is left of the page");
    }

    #[test]
    fn v3_a_page_scale_makes_the_drawing_tile_bigger_and_writes_the_scales() {
        let read = read_with("pageWidth=\"850\" pageHeight=\"1100\" pageScale=\"1.5\"", &vtx("2", "1", "", 10.0, 10.0, 100.0, 100.0));
        let page = read.doc.pages.get(0).unwrap();
        let sheet = S(&Shape { sheet: page.sheet.clone(), ..Shape::default() });
        close(sheet.n("PageWidth"), 12.75, "PageWidth");
        close(sheet.n("PageHeight"), 16.5, "PageHeight");
        close(sheet.n("PageScale"), 1.0, "PageScale");
        close(sheet.n("DrawingScale"), 1.5, "DrawingScale");
        assert_eq!((sheet.u("PageScale").as_deref(), sheet.u("DrawingScale").as_deref()), (Some("IN"), Some("IN")));
        // A scale of 1 writes neither: the new page's own 1 and 1 stand.
        let read = read_cells(&vtx("2", "1", "", 10.0, 10.0, 100.0, 100.0));
        let page = read.doc.pages.get(0).unwrap();
        let sheet = S(&Shape { sheet: page.sheet.clone(), ..Shape::default() });
        close(sheet.n("PageScale"), 1.0, "PageScale");
        close(sheet.n("DrawingScale"), 1.0, "DrawingScale");
    }

    #[test]
    fn m_page_r2_the_tiles_cover_the_turned_extent_and_a_page_with_no_shape_is_one_tile() {
        // A shape 1000 by 100 px turned a quarter: its extent is 100 by 1000 about its centre (500, 50), so x 450 to 550 and y -450 to 550.
        let read = read_cells(&vtx("2", "1", "rotation=90", 0.0, 0.0, 1000.0, 100.0));
        let page = read.doc.pages.get(0).unwrap();
        let sheet = S(&Shape { sheet: page.sheet.clone(), ..Shape::default() });
        close(sheet.n("PageWidth"), 8.5, "one tile across, where the unturned box (x 0 to 1000) would make two");
        close(sheet.n("PageHeight"), 22.0, "two tiles down: from -1 to 0");
        let shape = only(&read);
        close(S(&shape).n("PinY"), 22.0 - (50.0 + 1100.0) / 100.0, "the origin is at y -1100");
        // No shape at all: one tile, the page's own size.
        let empty = read_with("pageWidth=\"827\" pageHeight=\"1169\"", "");
        let page = empty.doc.pages.get(0).unwrap();
        let sheet = S(&Shape { sheet: page.sheet.clone(), ..Shape::default() });
        close(sheet.n("PageWidth"), 8.27, "A4 across");
        close(sheet.n("PageHeight"), 11.69, "A4 down");
        // A shape of no size at the corner is still one tile.
        let point = read_cells(&vtx("2", "1", "", 0.0, 0.0, 0.0, 0.0));
        let sheet = S(&Shape { sheet: point.doc.pages.get(0).unwrap().sheet.clone(), ..Shape::default() });
        close(sheet.n("PageWidth"), 8.5, "one tile");
        // Hidden cells, a cell that is neither vertex nor edge and the waypoints of a connector are in the extent: a connector's waypoint at x 2000 makes three tiles.
        let edge = "<mxCell id=\"e\" edge=\"1\" parent=\"1\"><mxGeometry relative=\"1\" as=\"geometry\"><Array as=\"points\"><mxPoint x=\"2000\" y=\"10\"/></Array></mxGeometry></mxCell>";
        let read = read_cells(&format!("{}{edge}", vtx("2", "1", "", 0.0, 0.0, 10.0, 10.0)));
        let sheet = S(&Shape { sheet: read.doc.pages.get(0).unwrap().sheet.clone(), ..Shape::default() });
        close(sheet.n("PageWidth"), 25.5, "three tiles across: the connector's waypoint is part of the drawing");
    }

    #[test]
    fn m_page_r1_page_names_are_made_unique_and_cut_to_the_models_255_characters() {
        let page = |name: &str| {
            format!("<diagram name=\"{name}\"><mxGraphModel><root><mxCell id=\"0\"/><mxCell id=\"1\" parent=\"0\"/></root></mxGraphModel></diagram>")
        };
        let long = "x".repeat(300);
        let xml = format!("<mxfile>{}{}{}{}{}{}{}</mxfile>", page("A"), page("A"), page("A"), page(&long), page(&long), page(""), page("  "));
        let read = read_xml(&xml);
        let names: Vec<String> = read.doc.pages.iter().map(|p| p.name.to_string()).collect();
        assert_eq!(&names[..3], ["A", "A (2)", "A (3)"]);
        assert_eq!(names[3], "x".repeat(255), "cut to 255 characters");
        assert!(names[4].chars().count() <= 255 && names[4].ends_with(" (2)") && names[4].starts_with("xxxx"), "{}", names[4]);
        assert_eq!(&names[5..], ["Page-6", "Page-7"], "a blank name is the place's");
        let unique: std::collections::HashSet<_> = names.iter().collect();
        assert_eq!(unique.len(), names.len());
    }

    #[test]
    fn v4_a_rotation_is_a_turn_the_other_way_and_a_flip_is_a_cell() {
        let read = read_cells(&vtx("2", "1", "rotation=30;flipH=1", 0.0, 0.0, 100.0, 50.0));
        let shape = only(&read);
        let s = S(&shape);
        close(s.n("Angle"), -30f64.to_radians(), "Angle: -30 degrees in radians (a +30 turns it the wrong way)");
        assert_eq!(s.u("Angle").as_deref(), Some("DEG"));
        close(s.n("FlipX"), 1.0, "FlipX");
        assert!(!s.has("FlipY"));
        let read = read_cells(&vtx("2", "1", "flipV=1;rotation=0", 0.0, 0.0, 100.0, 50.0));
        let shape = only(&read);
        let s = S(&shape);
        close(s.n("FlipY"), 1.0, "FlipY");
        assert!(!s.has("Angle") && !s.has("FlipX"), "a rotation of 0 writes no Angle");
        // A turn past a full circle is kept as it is: the model reads any angle.
        let read = read_cells(&vtx("2", "1", "rotation=450", 0.0, 0.0, 10.0, 10.0));
        close(S(&only(&read)).n("Angle"), -450f64.to_radians(), "Angle");
    }

    #[test]
    fn v5_a_direction_turns_the_outline_in_the_box_and_not_the_box() {
        // A triangle pointing south in a box of 100 by 50: no Angle, the box as it is, base along the top and point at the bottom middle, filling the box.
        let read = read_cells(&vtx("2", "1", "shape=triangle;direction=south", 0.0, 0.0, 100.0, 50.0));
        let shape = only(&read);
        let s = S(&shape);
        assert!(!s.has("Angle"), "direction is no Angle");
        close(s.n("Width"), 1.0, "Width");
        close(s.n("Height"), 0.5, "Height");
        same_points(&s.geo()[0].draw(), &[(1.0, 0.0), (0.5, 1.0), (0.0, 0.0), (1.0, 0.0)], "a triangle pointing south");
        // In the model's frame, y up, the points are (0, 1), (1, 1) and (0.5, 0) as V5 says, as a set.
        let ys: Vec<f64> = s.geo()[0].rows().iter().map(|r| r.cells["Y"] / s.n("Height")).collect();
        close(ys.iter().cloned().fold(f64::MIN, f64::max), 1.0, "the base is the top of the box");
        // East is the shape's own pointing, west turns it half a turn, north the other quarter.
        for (direction, want) in [
            ("east", vec![(0.0, 0.0), (1.0, 0.5), (0.0, 1.0), (0.0, 0.0)]),
            ("west", vec![(1.0, 1.0), (0.0, 0.5), (1.0, 0.0), (1.0, 1.0)]),
            ("north", vec![(0.0, 1.0), (0.5, 0.0), (1.0, 1.0), (0.0, 1.0)]),
        ] {
            let read = read_cells(&vtx("2", "1", &format!("shape=triangle;direction={direction}"), 0.0, 0.0, 100.0, 50.0));
            same_points(&S(&only(&read)).geo()[0].draw(), &want, direction);
        }
    }

    #[test]
    fn m_shape_r1_ids_run_from_one_in_drawing_order_across_the_page_and_its_groups() {
        let edge = "<mxCell id=\"e\" edge=\"1\" parent=\"1\"><mxGeometry relative=\"1\" as=\"geometry\"/></mxCell>";
        let cells = format!(
            "{}{}{}{}{edge}{}",
            vtx("a", "1", "", 0.0, 0.0, 10.0, 10.0),
            vtx("g", "1", "", 100.0, 0.0, 100.0, 100.0),
            vtx("c1", "g", "", 0.0, 0.0, 10.0, 10.0),
            vtx("c2", "g", "", 20.0, 0.0, 10.0, 10.0),
            vtx("b", "1", "", 300.0, 0.0, 10.0, 10.0)
        );
        let read = read_cells(&cells);
        let shapes = top(&read);
        assert_eq!(shapes.len(), 4, "a, the group, the connector and b");
        assert_eq!(
            (shapes[0].id, shapes[1].id, shapes[2].id, shapes[3].id),
            (1, 2, 5, 6),
            "a group before its members, and the connector after them with its own id"
        );
        let members = S(&shapes[1]).members();
        assert_eq!(members.iter().map(|m| m.id).collect::<Vec<_>>(), [3, 4]);
        assert_eq!(shapes[1].kind, ShapeType::Group);
        assert_eq!(shapes[0].kind, ShapeType::Shape);
        // The draw.io id is no `ID`, and there is no name.
        assert!(shapes.iter().all(|s| s.name.is_none() && s.name_u.is_none()));
        // The model's ids are unique across the page.
        let mut ids: Vec<u32> = shapes.iter().flat_map(|s| std::iter::once(s.id).chain(s.children.iter().map(|c| c.id))).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), 6);
    }

    // ------------------------------------------------------------------------------------------------------------------------------------------------ layers

    #[test]
    fn v9_layers_are_rows_in_the_order_of_the_file_and_a_shape_is_written_layer_by_layer() {
        let xml = "<mxfile><diagram name=\"P\"><mxGraphModel pageWidth=\"850\" pageHeight=\"1100\"><root><mxCell id=\"0\"/><mxCell id=\"1\" parent=\"0\"/>\
            <mxCell id=\"L2\" value=\"Notes\" parent=\"0\" visible=\"0\"/>\
            <mxCell id=\"A\" vertex=\"1\" parent=\"L2\"><mxGeometry x=\"0\" y=\"0\" width=\"10\" height=\"10\" as=\"geometry\"/></mxCell>\
            <mxCell id=\"B\" vertex=\"1\" parent=\"1\"><mxGeometry x=\"50\" y=\"0\" width=\"10\" height=\"10\" as=\"geometry\"/></mxCell>\
            </root></mxGraphModel></diagram></mxfile>";
        let read = read_xml(xml);
        let page = read.doc.pages.get(0).unwrap();
        let layers: Vec<&Arc<Section>> = page.sheet.sections.iter().filter(|s| s.name.as_str() == "Layer").collect();
        assert_eq!(layers.len(), 1);
        let rows: Vec<(String, Vec<(String, String)>)> = layers[0]
            .rows
            .iter()
            .map(|r| {
                let cells = ["Name", "NameUniv", "Visible", "Print", "Lock"]
                    .iter()
                    .map(|c| ((*c).to_owned(), r.cells.get(*c).and_then(|c| c.value.as_ref()).map(|v| v.text().to_owned()).unwrap_or_default()))
                    .collect();
                (r.ix.map(|i| i.to_string()).unwrap_or_default(), cells)
            })
            .collect();
        let text = |row: usize, cell: usize| rows[row].1[cell].1.clone();
        assert_eq!((rows[0].0.as_str(), rows[1].0.as_str()), ("0", "1"));
        assert_eq!((text(0, 0), text(0, 1)), ("Layer 1".to_owned(), "Layer 1".to_owned()), "an empty name is Layer N by position");
        assert_eq!((text(1, 0), text(1, 1)), ("Notes".to_owned(), "Notes".to_owned()));
        assert_eq!([text(0, 2), text(0, 3), text(0, 4)], ["1", "1", "0"]);
        assert_eq!([text(1, 2), text(1, 3), text(1, 4)], ["0", "0", "0"], "a hidden layer neither shows nor prints");
        let shapes = top(&read);
        assert_eq!(shapes.len(), 2);
        // B is on the first layer and is written first: the layers' order, then the file's.
        assert_eq!((S(&shapes[0]).t("LayerMember").as_deref(), S(&shapes[1]).t("LayerMember").as_deref()), (Some("0"), Some("1")));
        assert!((S(&shapes[0]).n("PinX") - 0.55).abs() < EPS, "B is the shape at x 50");
        // A page of one layer has no Layer row and no member cell.
        let one = read_cells(&vtx("2", "1", "", 0.0, 0.0, 10.0, 10.0));
        assert!(one.doc.pages.get(0).unwrap().sheet.sections.iter().all(|s| s.name.as_str() != "Layer"));
        assert!(!S(&only(&one)).has("LayerMember"));
    }

    #[test]
    fn m_layer_r1_twenty_six_layers_have_unique_names_and_every_shape_names_its_own_row() {
        let mut xml = String::from("<mxfile><diagram name=\"P\"><mxGraphModel><root><mxCell id=\"0\"/>");
        // The second layer is named like the first one's default: it is made unique. The twenty-fourth is locked.
        for i in 1..=26 {
            let value = if i == 2 { " Layer 1 ".to_owned() } else { String::new() };
            let style = if i == 24 { " style=\"locked=1\"" } else { "" };
            xml.push_str(&format!("<mxCell id=\"l{i}\" value=\"{value}\"{style} parent=\"0\"/>"));
        }
        for i in 1..=26 {
            xml.push_str(&vtx(&format!("s{i}"), &format!("l{i}"), "", f64::from(i) * 20.0, 0.0, 10.0, 10.0));
        }
        xml.push_str("</root></mxGraphModel></diagram></mxfile>");
        let read = read_xml(&xml);
        let page = read.doc.pages.get(0).unwrap();
        let section = page.sheet.sections.iter().find(|s| s.name.as_str() == "Layer").unwrap();
        let names: Vec<String> = section.rows.iter().map(|r| r.cells["Name"].value.as_ref().unwrap().text().to_owned()).collect();
        assert_eq!(names.len(), 26);
        assert_eq!(names[0], "Layer 1");
        assert_eq!(names[1], "Layer 1 (2)", "the white space at the ends is no part of a name, and a repeat is made unique");
        assert_eq!(names[2], "Layer 3");
        assert_eq!(names[25], "Layer 26");
        assert_eq!(names.iter().collect::<std::collections::HashSet<_>>().len(), 26);
        let lock: Vec<String> = section.rows.iter().map(|r| r.cells["Lock"].value.as_ref().unwrap().text().to_owned()).collect();
        assert_eq!(lock.iter().filter(|l| *l == "1").count(), 1);
        assert_eq!(lock[23], "1", "the layer whose style says locked=1");
        let shapes = top(&read);
        assert_eq!(shapes.len(), 26);
        for (i, shape) in shapes.iter().enumerate() {
            assert_eq!(S(shape).t("LayerMember"), Some(i.to_string()), "shape {i}");
        }
    }

    #[test]
    fn m_layer_r1_a_group_and_its_members_are_all_on_their_layer_and_a_reserved_name_is_taken() {
        let xml = format!(
            "<mxfile><diagram name=\"P\"><mxGraphModel><root><mxCell id=\"0\"/><mxCell id=\"1\" value=\"background\" parent=\"0\"/><mxCell id=\"2\" value=\"layout\" parent=\"0\"/>{}{}{}</root></mxGraphModel></diagram></mxfile>",
            vtx("g", "2", "", 0.0, 0.0, 100.0, 100.0),
            vtx("m", "g", "", 10.0, 10.0, 10.0, 10.0),
            vtx("o", "1", "", 200.0, 0.0, 10.0, 10.0)
        );
        let read = read_xml(&xml);
        let section = read.doc.pages.get(0).unwrap().sheet.sections.iter().find(|s| s.name.as_str() == "Layer").cloned().unwrap();
        let names: Vec<String> = section.rows.iter().map(|r| r.cells["Name"].value.as_ref().unwrap().text().to_owned()).collect();
        // The five names an OpenDocument drawing reserves would be lost on a save in that format: they are taken, and the layer is made unique.
        assert_eq!(names, ["background (2)", "layout (2)"]);
        let shapes = top(&read);
        // The first layer's shape is written first, then the second layer's group.
        assert_eq!(S(&shapes[0]).t("LayerMember").as_deref(), Some("0"));
        let group = &shapes[1];
        assert_eq!(S(group).t("LayerMember").as_deref(), Some("1"));
        assert_eq!(S(&S(group).members()[0]).t("LayerMember").as_deref(), Some("1"), "its members too");
    }

    // ------------------------------------------------------------------------------------------------------------------------------------------------ hidden cells and protection

    #[test]
    fn m_shape_r4_a_hidden_cell_is_kept_hidden_and_not_dropped() {
        let hidden = "<mxCell id=\"h\" value=\"\" vertex=\"1\" visible=\"0\" parent=\"1\"><mxGeometry x=\"0\" y=\"0\" width=\"10\" height=\"10\" as=\"geometry\"/></mxCell>";
        let cells = format!("{hidden}{}", vtx("v", "1", "shape=process", 50.0, 0.0, 10.0, 10.0));
        let read = read_cells(&cells);
        let shapes = top(&read);
        assert_eq!(shapes.len(), 2, "a hidden cell is kept");
        let h = S(&shapes[0]);
        assert!(h.geo().iter().all(|g| g.flag("NoShow")) && !h.geo().is_empty(), "every Geometry section is NoShow");
        assert_eq!(h.n("HideText"), 1.0);
        let v = S(&shapes[1]);
        assert!(v.geo().iter().all(|g| !g.flag("NoShow")), "a visible neighbour is not");
        assert!(!v.has("HideText"));
    }

    #[test]
    fn m_protect_the_keys_that_have_a_place_give_their_lock_cells() {
        let cases: [(&str, &[&str]); 7] = [
            ("movable=0", &["LockMoveX", "LockMoveY"]),
            ("resizable=0", &["LockWidth", "LockHeight"]),
            ("rotatable=0", &["LockRotate"]),
            ("deletable=0", &["LockDelete"]),
            ("editable=0", &["LockTextEdit"]),
            ("cloneable=0;bendable=0;foldable=0", &[]),
            ("locked=1", &["LockMoveX", "LockMoveY", "LockWidth", "LockHeight", "LockRotate", "LockDelete", "LockTextEdit", "LockSelect"]),
        ];
        let all = ["LockMoveX", "LockMoveY", "LockWidth", "LockHeight", "LockRotate", "LockDelete", "LockTextEdit", "LockSelect"];
        for (style, locks) in cases {
            let read = read_cells(&vtx("2", "1", style, 0.0, 0.0, 10.0, 10.0));
            let shape = only(&read);
            let s = S(&shape);
            for cell in all {
                assert_eq!(s.o(cell), if locks.contains(&cell) { Some(1.0) } else { None }, "{style}: {cell}");
            }
        }
        // `movable=1` and the rest on is the default and writes nothing.
        let read = read_cells(&vtx("2", "1", "movable=1;resizable=1", 0.0, 0.0, 10.0, 10.0));
        assert!(!S(&only(&read)).has("LockMoveX"));
    }

    // ------------------------------------------------------------------------------------------------------------------------------------------------ outlines

    #[test]
    fn v6_a_hexagon_has_its_size_as_a_share_of_the_width_or_in_px() {
        let hex = |style: &str| {
            let read = read_cells(&vtx("2", "1", &format!("shape=hexagon;{style}"), 0.0, 0.0, 200.0, 100.0));
            let shape = only(&read);
            let g = S(&shape).geo();
            assert_eq!(g.len(), 1);
            g[0].draw()
        };
        let want = |s: f64| vec![(s, 0.0), (1.0 - s, 0.0), (1.0, 0.5), (1.0 - s, 1.0), (s, 1.0), (0.0, 0.5), (s, 0.0)];
        same_points(&hex("size=0.25"), &want(0.25), "size 0.25");
        same_points(&hex(""), &want(0.25), "the default 0.25");
        same_points(&hex("fixedSize=1;size=20"), &want(0.1), "20 px of 200");
        same_points(&hex("fixedSize=1"), &want(0.1), "the default of 20 px");
        same_points(&hex("size=0.9"), &want(0.5), "at most half the width: the sides do not cross");
        // The cells are formulas of Width and Height: the `Width*0.25`, `Height*1` is `Height`, and a share of 0 is a constant.
        let read = read_cells(&vtx("2", "1", "shape=hexagon;size=0.25", 0.0, 0.0, 200.0, 100.0));
        let shape = only(&read);
        let rows = S(&shape).geo()[0].rows();
        assert_eq!(rows[0].kind, "MoveTo");
        assert_eq!(rows[0].formulas.get("X").map(String::as_str), Some("Width*0.25"));
        assert_eq!(rows[0].formulas.get("Y").map(String::as_str), Some("Height"));
        assert_eq!(rows[5].formulas.get("X"), None, "a share of 0 is the constant 0");
        assert_eq!(rows[5].cells["X"], 0.0);
        assert_eq!(rows[2].formulas.get("X").map(String::as_str), Some("Width"));
        assert_eq!(rows[2].formulas.get("Y").map(String::as_str), Some("Height*0.5"));
        assert!((rows[0].cells["X"] - 0.5).abs() < EPS, "its value at this size");
    }

    #[test]
    fn m_geo_r1_every_outline_of_the_table_is_the_one_the_table_gives() {
        let outline = |style: &str| {
            let read = read_cells(&vtx("2", "1", style, 0.0, 0.0, 200.0, 100.0));
            let shape = only(&read);
            let g = S(&shape).geo();
            g.iter().map(|g| (g.draw(), g.kinds(), g.flag("NoFill"), g.flag("NoLine"))).collect::<Vec<_>>()
        };
        let boxed = vec![(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0), (0.0, 0.0)];
        for style in ["", "shape=label", "shape=rectangle", "shape=rect", "shape=table", "shape=none", "text;fillColor=#ff0000"] {
            let sections = outline(style);
            assert_eq!(sections.len(), 1, "{style}");
            same_points(&sections[0].0, &boxed, style);
            assert_eq!(sections[0].1, ["MoveTo", "LineTo", "LineTo", "LineTo", "LineTo"], "{style}: no row closes a path, the end meets the start");
        }
        let rhombus = outline("shape=rhombus");
        same_points(&rhombus[0].0, &[(0.5, 0.0), (1.0, 0.5), (0.5, 1.0), (0.0, 0.5), (0.5, 0.0)], "rhombus");
        let triangle = outline("shape=triangle");
        same_points(&triangle[0].0, &[(0.0, 0.0), (1.0, 0.5), (0.0, 1.0), (0.0, 0.0)], "triangle: it points east");
        let parallelogram = outline("shape=parallelogram");
        same_points(&parallelogram[0].0, &[(0.0, 1.0), (0.2, 0.0), (1.0, 0.0), (0.8, 1.0), (0.0, 1.0)], "parallelogram, 0.2");
        let trapezoid = outline("shape=trapezoid;size=0.3");
        same_points(&trapezoid[0].0, &[(0.0, 1.0), (0.3, 0.0), (0.7, 0.0), (1.0, 1.0), (0.0, 1.0)], "trapezoid");
        let step = outline("shape=step");
        same_points(&step[0].0, &[(0.0, 0.0), (0.8, 0.0), (1.0, 0.5), (0.8, 1.0), (0.0, 1.0), (0.2, 0.5), (0.0, 0.0)], "step");
        // A process: the box, and a second section with no fill of two vertical lines at x = s and 1 - s.
        let process = outline("shape=process");
        assert_eq!(process.len(), 2);
        same_points(&process[0].0, &boxed, "process box");
        same_points(&process[1].0, &[(0.1, 0.0), (0.1, 1.0), (0.9, 0.0), (0.9, 1.0)], "process lines");
        assert_eq!(process[1].1, ["MoveTo", "LineTo", "MoveTo", "LineTo"]);
        assert!(process[1].2 && !process[0].2, "the lines have no fill, the box has");
        // A note: a fold of 30 px, 0.15 of the width and 0.3 of the height here; the second section, with no fill, is the fold.
        let note = outline("shape=note");
        same_points(&note[0].0, &[(0.0, 0.0), (0.85, 0.0), (1.0, 0.3), (1.0, 1.0), (0.0, 1.0), (0.0, 0.0)], "note");
        same_points(&note[1].0, &[(0.85, 0.0), (0.85, 0.3), (1.0, 0.3)], "the fold");
        assert!(note[1].2 && !note[0].2);
        let note = outline("shape=note;size=50");
        same_points(&note[0].0[..3], &[(0.0, 0.0), (0.75, 0.0), (1.0, 0.5)], "a fold of 50 px: 0.25 of the width and 0.5 of the height");
        let card = outline("shape=card");
        same_points(&card[0].0, &[(0.15, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0), (0.0, 0.3), (0.15, 0.0)], "card");
        let line = outline("shape=line");
        same_points(&line[0].0, &[(0.0, 0.5), (1.0, 0.5)], "line");
        assert!(line[0].2, "a line has no fill");
        // An ellipse is one `Ellipse` row filling the box: centre, a point on the right and a point on top, formulas of the box.
        let read = read_cells(&vtx("2", "1", "shape=ellipse", 0.0, 0.0, 200.0, 100.0));
        let shape = only(&read);
        let rows = S(&shape).geo()[0].rows();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].kind, "Ellipse");
        let f = |k: &str| rows[0].formulas.get(k).cloned().unwrap_or_default();
        assert_eq!([f("X"), f("Y"), f("A"), f("B"), f("C"), f("D")], ["Width*0.5", "Height*0.5", "Width", "Height*0.5", "Width*0.5", "Height"]);
        close(rows[0].cells["A"], 2.0, "A");
        // A double ellipse adds a second ellipse inset by `margin` (4 px by default) with no fill.
        let read = read_cells(&vtx("2", "1", "shape=doubleEllipse", 0.0, 0.0, 200.0, 100.0));
        let shape = only(&read);
        let sections = S(&shape).geo();
        assert_eq!(sections.len(), 2);
        assert!(!sections[0].flag("NoFill") && sections[1].flag("NoFill"));
        let inner = &sections[1].rows()[0];
        close(inner.cells["A"], 2.0 - 0.04, "A of the inner ellipse");
        close(inner.cells["D"], 1.0 - 0.04, "D of the inner ellipse");
        let read = read_cells(&vtx("2", "1", "shape=doubleEllipse;margin=10", 0.0, 0.0, 200.0, 100.0));
        close(S(&only(&read)).geo()[1].rows()[0].cells["A"], 2.0 - 0.1, "margin 10");
        // A waypoint is a disc of 6 px at the centre.
        let read = read_cells(&vtx("2", "1", "shape=waypoint;strokeColor=#336699", 0.0, 0.0, 20.0, 20.0));
        let shape = only(&read);
        let s = S(&shape);
        let rows = s.geo()[0].rows();
        assert_eq!(rows[0].kind, "Ellipse");
        close(rows[0].cells["A"], 0.1 + 0.03, "a point 3 px right of the centre");
        close(rows[0].cells["D"], 0.1 + 0.03, "a point 3 px above the centre");
        assert_eq!(s.t("FillForegnd").as_deref(), Some("#336699"), "filled with the line colour");
        assert_eq!(s.o("FillPattern"), Some(1.0));
    }

    #[test]
    fn m_geo_r1_a_partial_rectangle_is_a_filled_box_with_no_line_and_the_sides_it_keeps() {
        // Top and bottom off: the sides left and right.
        let read = read_cells(&vtx("2", "1", "shape=partialRectangle;top=0;bottom=0;fillColor=#ffffff", 0.0, 0.0, 100.0, 20.0));
        let shape = only(&read);
        let g = S(&shape).geo();
        assert_eq!(g.len(), 2);
        assert!(g[0].flag("NoLine") && !g[0].flag("NoFill"), "the box filled, no line");
        same_points(&g[0].draw(), &[(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0), (0.0, 0.0)], "box");
        assert!(g[1].flag("NoFill") && !g[1].flag("NoLine"));
        assert_eq!(g[1].kinds(), ["MoveTo", "LineTo", "MoveTo", "LineTo"], "two lines");
        same_points(&g[1].draw(), &[(1.0, 0.0), (1.0, 1.0), (0.0, 1.0), (0.0, 0.0)], "the right side then the left");
        // All four sides off: no second section. All on: four lines.
        let none = read_cells(&vtx("2", "1", "shape=partialRectangle;top=0;bottom=0;left=0;right=0", 0.0, 0.0, 100.0, 20.0));
        assert_eq!(S(&only(&none)).geo().len(), 1);
        let all = read_cells(&vtx("2", "1", "shape=partialRectangle", 0.0, 0.0, 100.0, 20.0));
        assert_eq!(S(&only(&all)).geo()[1].kinds().len(), 8);
    }

    #[test]
    fn v7_a_rounded_corner_is_a_share_of_the_shorter_side_or_a_length() {
        let rounding = |style: &str| {
            let read = read_cells(&vtx("2", "1", style, 0.0, 0.0, 200.0, 100.0));
            let shape = only(&read);
            let s = S(&shape);
            (s.o("Rounding"), s.f("Rounding"), s.u("Rounding"))
        };
        let (value, formula, unit) = rounding("rounded=1");
        close(value.unwrap(), 0.15, "a rectangle's default 15 percent of the shorter side (1 inch)");
        assert_eq!((formula.as_deref(), unit.as_deref()), (Some("MIN(Width,Height)*0.15"), Some("IN")));
        let (value, formula, _) = rounding("rounded=1;absoluteArcSize=1;arcSize=24");
        close(value.unwrap(), 0.12, "an absolute arc size is half in px");
        assert_eq!(formula, None, "a length, not a formula");
        let (value, formula, _) = rounding("shape=rhombus;rounded=1");
        close(value.unwrap(), 0.1, "a polygon's default arc size of 20 is a radius of 10 px");
        assert_eq!(formula, None);
        let (value, formula, _) = rounding("rounded=1;arcSize=30");
        close(value.unwrap(), 0.3, "30 percent");
        assert_eq!(formula.as_deref(), Some("MIN(Width,Height)*0.3"));
        let (value, _, _) = rounding("rounded=1;arcSize=80");
        close(value.unwrap(), 0.5, "at most half the shorter side");
        assert_eq!(rounding("rounded=0").0, None);
        assert_eq!(rounding("").0, None);
        assert_eq!(rounding("shape=ellipse;rounded=1").0, None, "an ellipse has no corner");
        assert_eq!(rounding("shape=cylinder3;rounded=1").0, None, "nor a cylinder");
        for style in ["shape=process;rounded=1", "shape=swimlane;rounded=1", "shape=table;rounded=1"] {
            assert_eq!(rounding(style).1.as_deref(), Some("MIN(Width,Height)*0.15"), "{style} is box-shaped");
        }
        for style in ["shape=hexagon;rounded=1", "shape=document;rounded=1", "shape=note;rounded=1", "shape=step;rounded=1"] {
            close(rounding(style).0.unwrap(), 0.1, style);
        }
    }

    #[test]
    fn m_geo_r1_a_cylinder_has_its_lid_as_an_arc_and_a_second_section_for_the_front_of_it() {
        let read = read_cells(&vtx("2", "1", "shape=cylinder3;size=15", 0.0, 0.0, 200.0, 100.0));
        let shape = only(&read);
        let g = S(&shape).geo();
        assert_eq!(g.len(), 2);
        assert_eq!(g[0].kinds(), ["MoveTo", "EllipticalArcTo", "LineTo", "EllipticalArcTo", "LineTo"]);
        let rows = g[0].rows();
        // d is 15 px: 0.15 of the height. The outline runs from (0, d) over the top to (1, d), down to (1, 1 - d), along the bottom to (0, 1 - d) and up.
        same_points(&g[0].draw(), &[(0.0, 0.15), (1.0, 0.15), (1.0, 0.85), (0.0, 0.85), (0.0, 0.15)], "the outline");
        // The arc goes through the top middle: (A, B) = (Width/2, Height) in the model's frame, y up.
        close(rows[1].cells["A"], 1.0, "A");
        close(rows[1].cells["B"], 1.0, "B: the top of the box");
        close(rows[3].cells["B"], 0.0, "the bottom arc goes through the bottom middle");
        // C is 0 and D is the half-axis along x over the one along y, here 1 inch over 0.15 inch.
        close(rows[1].cells["C"], 0.0, "C");
        close(rows[1].cells["D"], 1.0 / 0.15, "D is the x axis over the y axis, as the arc of a master is written");
        assert!(rows[1].formulas.contains_key("D"), "a formula, so that the arc stays a half-ellipse as the box is resized");
        // The second section, with no fill, is the lower half of the lid from (1, d) to (0, d) through (0.5, 2d).
        assert!(g[1].flag("NoFill") && !g[0].flag("NoFill"));
        assert_eq!(g[1].kinds(), ["MoveTo", "EllipticalArcTo"]);
        same_points(&g[1].draw(), &[(1.0, 0.15), (0.0, 0.15)], "the front of the lid");
        let via = &g[1].rows()[1];
        close(via.cells["A"], 1.0, "A");
        close(via.cells["B"], 1.0 - 0.3, "B: 2d below the top");
        // The depth is at most half the height.
        let read = read_cells(&vtx("2", "1", "shape=cylinder3;size=900", 0.0, 0.0, 200.0, 100.0));
        same_points(&S(&only(&read)).geo()[0].draw(), &[(0.0, 0.5), (1.0, 0.5), (1.0, 0.5), (0.0, 0.5), (0.0, 0.5)], "d at most half the height");
        // The other three names get the same outline.
        for name in ["cylinder2", "cylinder", "datastore"] {
            let read = read_cells(&vtx("2", "1", &format!("shape={name}"), 0.0, 0.0, 200.0, 100.0));
            assert_eq!(S(&only(&read)).geo()[0].kinds(), ["MoveTo", "EllipticalArcTo", "LineTo", "EllipticalArcTo", "LineTo"], "{name}");
        }
    }

    #[test]
    fn m_geo_r1_a_cylinder_turned_a_quarter_has_its_lid_on_the_side_and_its_arcs_in_the_boxs_axes() {
        // Built in a box of swapped sides (100 by 200 px) and turned a quarter clockwise, it fills the box again with the lid on its right: the depth d of 15 px is 0.075 of the width
        // of the box, and the arc's half-axis along the box's x is that, where its half-axis along y is half of the height.
        let read = read_cells(&vtx("2", "1", "shape=cylinder3;size=15;direction=south", 0.0, 0.0, 200.0, 100.0));
        let shape = only(&read);
        let g = S(&shape).geo();
        same_points(&g[0].draw(), &[(0.925, 0.0), (0.925, 1.0), (0.075, 1.0), (0.075, 0.0), (0.925, 0.0)], "the outline, the lid on the right");
        let rows = g[0].rows();
        close(rows[1].cells["D"], 15.0 / 50.0, "the axis along x (15 px) over the axis along y (50 px)");
        assert_eq!(rows[1].formulas.get("D").map(String::as_str), Some("(Width*0.075)/(Height*0.5)"));
        // Unturned, the same box has the axes the other way round: 100 px over 15 px.
        let read = read_cells(&vtx("2", "1", "shape=cylinder3;size=15", 0.0, 0.0, 200.0, 100.0));
        close(S(&only(&read)).geo()[0].rows()[1].cells["D"], 100.0 / 15.0, "D");
    }

    #[test]
    fn m_geo_r1_a_table_row_is_a_stand_in_as_the_table_says_though_it_is_a_box() {
        // The table has no `tableRow` (1,871 cells in the census): it is any other name, the box as a stand-in, counted by name. A item asks whether it is exact.
        let read = read_cells(&vtx("2", "1", "shape=tableRow;top=0;left=0", 0.0, 0.0, 100.0, 20.0));
        assert_eq!(warning(&read, "drawio_shape_approximated"), (1, vec!["tableRow 1".to_owned()]));
        same_points(&S(&only(&read)).geo()[0].draw(), &[(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0), (0.0, 0.0)], "the box");
    }

    #[test]
    fn m_geo_r1_a_document_has_a_wave_of_two_curves_and_stays_in_its_box() {
        let read = read_cells(&vtx("2", "1", "shape=document", 0.0, 0.0, 200.0, 100.0));
        let shape = only(&read);
        let g = S(&shape).geo();
        assert_eq!(g.len(), 1);
        let pts = g[0].draw();
        // (0, 0), (1, 0), (1, 1 - h/2) with h = 0.3, then two quadratic curves of 16 rows each, and back to the start.
        assert_eq!(pts.len(), 3 + 16 + 16 + 1);
        same_points(&pts[..3], &[(0.0, 0.0), (1.0, 0.0), (1.0, 0.85)], "the top and the right side");
        same_points(&pts[18..19], &[(0.5, 0.85)], "the end of the first curve");
        same_points(&pts[34..], &[(0.0, 0.85), (0.0, 0.0)], "the end of the second curve, and the closing line");
        assert!(pts.iter().all(|p| (-1e-9..=1.0 + 1e-9).contains(&p.0) && (-1e-9..=1.0 + 1e-9).contains(&p.1)), "{pts:?}");
        // The first curve rises above the line (y smaller than 0.85) and the second dips below it, both through their control points' pull.
        assert!(pts[3..18].iter().all(|p| p.1 < 0.85 + 1e-9));
        assert!(pts[19..34].iter().any(|p| p.1 > 0.85 + 1e-3));
    }

    #[test]
    fn m_geo_r3_a_swimlane_is_a_header_over_a_body_whose_fill_is_lost_unless_it_is_the_headers() {
        let lane = |style: &str| {
            let cells = format!("{}{}", vtx("2", "1", style, 0.0, 0.0, 200.0, 100.0), vtx("3", "2", "", 10.0, 40.0, 20.0, 20.0));
            read_cells(&cells)
        };
        let read = lane("shape=swimlane;startSize=30;fillColor=#dae8fc;swimlaneFillColor=#ffffff");
        let shape = only(&read);
        assert_eq!(shape.kind, ShapeType::Group, "a swimlane with members is a group");
        let g = S(&shape).geo();
        assert_eq!(g.len(), 2);
        same_points(&g[0].draw(), &[(0.0, 0.0), (1.0, 0.0), (1.0, 0.3), (0.0, 0.3), (0.0, 0.0)], "the header, 30 px of 100");
        same_points(&g[1].draw(), &[(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0), (0.0, 0.0)], "the body's outline: the whole box");
        assert!(!g[0].flag("NoFill") && g[1].flag("NoFill"), "the body is no fill when its colour is not the header's");
        assert_eq!(warning(&read, "drawio_swimlane_fill_dropped").0, 1);
        assert_eq!(S(&shape).t("FillForegnd").as_deref(), Some("#DAE8FC"));
        // The same colour in the body: it is filled too, and nothing is lost.
        let same = lane("shape=swimlane;startSize=30;fillColor=#dae8fc;swimlaneFillColor=#dae8fc");
        let g = S(&only(&same)).geo();
        assert!(!g[1].flag("NoFill"));
        assert_eq!(warning(&same, "drawio_swimlane_fill_dropped").0, 0);
        // No body colour at all loses nothing.
        let unset = lane("shape=swimlane;startSize=30;fillColor=#dae8fc");
        assert_eq!(warning(&unset, "drawio_swimlane_fill_dropped").0, 0);
        // With `horizontal=0` the header runs down the left side, 30 px of 200.
        let vertical = lane("shape=swimlane;startSize=30;horizontal=0");
        let g = S(&only(&vertical)).geo();
        same_points(&g[0].draw(), &[(0.0, 0.0), (0.15, 0.0), (0.15, 1.0), (0.0, 1.0), (0.0, 0.0)], "the header on the left");
        // `swimlaneLine=0` drops the header's line.
        let no_line = lane("shape=swimlane;startSize=30;swimlaneLine=0");
        let g = S(&only(&no_line)).geo();
        assert!(g[0].flag("NoLine") && !g[1].flag("NoLine"));
        // The named style gives a header of 23 px and a shape of that name with no style gives 40.
        let named = lane("swimlane");
        same_points(&S(&only(&named)).geo()[0].draw()[2..3], &[(1.0, 0.23)], "the named style's 23");
        let bare = lane("shape=swimlane");
        same_points(&S(&only(&bare)).geo()[0].draw()[2..3], &[(1.0, 0.4)], "the built-in 40");
        // A header taller than the box is the box.
        let tall = lane("shape=swimlane;startSize=500");
        same_points(&S(&only(&tall)).geo()[0].draw()[2..3], &[(1.0, 1.0)], "at most the whole box");
    }

    #[test]
    fn m_geo_r1_a_group_that_draws_nothing_has_no_geometry_and_a_text_shape_keeps_its_box() {
        let cells = format!("{}{}", vtx("g", "1", "group", 0.0, 0.0, 100.0, 100.0), vtx("m", "g", "", 10.0, 10.0, 10.0, 10.0));
        let read = read_cells(&cells);
        let group = only(&read);
        assert_eq!(group.kind, ShapeType::Group);
        assert!(S(&group).geo().is_empty(), "the group style removes fill and line: nothing to draw");
        assert_eq!(S(&group).o("FillPattern"), Some(0.0));
        assert_eq!(S(&group).o("LinePattern"), Some(0.0));
        // A text shape with no members: the box, with no fill and no line.
        let read = read_cells(&vtx("t", "1", "text", 0.0, 0.0, 100.0, 20.0));
        let g = S(&only(&read)).geo();
        assert_eq!(g.len(), 1);
        assert!(g[0].flag("NoFill") && g[0].flag("NoLine"), "its style removes fill and line");
        // A group with a visible box keeps it.
        let cells = format!("{}{}", vtx("g", "1", "", 0.0, 0.0, 100.0, 100.0), vtx("m", "g", "", 10.0, 10.0, 10.0, 10.0));
        let read = read_cells(&cells);
        assert_eq!(S(&only(&read)).geo().len(), 1);
    }

    #[test]
    fn e1_a_shape_of_no_size_has_an_outline_of_no_size_and_a_line_of_no_height_is_a_horizontal_line() {
        let read = read_cells(&vtx("2", "1", "shape=rhombus", 10.0, 20.0, 0.0, 50.0));
        let shape = only(&read);
        let s = S(&shape);
        assert_eq!(s.n("Width"), 0.0);
        let rows = s.geo()[0].rows();
        assert!(rows.iter().all(|r| r.cells["X"] == 0.0), "every point is on the line x = 0");
        assert_eq!(rows[0].formulas.get("X").map(String::as_str), Some("Width*0.5"), "still a formula of the box");
        let read = read_cells(&vtx("2", "1", "shape=line", 0.0, 100.0, 80.0, 0.0));
        let shape = only(&read);
        let s = S(&shape);
        assert_eq!((s.n("Width"), s.n("Height")), (0.8, 0.0));
        let rows = s.geo()[0].rows();
        assert_eq!((rows[0].cells["Y"], rows[1].cells["Y"]), (0.0, 0.0), "a horizontal line");
        close(rows[1].cells["X"], 0.8, "its length");
        // A cell with no width or height has 0 there, as in draw.io.
        let read = read_cells("<mxCell id=\"2\" vertex=\"1\" parent=\"1\"><mxGeometry x=\"5\" y=\"5\" as=\"geometry\"/></mxCell>");
        let shape = only(&read);
        assert_eq!((S(&shape).n("Width"), S(&shape).n("Height")), (0.0, 0.0));
        // Not-a-number, huge and negative numbers are repaired by the cells' own rules and the model holds.
        let read = read_cells(&vtx("2", "1", "", f64::NAN, 1e30, -5.0, 1e300));
        let shape = only(&read);
        assert!(S(&shape).n("PinX").is_finite() && S(&shape).n("PinY").is_finite());
    }

    #[test]
    fn m_geo_r1_a_shape_the_table_does_not_name_is_a_stand_in_counted_by_name_and_kept_by_name() {
        let cells = format!(
            "{}{}{}{}{}",
            vtx("a", "1", "shape=mxgraph.aws4.resourceIcon;resIcon=mxgraph.aws4.lambda_function;fillColor=#ff9900", 0.0, 0.0, 50.0, 50.0),
            vtx("b", "1", "shape=mxgraph.aws4.resourceIcon", 100.0, 0.0, 50.0, 50.0),
            vtx("c", "1", "shape=cloud", 200.0, 0.0, 50.0, 50.0),
            vtx("d", "1", "shape=rectangle", 300.0, 0.0, 50.0, 50.0),
            vtx("e", "1", "shape=mxgraph.flowchart.start_1;fillColor=none;strokeColor=none", 400.0, 0.0, 50.0, 50.0)
        );
        let read = read_cells(&cells);
        let shapes = top(&read);
        // The stand-in is a rectangle with the cell's box, fill and line.
        let a = S(&shapes[0]);
        same_points(&a.geo()[0].draw(), &[(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0), (0.0, 0.0)], "the box");
        assert_eq!(a.t("FillForegnd").as_deref(), Some("#FF9900"));
        // The name is kept beside it (M-KEEP), and the icon that names the library shape, in a row of its own.
        let user = a.user();
        assert_eq!(user.get("drawio_shape").map(String::as_str), Some("mxgraph.aws4.resourceIcon"));
        assert_eq!(user.get("drawio_icon").map(String::as_str), Some("mxgraph.aws4.lambda_function"));
        assert_eq!(S(&shapes[1]).user().get("drawio_icon"), None, "no icon, no row");
        assert!(S(&shapes[3]).user().is_empty(), "a rectangle is no stand-in");
        // A stand-in with neither fill nor line draws as nothing, with no geometry that would draw (the section is there, with both flags).
        let e = S(&shapes[4]);
        assert!(e.geo()[0].flag("NoFill") && e.geo()[0].flag("NoLine"));
        // The report counts the four stand-ins by name, the most frequent first, then by name.
        let (count, cases) = warning(&read, "drawio_shape_approximated");
        assert_eq!(count, 4);
        assert_eq!(cases, ["mxgraph.aws4.resourceIcon 2", "cloud 1", "mxgraph.flowchart.start_1 1"]);
    }

    #[test]
    fn m_warn_the_twenty_most_frequent_names_of_the_stand_ins_are_named() {
        let mut cells = String::new();
        // Twenty-five names: `n00` once, `n01` twice and so on.
        let mut at = 0.0;
        for i in 0..25 {
            for _ in 0..=i {
                cells.push_str(&vtx(&format!("c{at}"), "1", &format!("shape=n{i:02}"), at, 0.0, 5.0, 5.0));
                at += 10.0;
            }
        }
        let read = read_cells(&cells);
        let (count, cases) = warning(&read, "drawio_shape_approximated");
        assert_eq!(count, (1..=25u64).sum::<u64>(), "every stand-in is counted, named or not");
        assert_eq!(cases.len(), 20);
        assert_eq!(cases.first().map(String::as_str), Some("n24 25"));
        assert_eq!(cases.last().map(String::as_str), Some("n05 6"));
    }

    // ------------------------------------------------------------------------------------------------------------------------------------------------ fill, line and effects

    #[test]
    fn m_fill_r1_a_fill_has_a_colour_a_pattern_a_gradient_and_an_opacity() {
        let shape = |style: &str| {
            let read = read_cells(&vtx("2", "1", style, 0.0, 0.0, 100.0, 50.0));
            only(&read)
        };
        let s = shape("fillColor=#ff0000");
        let s = S(&s);
        assert_eq!((s.o("FillPattern"), s.t("FillForegnd").as_deref()), (Some(1.0), Some("#FF0000")));
        assert!(!s.has("FillForegndTrans") && !s.has("FillGradientEnabled"));
        let none = shape("fillColor=none");
        assert_eq!(S(&none).o("FillPattern"), Some(0.0));
        assert!(!S(&none).has("FillForegnd"));
        // The default is a white fill.
        let plain = shape("");
        assert_eq!((S(&plain).o("FillPattern"), S(&plain).t("FillForegnd").as_deref()), (Some(1.0), Some("#FFFFFF")));
        // Opacity: a share of fill and opacity, 1 - f/100 * o/100.
        let trans = shape("fillColor=#ff0000;fillOpacity=50;opacity=50");
        close(S(&trans).n("FillForegndTrans"), 0.75, "1 - 0.5 * 0.5");
        let trans = shape("fillColor=#ff0000;opacity=20");
        close(S(&trans).n("FillForegndTrans"), 0.8, "opacity alone");
        // A colour's own opacity (`#rrggbbaa`, `rgba()`) is part of it.
        let alpha = shape("fillColor=#ff000080");
        close(S(&alpha).n("FillForegndTrans"), 1.0 - 128.0 / 255.0, "the colour's alpha");
        // A gradient: from the fill colour to the gradient colour, `south` the default, top to bottom: the angle 90 degrees, the first stop at the top.
        let g = shape("fillColor=#ff0000;gradientColor=#0000ff");
        let s = S(&g);
        assert_eq!((s.o("FillGradientEnabled"), s.o("FillGradientDir"), s.o("FillPattern")), (Some(1.0), Some(0.0), Some(1.0)));
        close(s.n("FillGradientAngle"), 90f64.to_radians(), "south");
        assert_eq!(s.u("FillGradientAngle").as_deref(), Some("DEG"));
        let rows: Vec<(String, f64)> = g
            .sheet
            .sections
            .iter()
            .filter(|s| s.name.as_str() == "FillGradient")
            .flat_map(|s| s.rows.iter())
            .map(|r| {
                (
                    r.cells["GradientStopColor"].value.as_ref().unwrap().text().to_owned(),
                    r.cells["GradientStopPosition"].value.as_ref().unwrap().number().unwrap(),
                )
            })
            .collect();
        assert_eq!(rows, [("#FF0000".to_owned(), 0.0), ("#0000FF".to_owned(), 1.0)]);
        for (direction, degrees) in [("north", 270.0), ("east", 0.0), ("west", 180.0)] {
            let g = shape(&format!("fillColor=#ff0000;gradientColor=#0000ff;gradientDirection={direction}"));
            close(S(&g).n("FillGradientAngle"), f64::to_radians(degrees), direction);
        }
        // A gradient colour with no fill is no gradient.
        let no_fill = shape("fillColor=none;gradientColor=#0000ff");
        assert!(!S(&no_fill).has("FillGradientEnabled"));
    }

    #[test]
    fn m_fill_r2_a_line_has_a_colour_a_weight_and_an_opacity() {
        let shape = |style: &str| {
            let read = read_cells(&vtx("2", "1", style, 0.0, 0.0, 100.0, 50.0));
            only(&read)
        };
        let s = shape("strokeColor=#00ff00;strokeWidth=3");
        let s = S(&s);
        assert_eq!((s.o("LinePattern"), s.t("LineColor").as_deref()), (Some(1.0), Some("#00FF00")));
        close(s.n("LineWeight"), 0.03, "3 px");
        assert_eq!(s.u("LineWeight").as_deref(), Some("IN"));
        let none = shape("strokeColor=none");
        assert_eq!(S(&none).o("LinePattern"), Some(0.0));
        assert!(!S(&none).has("LineColor"));
        let plain = shape("");
        close(S(&plain).n("LineWeight"), 0.01, "1 px");
        assert_eq!(S(&plain).t("LineColor").as_deref(), Some("#000000"));
        let trans = shape("strokeOpacity=25;opacity=80");
        close(S(&trans).n("LineColorTrans"), 1.0 - 0.25 * 0.8, "1 - 0.25 * 0.8");
        assert!(!S(&plain).has("LineColorTrans"));
        // A bad width is the default (the style reader's rule): one pixel.
        close(S(&shape("strokeWidth=abc")).n("LineWeight"), 0.01, "1 px");
    }

    #[test]
    fn v20_a_dash_pattern_is_a_line_pattern_of_the_model() {
        let pattern = |style: &str| {
            let read = read_cells(&vtx("2", "1", style, 0.0, 0.0, 100.0, 50.0));
            S(&only(&read)).n("LinePattern")
        };
        assert_eq!(pattern("dashed=1"), 9.0, "draw.io's default `3 3`");
        assert_eq!(pattern("dashed=1;dashPattern=1 4"), 3.0);
        assert_eq!(pattern("dashed=1;dashPattern=8 8"), 2.0);
        assert_eq!(pattern("dashed=0;dashPattern=8 8"), 1.0, "the pattern needs `dashed`");
        assert_eq!(pattern(""), 1.0);
        assert_eq!(pattern("dashed=1;dashPattern=1 1"), 10.0);
        assert_eq!(pattern("dashed=1;dashPattern=3 3"), 9.0);
        assert_eq!(pattern("dashed=1;dashPattern=4 4"), 9.0);
        assert_eq!(pattern("dashed=1;dashPattern=5 4"), 2.0);
        assert_eq!(pattern("dashed=1;dashPattern=1 3"), 10.0);
        assert_eq!(pattern("dashed=1;dashPattern=0.5 3"), 10.0);
        assert_eq!(pattern("dashed=1;dashPattern=1 3.5"), 3.0);
        assert_eq!(pattern("dashed=1;dashPattern=4 1 1 1"), 11.0, "close dash, dot");
        assert_eq!(pattern("dashed=1;dashPattern=8 1 1 1"), 4.0, "dash, dot");
        assert_eq!(pattern("dashed=1;dashPattern=4 4 4 4"), 2.0, "a second mark over 1 is another pattern");
        assert_eq!(pattern("dashed=1;dashPattern=3"), 2.0, "any other pattern");
        assert_eq!(pattern("dashed=1;dashPattern=abc"), 9.0, "a pattern that is no pattern is draw.io's default");
        assert_eq!(pattern("dashed=1;strokeColor=none"), 0.0, "no line is no pattern");
    }

    #[test]
    fn m_fill_r5_a_shadow_is_an_offset_one_at_a_quarter_of_the_black() {
        let read = read_cells(&vtx("2", "1", "shadow=1", 0.0, 0.0, 100.0, 50.0));
        let shape = only(&read);
        let s = S(&shape);
        assert_eq!((s.o("ShdwPattern"), s.o("ShapeShdwType"), s.t("ShdwForegnd").as_deref()), (Some(1.0), Some(1.0), Some("#000000")));
        close(s.n("ShdwForegndTrans"), 0.75, "a quarter opaque");
        close(s.n("ShapeShdwOffsetX"), 0.02, "2 px right");
        close(s.n("ShapeShdwOffsetY"), -0.03, "3 px down is negative in the model's y");
        assert_eq!((s.u("ShapeShdwOffsetX").as_deref(), s.u("ShapeShdwOffsetY").as_deref()), (Some("IN"), Some("IN")));
        let plain = read_cells(&vtx("2", "1", "", 0.0, 0.0, 100.0, 50.0));
        assert!(!S(&only(&plain)).has("ShdwPattern"));
        // The page's `shadow="1"` gives every shape one.
        let page = read_with("shadow=\"1\"", &vtx("2", "1", "", 0.0, 0.0, 100.0, 50.0));
        assert_eq!(S(&only(&page)).o("ShdwPattern"), Some(1.0));
        // A named colour style has one too (it is `fancy`).
        let blue = read_cells(&vtx("2", "1", "blue", 0.0, 0.0, 100.0, 50.0));
        assert_eq!(S(&only(&blue)).o("ShdwPattern"), Some(1.0));
        let plain_blue = read_cells(&vtx("2", "1", "plain-blue", 0.0, 0.0, 100.0, 50.0));
        assert!(!S(&only(&plain_blue)).has("ShdwPattern"));
    }

    #[test]
    fn v21_an_effect_is_drawn_plain_and_counted_once_for_each_key_a_cell_turns_on() {
        let cells = format!(
            "{}{}{}",
            vtx("a", "1", "sketch=1;fillStyle=hachure;glass=1;fillColor=#ff0000", 0.0, 0.0, 50.0, 50.0),
            vtx("b", "1", "comic=1;rough=0", 100.0, 0.0, 50.0, 50.0),
            vtx("c", "1", "sketch=0", 200.0, 0.0, 50.0, 50.0)
        );
        let read = read_cells(&cells);
        let shapes = top(&read);
        assert_eq!(S(&shapes[0]).t("FillForegnd").as_deref(), Some("#FF0000"), "drawn plain, with its fill and line");
        assert_eq!(S(&shapes[1]).o("LinePattern"), Some(1.0));
        let (count, cases) = warning(&read, "drawio_effect_dropped");
        assert_eq!(count, 3, "the first shape's sketch and glass, the second's comic");
        assert_eq!(cases, ["comic 1", "glass 1", "sketch 1"], "by count, then by name");
        let ignored = warning(&read, "drawio_style_keys_ignored");
        assert_eq!(ignored, (1, vec!["fillStyle 1".to_owned()]), "the key that tunes `sketch` is ignored, and no effect key is");
        // A named style that turns an effect on counts: `blue` is `fancy`, which has glass.
        let blue = read_cells(&vtx("a", "1", "blue", 0.0, 0.0, 50.0, 50.0));
        assert_eq!(warning(&blue, "drawio_effect_dropped").0, 1);
    }

    // ------------------------------------------------------------------------------------------------------------------------------------------------ groups

    #[test]
    fn v10_a_group_measures_its_members_in_its_own_frame() {
        // The group at (100, 100), 200 by 100 px, holds a child at (20, 10), 40 by 30: on an 11 inch page whose origin is (0, 0) its own pin is (2, 10 - 1.5 ... ) and the child's pin is
        // 0.4 inch in and 0.75 up from the group's corner: 0.01 * (100 - 25).
        let cells = format!("{}{}", vtx("g", "1", "", 100.0, 100.0, 200.0, 100.0), vtx("c", "g", "", 20.0, 10.0, 40.0, 30.0));
        let read = read_cells(&cells);
        let group = only(&read);
        let g = S(&group);
        assert_eq!(group.kind, ShapeType::Group);
        close(g.n("PinX"), 2.0, "the group's pin on the page: x 100 + 100");
        close(g.n("PinY"), 11.0 - 1.5, "the group's pin on the page: y 100 + 50 down");
        let members = g.members();
        assert_eq!(members.len(), 1);
        let c = S(&members[0]);
        close(c.n("PinX"), 0.4, "0.01 * (the centre's x, 140, less the group's left, 100)");
        close(c.n("PinY"), 0.75, "0.01 * (100 - 25): the group's bottom less the centre's y");
        close(c.n("Width"), 0.4, "Width");
        assert!(!c.has("Angle"));
        assert_eq!(c.f("LocPinX").as_deref(), Some("Width*0.5"));
    }

    #[test]
    fn v10_a_turned_group_turns_its_members_back_and_each_member_is_where_the_file_says() {
        // A group at (100, 100), 200 by 100, `rotation=90`, holding a child saved where the turn put it, with `rotation=90`: its box (centre (230, 150) here) is on the page already turned.
        // The group's centre is (200, 150); the child's centre is 30 px right of it on the page. Turned back by 90 degrees (anticlockwise on the page) that offset is 30 px up: the
        // child's pin in the group's frame is (w/2 + 0, h/2 + 30) from the corner, 1.0 across and 0.8 up, and its own turn is none (90 - 90).
        let cells = format!("{}{}", vtx("g", "1", "rotation=90", 100.0, 100.0, 200.0, 100.0), vtx("c", "g", "rotation=90", 120.0, 35.0, 20.0, 20.0));
        let read = read_cells(&cells);
        let group = only(&read);
        let g = S(&group);
        close(g.n("Angle"), -90f64.to_radians(), "the group's Angle");
        let c = &g.members()[0];
        let c = S(c);
        // The child's box is at (120, 35) in the group's own coordinates, so on the page its top-left is (220, 135) and its centre (230, 145): 30 px right of the group's centre and 5 up.
        // Turned back by 90 degrees anticlockwise on the page: (dx, dy) = (30, -5) becomes (dy', ...) = (-5 ... ), worked in the test below with the same rotation as the code.
        let (dx, dy) = (230.0 - 200.0, 145.0 - 150.0);
        let (back_x, back_y) = (dy, -dx); // a quarter turn anticlockwise on the page (y down): (x, y) -> (y, -x)
        close(c.n("PinX"), (100.0 + back_x) / 100.0, "x from the group's corner");
        close(c.n("PinY"), (50.0 - back_y) / 100.0, "y up from the group's corner");
        assert!(!c.has("Angle"), "its own turn less its group's is nothing");
        // A member that is turned further has the difference.
        let cells = format!("{}{}", vtx("g", "1", "rotation=90", 100.0, 100.0, 200.0, 100.0), vtx("c", "g", "rotation=120", 120.0, 35.0, 20.0, 20.0));
        let read = read_cells(&cells);
        let group = only(&read);
        close(S(&S(&group).members()[0]).n("Angle"), -30f64.to_radians(), "-(120 - 90)");
        // A group with no turn leaves its members as they are.
        let cells = format!("{}{}", vtx("g", "1", "", 100.0, 100.0, 200.0, 100.0), vtx("c", "g", "rotation=30", 20.0, 10.0, 40.0, 30.0));
        let read = read_cells(&cells);
        let group = only(&read);
        close(S(&S(&group).members()[0]).n("Angle"), -30f64.to_radians(), "own turn");
        // A group's flip is no cell: its own outline is mirrored.
        let cells = format!("{}{}", vtx("g", "1", "flipH=1;shape=triangle", 0.0, 0.0, 100.0, 50.0), vtx("c", "g", "", 10.0, 10.0, 10.0, 10.0));
        let read = read_cells(&cells);
        let group = only(&read);
        let s = S(&group);
        assert!(!s.has("FlipX") && !s.has("FlipY"));
        same_points(&s.geo()[0].draw(), &[(1.0, 0.0), (0.0, 0.5), (1.0, 1.0), (1.0, 0.0)], "a triangle mirrored left to right");
        // The same shape that is no group has the cell.
        let read = read_cells(&vtx("g", "1", "flipH=1;shape=triangle", 0.0, 0.0, 100.0, 50.0));
        assert_eq!(S(&only(&read)).o("FlipX"), Some(1.0));
    }

    #[test]
    fn m_group_r1_a_vertex_with_children_is_a_group_whose_members_are_in_file_order_to_the_depth_cap() {
        let cells = format!(
            "{}{}{}{}{}",
            vtx("g", "1", "", 0.0, 0.0, 300.0, 300.0),
            vtx("h", "g", "container=1", 10.0, 10.0, 200.0, 200.0),
            vtx("a", "h", "", 10.0, 10.0, 20.0, 20.0),
            vtx("b", "h", "", 50.0, 10.0, 20.0, 20.0),
            vtx("c", "g", "", 220.0, 10.0, 20.0, 20.0)
        );
        let read = read_cells(&cells);
        let g = only(&read);
        assert_eq!(g.kind, ShapeType::Group);
        let members = S(&g).members();
        assert_eq!(members.len(), 2, "h and c");
        assert_eq!(members[0].kind, ShapeType::Group);
        assert_eq!(members[1].kind, ShapeType::Shape);
        let inner = S(&members[0]).members();
        assert_eq!(inner.len(), 2);
        // At the second level: a's centre is 20 px right of h's left and 20 px below its top: 0.2 across, 2.0 - 0.2 up.
        close(S(&inner[0]).n("PinX"), 0.2, "a's x in h's frame");
        close(S(&inner[0]).n("PinY"), 2.0 - 0.2, "a's y in h's frame");
        close(S(&inner[1]).n("PinX"), 0.6, "b's x in h's frame");
        // c is in g's frame, 220 + 10 from its left, 10 + 10 from its top.
        close(S(&members[1]).n("PinX"), 2.3, "c's x in g's frame");
        close(S(&members[1]).n("PinY"), 3.0 - 0.2, "c's y in g's frame");
        // The depth cap: a chain of 199 groups below the first reads to its end, and the model's check holds.
        let mut deep = String::new();
        for i in 0..150 {
            let parent = if i == 0 { "1".to_owned() } else { format!("d{}", i - 1) };
            deep.push_str(&vtx(&format!("d{i}"), &parent, "", 1.0, 1.0, 1000.0 - f64::from(i), 1000.0 - f64::from(i)));
        }
        let read = read_cells(&deep);
        let mut shape = only(&read);
        let mut levels = 1;
        while let Some(next) = shape.children.get(0).cloned() {
            shape = next;
            levels += 1;
        }
        assert_eq!(levels, 150);
    }

    #[test]
    fn e5_a_port_is_a_member_of_its_parent_and_a_group_of_its_own_children() {
        let port = "<mxCell id=\"p\" value=\"\" vertex=\"1\" parent=\"s\"><mxGeometry x=\"1\" y=\"0.5\" width=\"10\" height=\"10\" relative=\"1\" as=\"geometry\"><mxPoint x=\"-5\" y=\"-5\" as=\"offset\"/></mxGeometry></mxCell>";
        let inner = vtx("i", "p", "", 0.0, 0.0, 4.0, 4.0);
        let cells = format!("{}{port}{inner}", vtx("s", "1", "", 100.0, 50.0, 200.0, 100.0));
        let read = read_cells(&cells);
        let shape = only(&read);
        assert_eq!(shape.kind, ShapeType::Group, "its port makes it a group");
        let members = S(&shape).members();
        assert_eq!(members.len(), 1);
        let p = S(&members[0]);
        assert_eq!(members[0].kind, ShapeType::Group, "the port holds a member itself");
        // The port's centre is the middle of s's right side: (300, 100) on the page, so 2.0 across and 0.5 up from s's bottom-left... y: s bottom is 150, so 0.5.
        close(p.n("PinX"), 2.0, "the port's x in its parent's frame");
        close(p.n("PinY"), 0.5, "the port's y in its parent's frame");
        assert_eq!(S(&members[0].children.get(0).unwrap().clone()).members().len(), 0);
    }

    #[test]
    fn a_cell_that_is_neither_vertex_nor_edge_draws_nothing_and_hands_its_children_to_its_parent() {
        // V20 of the file spec: the cell `n` at (100, 50), 200 by 100, holds a shape at (10, 10), 20 by 20 and a port at x 1, y 0.5, offset (-5, -5).
        let n = "<mxCell id=\"n\" parent=\"1\"><mxGeometry x=\"100\" y=\"50\" width=\"200\" height=\"100\" as=\"geometry\"/></mxCell>";
        let port = "<mxCell id=\"p\" vertex=\"1\" parent=\"n\"><mxGeometry x=\"1\" y=\"0.5\" width=\"10\" height=\"10\" relative=\"1\" as=\"geometry\"><mxPoint x=\"-5\" y=\"-5\" as=\"offset\"/></mxGeometry></mxCell>";
        let cells = format!("{n}{}{port}", vtx("c", "n", "", 10.0, 10.0, 20.0, 20.0));
        let read = read_cells(&cells);
        let shapes = top(&read);
        assert_eq!(shapes.len(), 2, "no shape for n, and its two children where n was");
        // c's top-left is at (110, 60) on the page, so its centre is (120, 70): the page's origin is (0, 0), so 1.2 across and 11 - 0.7 up.
        close(S(&shapes[0]).n("PinX"), 1.2, "c");
        close(S(&shapes[0]).n("PinY"), 11.0 - 0.7, "c");
        // The port's top-left is at (295, 95), so its centre is (300, 100).
        close(S(&shapes[1]).n("PinX"), 3.0, "the port");
        close(S(&shapes[1]).n("PinY"), 10.0, "the port");
        assert!(shapes.iter().all(|s| s.kind == ShapeType::Shape));
    }

    #[test]
    fn m_group_r6_a_collapsed_container_opens_expanded_in_its_other_box_and_shows_its_children() {
        let collapsed = "<mxCell id=\"g\" value=\"\" style=\"container=1\" vertex=\"1\" collapsed=\"1\" parent=\"1\"><mxGeometry x=\"100\" y=\"100\" width=\"80\" height=\"30\" as=\"geometry\"><mxRectangle x=\"100\" y=\"100\" width=\"300\" height=\"200\" as=\"alternateBounds\"/></mxGeometry></mxCell>";
        let hidden_child = "<mxCell id=\"c\" value=\"\" vertex=\"1\" visible=\"0\" parent=\"g\"><mxGeometry x=\"10\" y=\"40\" width=\"20\" height=\"20\" as=\"geometry\"/></mxCell>";
        let read = read_cells(&format!("{collapsed}{hidden_child}"));
        let g = only(&read);
        let s = S(&g);
        close(s.n("Width"), 3.0, "the expanded box's width");
        close(s.n("Height"), 2.0, "the expanded box's height");
        close(s.n("PinX"), 2.5, "centred where the expanded box is");
        close(s.n("PinY"), 11.0 - 2.0, "centred where the expanded box is");
        assert_eq!(warning(&read, "drawio_container_expanded").0, 1);
        let child = S(&s.members()[0]);
        assert!(child.geo().iter().all(|g| !g.flag("NoShow")), "its children are shown, though draw.io hid them when it folded the container");
        // A container with an alternate box that is not collapsed ignores it.
        let open = collapsed.replace(" collapsed=\"1\"", "");
        let read = read_cells(&format!("{open}{hidden_child}"));
        close(S(&only(&read)).n("Width"), 0.8, "the box as it is");
        assert_eq!(warning(&read, "drawio_container_expanded").0, 0);
        // An alternate box that moves the container moves its children with it.
        let moved = collapsed.replace("<mxRectangle x=\"100\" y=\"100\"", "<mxRectangle x=\"150\" y=\"120\"");
        let read = read_cells(&format!("{moved}{hidden_child}"));
        let g = only(&read);
        close(S(&g).n("PinX"), (150.0 + 150.0) / 100.0, "the expanded box's centre");
        let child = &S(&g).members()[0];
        close(S(child).n("PinX"), 0.2, "the child keeps its place in the container's own frame");
    }

    // ------------------------------------------------------------------------------------------------------------------------------------------------ the stubs and the budgets

    #[test]
    fn what_a_later_task_reads_is_counted_and_not_dropped_without_a_word() {
        let edge = "<mxCell id=\"e\" edge=\"1\" parent=\"1\"><mxGeometry relative=\"1\" as=\"geometry\"/></mxCell>";
        let label = "<mxCell id=\"l\" value=\"x\" vertex=\"1\" connectable=\"0\" parent=\"e\"><mxGeometry relative=\"1\" as=\"geometry\"/></mxCell>";
        let text = "<mxCell id=\"t\" value=\"hello\" vertex=\"1\" parent=\"1\"><mxGeometry x=\"0\" y=\"0\" width=\"10\" height=\"10\" as=\"geometry\"/></mxCell>";
        let data = "<object id=\"d\" label=\"\" owner=\"Ann\"><mxCell vertex=\"1\" parent=\"1\"><mxGeometry x=\"20\" y=\"0\" width=\"10\" height=\"10\" as=\"geometry\"/></mxCell></object>";
        let picture = vtx("p", "1", "shape=image;image=data:image/png,iVBORw0KGgo=", 40.0, 0.0, 10.0, 10.0);
        let icon = vtx("q", "1", "shape=label;image=https://example.com/a.png", 60.0, 0.0, 10.0, 10.0);
        let stencil = vtx("s", "1", "shape=stencil(AAAA)", 80.0, 0.0, 10.0, 10.0);
        let read = read_with("background=\"#ff0000\"", &format!("{edge}{label}{text}{data}{picture}{icon}{stencil}"));
        let (count, cases) = warning(&read, "drawio_not_read_yet");
        let by: std::collections::BTreeMap<String, String> =
            cases.iter().filter_map(|c| c.split_once(' ').map(|(a, b)| (a.to_owned(), b.to_owned()))).collect();
        assert_eq!(by.get("edges"), None, "connectors are made: the connector and its label are no stub's: {cases:?}");
        assert_eq!(by.get("text"), None, "the shape's label and the connector's are read: they are no stub's: {cases:?}");
        assert_eq!(by.get("data"), None, "and so is the wrapper's data: {cases:?}");
        assert_eq!(by.get("images").map(String::as_str), Some("3"), "a picture, an image on a label, and the page's colour: {cases:?}");
        assert_eq!(by.get("stencil").map(String::as_str), Some("1"));
        assert_eq!(count, 4, "the sum of them all");
        // The shapes themselves are on the page, with their frames, and the connector.
        assert_eq!(top(&read).len(), 6);
        // A page with nothing a later task reads says nothing.
        let quiet = read_cells(&vtx("2", "1", "", 0.0, 0.0, 10.0, 10.0));
        assert!(!quiet.report.warnings.contains_key("drawio_not_read_yet"));
    }

    #[test]
    fn the_model_a_read_holds_is_counted_in_bytes_and_in_the_work_it_took() {
        let few = read_cells(&vtx("2", "1", "shape=hexagon", 0.0, 0.0, 10.0, 10.0));
        let cells: String = (0..50).map(|i| vtx(&format!("c{i}"), "1", "shape=hexagon", f64::from(i) * 20.0, 0.0, 10.0, 10.0)).collect();
        let many = read_cells(&cells);
        assert!(few.report.model_bytes > 1000, "{}", few.report.model_bytes);
        let each = (many.report.model_bytes - few.report.model_bytes) / 49;
        assert!(each > 1000, "a shape of seven rows and some thirty cells costs more than a kilobyte: {each}");
        assert!(many.report.work.model_cells >= 50 && many.report.work.model_items > 50 * 20, "{:?}", many.report.work);
        assert!(many.report.work.total() <= Limits::default().max_read_work);
    }

    #[test]
    fn a_model_past_its_memory_is_refused_in_words_and_never_built_whole() {
        let cells: String = (0..400).map(|i| vtx(&format!("c{i}"), "1", "shape=hexagon", f64::from(i) * 20.0, 0.0, 10.0, 10.0)).collect();
        let xml = model("", &cells);
        let limits = Limits { max_model_bytes: 200_000, ..Limits::default() };
        let err = read(xml.as_bytes(), &limits).unwrap_err();
        assert_eq!(err.class, "out_of_memory", "{err:?}");
        assert!(err.words.contains("memory"), "{}", err.words);
        // With the room it reads.
        assert!(read(xml.as_bytes(), &Limits { max_model_bytes: 200_000_000, ..Limits::default() }).is_ok());
    }
}
