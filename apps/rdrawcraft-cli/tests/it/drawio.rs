//! At the command line: `convert` and `export` over draw.io files built in code by `rdrawcraft_testkit::mxfile`. A draw.io file is read by its bytes whatever it is called, opens as
//! a new drawing (the line's `in` says `drawio`), and goes to any type `convert` writes; a file that is no drawing, or is past a budget, ends the run with exit status 1 and the engine's words
//! on standard error, which hold no path and no name from the file, in a child under `ulimit -v` too.

use std::path::Path;

use rdrawcraft_engine::Session;
use rdrawcraft_testkit::mxfile::{base64, bomb, mxfile, plain_page};
use serde_json::{Value, json};

use crate::{TempDir, cli, json_lines, s, text};

/// A page of two shapes (the second a library stand-in), a right-angle connector between them and a label cell tied to it. The names a person made up are `Secret`.
fn flow() -> Vec<u8> {
    let cells = concat!(
        r#"<mxCell id="a" value="" style="" vertex="1" parent="1"><mxGeometry x="100" y="300" width="100" height="50" as="geometry"/></mxCell>"#,
        r#"<mxCell id="b" value="" style="shape=mxgraph.aws4.resourceIcon;" vertex="1" parent="1"><mxGeometry x="500" y="600" width="100" height="50" as="geometry"/></mxCell>"#,
        r#"<mxCell id="e" value="own" style="edgeStyle=orthogonalEdgeStyle;" edge="1" parent="1" source="a" target="b"><mxGeometry relative="1" as="geometry"/></mxCell>"#,
        r#"<mxCell id="l" value="tied" style="text;" vertex="1" connectable="0" parent="e"><mxGeometry x="0.2" y="4" relative="1" as="geometry"><mxPoint as="offset"/></mxGeometry></mxCell>"#
    );
    mxfile(&[plain_page("Secret page name", cells)]).into_bytes()
}

/// `convert` of a draw.io file to `out`: the line it printed, and the run.
fn convert(input: &Path, out: &Path) -> (Value, std::process::Output) {
    let run = cli(&["convert", s(input), "--out", s(out)], None);
    (json_lines(&run.stdout).into_iter().next().unwrap_or(Value::Null), run)
}

#[test]
fn a_drawio_file_converts_to_rdrawcraft_and_to_the_other_drawing_types() {
    let dir = TempDir::new("drawio-conv");
    let input = dir.write("flow.drawio", &flow());
    for (out, format) in [("flow.rdrawcraft", "rdrawcraft"), ("flow.vsdx", "vsdx"), ("flow.odg", "odg")] {
        let path = dir.path(out);
        let (line, run) = convert(&input, &path);
        assert!(run.status.success(), "{out}: {}", text(&run.stderr));
        assert_eq!((line["in"].clone(), line["format"].clone()), (json!("drawio"), json!(format)), "{out}: {line}");
        assert_eq!(line["bytes"].as_u64(), Some(std::fs::metadata(&path).unwrap().len()), "{out}");
        assert!(!line.to_string().contains("Secret"), "{out}: the names a person made up are not in a line: {line}");
        // What was written opens again, as a drawing of its own type and with the page the draw.io file named.
        let mut session = Session::new();
        let reopened = session.execute("file.open", &json!({ "path": path })).unwrap();
        assert_eq!(reopened["pages"][0]["name"], "Secret page name", "{out}");
        assert!(reopened.get("imported").is_none(), "{out}: a file RDrawCraft wrote is no import");
    }
    // The name does not decide: the same bytes called `flow.xml`, and with no extension at all.
    for name in ["flow.xml", "flow"] {
        let (line, run) = convert(&dir.write(name, &flow()), &dir.path(&format!("{name}.rdrawcraft")));
        assert!(run.status.success() && line["in"] == "drawio", "{name}: {} {line}", text(&run.stderr));
    }
}

#[test]
fn a_drawio_file_is_drawn_by_export_and_by_convert_to_a_picture() {
    let dir = TempDir::new("drawio-export");
    let input = dir.write("flow.drawio", &flow());
    let svg = dir.path("flow.svg");
    let run = cli(&["export", s(&input), "--out", s(&svg)], None);
    assert!(run.status.success(), "{}", text(&run.stderr));
    let line = json_lines(&run.stdout).remove(0);
    assert_eq!(line["format"], "svg");
    assert!(line["width"].as_f64().unwrap() > 0.0 && line["height"].as_f64().unwrap() > 0.0, "{line}");
    assert!(std::fs::read_to_string(&svg).unwrap().contains("<svg"), "a picture of the page");
    let png = dir.path("flow.png");
    let (line, run) = convert(&input, &png);
    assert!(run.status.success(), "{}", text(&run.stderr));
    assert_eq!((line["in"].clone(), line["format"].clone()), (json!("drawio"), json!("png")), "{line}");
    assert!(std::fs::read(&png).unwrap().starts_with(&[0x89, b'P', b'N', b'G']), "a PNG");
}

#[test]
fn a_library_a_wrong_encoding_and_a_bomb_end_the_run_with_the_engines_words_and_exit_1() {
    let dir = TempDir::new("drawio-refused");
    let ratio = format!("<mxfile><diagram id=\"d\">{}</diagram></mxfile>", base64(&bomb(b'a', 100 << 20)));
    let cases: [(&str, Vec<u8>, &str); 3] = [
        ("Secret-shapes.xml", b"<mxlibrary>[]</mxlibrary>".to_vec(), "library of shapes"),
        ("Secret-latin.drawio", b"<?xml version=\"1.0\" encoding=\"ISO-8859-1\"?><mxfile/>".to_vec(), "drawio_encoding_unsupported"),
        ("Secret-bomb.drawio", ratio.into_bytes(), "drawio_ratio_exceeded"),
    ];
    for (name, bytes, words) in cases {
        let input = dir.write(name, &bytes);
        for command in ["convert", "export"] {
            let out = dir.path(if command == "convert" { "x.rdrawcraft" } else { "x.svg" });
            let run = cli(&[command, s(&input), "--out", s(&out)], None);
            let said = text(&run.stderr);
            assert_eq!(run.status.code(), Some(1), "{command} {name}: {said}");
            assert!(said.contains(words), "{command} {name}: {said}");
            assert!(!said.contains("Secret") && !said.contains(s(&input)), "{command} {name}: no name and no path in the words: {said}");
            assert!(!out.exists(), "{command} {name}: nothing was written");
        }
    }
}

/// `rdrawcraft-cli convert INPUT --out OUT` run under `ulimit -v limit_kib`: how it ended and what it said.
#[cfg(target_os = "linux")]
fn convert_limited(input: &Path, out: &Path, limit_kib: u64) -> std::process::Output {
    let script = format!("ulimit -v {limit_kib} && exec \"$0\" convert \"$1\" --out \"$2\"");
    std::process::Command::new("/bin/sh")
        .arg("-c")
        .arg(script)
        .arg(crate::BIN)
        .arg(input)
        .arg(out)
        .env("RDRAWCRAFT_NO_PREFS", "1")
        .env_remove("RUST_LOG")
        .output()
        .expect("run /bin/sh")
}

#[cfg(target_os = "linux")]
#[test]
fn heavy_the_largest_pages_are_opened_or_refused_in_words_under_three_gigabytes_and_never_abort() {
    let dir = TempDir::new("drawio-heavy");
    let hexagons: String = (0..350_000)
        .map(|i| {
            format!(
                "<mxCell id=\"h{i}\" value=\"\" style=\"shape=hexagon;\" vertex=\"1\" parent=\"1\"><mxGeometry x=\"{}\" y=\"{}\" width=\"40\" height=\"40\" as=\"geometry\"/></mxCell>",
                (i % 500) * 10,
                (i / 500) * 10
            )
        })
        .collect();
    let connectors: String = (0..40_000)
        .map(|i| {
            format!("<mxCell id=\"e{i}\" style=\"edgeStyle=orthogonalEdgeStyle;\" edge=\"1\" parent=\"1\" source=\"a\" target=\"b\"><mxGeometry relative=\"1\" as=\"geometry\"/></mxCell>")
        })
        .collect();
    let ends = concat!(
        r#"<mxCell id="a" value="" style="" vertex="1" parent="1"><mxGeometry x="100" y="300" width="100" height="50" as="geometry"/></mxCell>"#,
        r#"<mxCell id="b" value="" style="" vertex="1" parent="1"><mxGeometry x="500" y="600" width="100" height="50" as="geometry"/></mxCell>"#
    );
    // Too many shapes for the model's budget: refused in words. Forty thousand connectors: opened, ten thousand routed, the rest said.
    for (name, cells, refused) in [("hexagons.drawio", hexagons, true), ("connectors.drawio", format!("{ends}{connectors}"), false)] {
        let input = dir.write(name, mxfile(&[plain_page("p", &cells)]).as_bytes());
        let out = dir.path("out.rdrawcraft");
        let run = convert_limited(&input, &out, 3_000_000);
        let said = text(&run.stderr);
        if refused {
            assert_eq!(run.status.code(), Some(1), "{name}: {said}");
            assert!(said.contains("too big to open safely") && said.contains("out_of_memory"), "{name}: {said}");
            assert!(!said.contains(name) && !said.contains(s(&input)), "{name}: no path in the words: {said}");
        } else {
            let code = run.status.code();
            assert!(code == Some(0) || (code == Some(1) && said.contains("out_of_memory")), "{name}: {code:?}: {said}");
        }
    }
}
