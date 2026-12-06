//! A `.rdrawcraft` file is recognised by its bytes before either other reader looks (the design's 1.2): `file.open` asks `rdrawcraft_native::sniff` first,
//! then `rdrawcraft_odg::sniff`, then the VSDX reader, and neither of the others can claim a `.rdrawcraft` file.

use rdrawcraft_engine::Session;
use serde_json::json;

use crate::native_common::{Dir, made, vsdx_drawing};
use crate::{blank_session, run};

/// The bytes of a `.rdrawcraft` file a session wrote.
fn rdrawcraft_bytes() -> Vec<u8> {
    let dir = Dir::new();
    let mut s = blank_session();
    made(&mut s);
    run(&mut s, "file.save_as", json!({ "path": dir.path("a.rdrawcraft") }));
    dir.read("a.rdrawcraft")
}

#[test]
fn a_rdrawcraft_file_is_sniffed_first() {
    let bytes = rdrawcraft_bytes();
    assert_eq!(rdrawcraft_native::sniff(&bytes), Some(rdrawcraft_native::Kind::Drawing));
    let dir = Dir::new();
    // Whatever the file is called: the bytes decide, and the extension gets a warning.
    let path = dir.write("x.vsdx", &bytes);
    let mut s = Session::new();
    let result = run(&mut s, "file.open", json!({ "path": path }));
    assert_eq!(result["file"]["variant"], "rdrawcraft", "{result}");
    assert_eq!(result["file"]["kind"], "drawing");
    let warnings = result["file"]["warnings"].as_array().unwrap();
    assert!(
        warnings.iter().any(|w| w.as_str().is_some_and(|w| w.contains(".vsdx") && w.contains("RDrawCraft"))),
        "the extension is told: {warnings:?}"
    );
    assert!(result["file"]["warning_count"].as_u64().unwrap() >= 1);
    assert_eq!(result["pages"].as_array().unwrap().len(), 2, "the drawing is the file's");
    // A name that is right says nothing.
    let right = dir.write("y.rdrawcraft", &bytes);
    let mut t = Session::new();
    let result = run(&mut t, "file.open", json!({ "path": right }));
    assert_eq!(result["file"]["warning_count"], 0, "{result}");
    assert_eq!(result["file"]["warnings"], json!([]));
}

#[test]
fn the_odg_and_vsdx_readers_refuse_a_rdrawcraft_file() {
    let bytes = rdrawcraft_bytes();
    assert!(rdrawcraft_odg::sniff(&bytes).is_none(), "no ODF type and no ODF manifest");
    let refused = rdrawcraft_vsdx::read(&bytes, &rdrawcraft_vsdx::Limits::default()).expect_err("the VSDX reader takes no .rdrawcraft file");
    assert_eq!(refused.kind(), rdrawcraft_vsdx::ErrorKind::NotAPackage, "a non-OPC class, not damage: {}", refused.class());
    // And the other way: a VSDX file is no `.rdrawcraft` file, and goes to the VSDX reader as before.
    let vsdx = vsdx_drawing();
    assert!(rdrawcraft_native::sniff(&vsdx).is_none());
    let dir = Dir::new();
    let mut s = Session::new();
    let result = run(&mut s, "file.open", json!({ "path": dir.write("a.vsdx", &vsdx) }));
    assert_eq!(result["file"]["variant"], "vsdx");
}

#[test]
fn a_damaged_rdrawcraft_file_is_refused_in_words_and_leaves_the_drawing_open() {
    let mut bytes = rdrawcraft_bytes();
    let dir = Dir::new();
    let mut s = blank_session();
    run(&mut s, "page.add", json!({ "name": "Kept" }));
    let before = crate::snapshot(&s);
    // The first entry is intact, so the file is a `.rdrawcraft` file; the rest of it is cut off.
    bytes.truncate(bytes.len() / 2);
    let path = dir.write("cut.rdrawcraft", &bytes);
    let error = s.execute("file.open", &json!({ "path": path })).unwrap_err();
    let words = error.to_string();
    assert!(words.contains("damaged") || words.contains("cannot") || words.contains("not a drawing file"), "{words}");
    assert!(!words.contains(&path), "no path in the words: {words}");
    assert_eq!(crate::snapshot(&s), before, "a file that cannot be opened leaves the open drawing as it is");
}

#[test]
fn a_file_of_a_major_version_this_build_does_not_know_is_refused_naming_it() {
    use rdrawcraft_container::zip::{Archive, ArchiveWriter, Method};
    let bytes = rdrawcraft_bytes();
    // The same package with its manifest's version made 2.0.
    let mut archive = Archive::read(&bytes, &rdrawcraft_container::Limits::default()).unwrap();
    let names: Vec<String> = archive.entries().iter().map(|e| e.name.clone()).collect();
    let mut w = ArchiveWriter::new();
    for (k, name) in names.iter().enumerate() {
        let data = archive.inflate(k, &mut rdrawcraft_container::Work::default()).unwrap();
        let data = if name == "manifest.xml" {
            let text = String::from_utf8(data).unwrap();
            assert!(text.contains("format=\"1.1\""), "{text}");
            text.replace("format=\"1.1\"", "format=\"2.0\"").into_bytes()
        } else {
            data
        };
        w.add(name, &data, if name == "mimetype" { Method::Stored } else { Method::Deflated }).unwrap();
    }
    let dir = Dir::new();
    let path = dir.write("new.rdrawcraft", &w.finish().unwrap());
    let error = Session::new().execute("file.open", &json!({ "path": path })).unwrap_err();
    assert!(error.to_string().contains("made by a newer RDrawCraft (format 2.0)"), "{error}");
}
