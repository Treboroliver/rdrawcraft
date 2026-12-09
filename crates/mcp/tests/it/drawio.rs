//! Through MCP: a client opens a draw.io file with `command_run` of `file.open` and reads the answer the engine gives, and a file that is no drawing is refused in words that hold
//! no path and leave the open drawing as it was. Every file is built in code by `rdrawcraft_testkit::mxfile`.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use rdrawcraft_engine::Session;
use rdrawcraft_mcp::Backend;
use rdrawcraft_testkit::mxfile::{mxfile, plain_page};
use serde_json::{Value, json};

use crate::{call, lines, talk_on, tool_json, tool_text};

/// A scratch folder under `TMPDIR`, made at a name nothing else holds and removed on drop.
struct Folder(PathBuf);

impl Folder {
    fn new() -> Folder {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        Folder::new_under(&std::env::temp_dir(), "rdrawcraft-mcp-drawio", &NEXT)
    }

    /// Makes a folder where one was not before: a name another run left behind is skipped, never used or removed.
    fn new_under(base: &Path, prefix: &str, next: &AtomicUsize) -> Folder {
        for _ in 0..64 {
            let dir = base.join(format!("{prefix}-{}-{}", std::process::id(), next.fetch_add(1, Ordering::Relaxed)));
            match make_private_folder(&dir) {
                Ok(()) => return Folder(dir),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(error) => panic!("cannot make a scratch folder: {error}"),
            }
        }
        panic!("cannot make a scratch folder: every name tried was taken");
    }

    fn path(&self) -> &Path {
        &self.0
    }

    fn write(&self, name: &str, bytes: &[u8]) -> String {
        let path = self.0.join(name);
        std::fs::write(&path, bytes).unwrap();
        path.to_str().unwrap().to_owned()
    }
}

#[cfg(unix)]
fn make_private_folder(dir: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::DirBuilderExt;
    std::fs::DirBuilder::new().mode(0o700).create(dir)
}

#[cfg(not(unix))]
fn make_private_folder(dir: &Path) -> std::io::Result<()> {
    std::fs::create_dir(dir)
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A headless server, one request at a time on the same session.
struct Server {
    backend: Backend,
    next: u64,
}

impl Server {
    fn new() -> Server {
        Server { backend: Backend::Headless(Box::new(Session::new())), next: 1 }
    }

    fn send(&mut self, message: &Value) -> Value {
        talk_on(&mut self.backend, &lines(std::slice::from_ref(message))).into_iter().next().unwrap()
    }

    /// A `command_run`: `Ok` is the answer's JSON, `Err` the words of an `isError` result.
    fn run(&mut self, command: &str, params: Value) -> Result<Value, String> {
        self.next += 1;
        let reply = self.send(&call(self.next, "command_run", json!({"id": command, "params": params})));
        if reply["result"]["isError"] == true { Err(tool_text(&reply)) } else { Ok(tool_json(&reply)) }
    }
}

/// A page of two shapes and a right-angle connector between them, with a label cell tied to it.
fn flow() -> Vec<u8> {
    let cells = concat!(
        r#"<mxCell id="a" value="" style="" vertex="1" parent="1"><mxGeometry x="100" y="300" width="100" height="50" as="geometry"/></mxCell>"#,
        r#"<mxCell id="b" value="" style="shape=mxgraph.aws4.resourceIcon;" vertex="1" parent="1"><mxGeometry x="500" y="600" width="100" height="50" as="geometry"/></mxCell>"#,
        r#"<mxCell id="e" value="own" style="edgeStyle=orthogonalEdgeStyle;" edge="1" parent="1" source="a" target="b"><mxGeometry relative="1" as="geometry"/></mxCell>"#,
        r#"<mxCell id="l" value="tied" style="text;" vertex="1" connectable="0" parent="e"><mxGeometry x="0.2" y="4" relative="1" as="geometry"><mxPoint as="offset"/></mxGeometry></mxCell>"#
    );
    mxfile(&[plain_page("Flow", cells)]).into_bytes()
}

#[test]
fn a_client_opens_a_drawio_file_as_a_new_drawing_and_is_told_what_the_open_did() {
    let folder = Folder::new();
    let mut server = Server::new();
    let opened = server.run("file.open", json!({"path": folder.write("flow.drawio", &flow())})).unwrap();
    assert_eq!(opened["file"]["variant"], "drawio");
    assert_eq!(opened["file"]["new_from_import"], true);
    assert_eq!(opened["title"], "flow");
    assert_eq!(opened["history"], json!({"undo": 0, "redo": 0}));
    assert_eq!(opened["imported"]["routed"], 1, "{opened}");
    let classes: Vec<&str> = opened["imported"]["notes"].as_array().unwrap().iter().map(|n| n["class"].as_str().unwrap()).collect();
    assert!(classes.contains(&"drawio_shape_approximated"), "{classes:?}");
    // The drawing is the session's, with nothing to save over: Save is refused as it is for any new drawing, in words.
    let refusal = server.run("file.save", json!({})).unwrap_err();
    assert!(refusal.contains("no file yet"), "{refusal}");
    let inspected = server.send(&call(9, "doc_inspect", json!({})));
    assert!(tool_text(&inspected).contains("Flow"), "the page the file names is the drawing's: {inspected}");
}

#[test]
fn a_library_a_wrong_encoding_and_a_bomb_are_refused_in_words_and_the_open_drawing_stays() {
    let folder = Folder::new();
    let mut server = Server::new();
    server.run("file.open", json!({"path": folder.write("flow.drawio", &flow())})).unwrap();
    let ratio = format!(
        "<mxfile><diagram id=\"d\">{}</diagram></mxfile>",
        rdrawcraft_testkit::mxfile::base64(&rdrawcraft_testkit::mxfile::bomb(b'a', 100 << 20))
    );
    let cases: [(&str, Vec<u8>, &str); 3] = [
        ("shapes.xml", b"<mxlibrary>[]</mxlibrary>".to_vec(), "drawio_library_not_drawing"),
        ("latin.drawio", b"<?xml version=\"1.0\" encoding=\"ISO-8859-1\"?><mxfile/>".to_vec(), "drawio_encoding_unsupported"),
        ("bomb.drawio", ratio.into_bytes(), "drawio_ratio_exceeded"),
    ];
    for (name, bytes, class) in cases {
        let path = folder.write(name, &bytes);
        let words = server.run("file.open", json!({"path": path})).unwrap_err();
        assert!(words.contains(class), "{name}: {words}");
        assert!(!words.contains(&path) && !words.contains(name), "{name}: no path in the words: {words}");
    }
    let inspected = server.send(&call(99, "doc_inspect", json!({})));
    assert!(tool_text(&inspected).contains("Flow"), "the open drawing is as it was: {inspected}");
}

#[test]
fn a_scratch_folder_never_takes_or_removes_a_folder_it_did_not_make() {
    let base = Folder::new();
    let stale = base.path().join(format!("rdrawcraft-mcp-drawio-test-{}-1", std::process::id()));
    make_private_folder(&stale).unwrap();
    std::fs::write(stale.join("keep"), b"x").unwrap();
    // The first attempt is the name that is already there: the folder made is the next one, and the stale folder stays.
    let made = Folder::new_under(base.path(), "rdrawcraft-mcp-drawio-test", &AtomicUsize::new(1));
    assert_ne!(made.path(), stale, "a folder that was there is never used");
    let made_path = made.path().to_owned();
    drop(made);
    assert!(!made_path.exists(), "the folder the test made is gone with it");
    assert_eq!(std::fs::read(stale.join("keep")).unwrap(), b"x".to_vec(), "the folder the test did not make is left alone");
    assert!(stale.is_dir());
}
