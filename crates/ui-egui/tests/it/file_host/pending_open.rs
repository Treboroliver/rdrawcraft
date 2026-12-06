//! A desktop or control Open, with the test host holding the actual read until a later frame.

use rdrawcraft_engine::Session;
use rdrawcraft_ui_egui::{ControlReply, RdrawcraftApp, DocumentOpens};
use serde_json::Value;

use super::*;
use crate::support::send;

fn finish_after_controls(desktop: Option<&DocumentOpens>, commands: &[(&str, Value)], revision_delta: u64) -> (Window, Option<ControlReply>) {
    let _memory = Memory::on();
    let host = Page::new();
    let (tx, rx) = channel();
    let mut w = egui_kittest::Harness::builder().with_size([900.0, 600.0]).build_eframe(|cc| {
        let app = RdrawcraftApp::new(Session::new(), Some(rx))
            .with_inline_pictures(rdrawcraft_ui_egui::render_worker::bundled_drawer())
            .with_file_host(host.clone());
        match desktop {
            Some(opens) => app.with_document_opens(opens.clone(), &cc.egui_ctx),
            None => app,
        }
    });
    run_command(&mut w, "file.new", json!({}));
    let path = place("incoming.vsdx");
    memfs::put(&path, fixture::two_pages_vsdx(), Keep::Once).unwrap();
    let open_reply = if let Some(opens) = desktop {
        opens.push(&path);
        None
    } else {
        Some(send(&tx, "engine.execute", json!({"command": "file.open", "params": {"path": path}})))
    };
    w.step();
    assert!(w.state().opening_now().is_some() && w.state().is_modal_open());
    let revision = w.state().session().revision();
    let answers: Vec<_> = commands.iter().map(|(id, params)| send(&tx, "engine.execute", json!({"command": id, "params": params}))).collect();
    w.step();
    for answer in answers {
        answer.try_recv().expect("the control command was answered").expect("the command succeeded on the outgoing drawing");
    }
    assert!(w.state().opening_now().is_some(), "the read is still pending after the control replies");
    assert_eq!(w.state().session().revision(), revision + revision_delta, "the outgoing redraw revision");
    w.rest();
    assert!(w.state().opening_now().is_none());
    assert_eq!(host.released.lock().unwrap().as_slice(), [path], "the input file is released once");
    (w, open_reply.map(|answer| answer.try_recv().unwrap()))
}

#[test]
fn a_control_edit_acknowledged_during_a_desktop_open_stays_in_the_window() {
    let opens = DocumentOpens::default();
    let (mut w, _) = finish_after_controls(Some(&opens), &[("page.rename", json!({"id": 1, "name": "Acknowledged edit"}))], 1);
    assert_eq!(page_names(&w), ["Acknowledged edit"]);
    assert!(w.state().is_dirty());
    assert!(w.state().open_error().unwrap().contains("incoming.vsdx"));

    // A fresh desktop request waits for the refusal to be dismissed and asks about the retained edit.
    let _memory = Memory::on();
    let path = place("incoming.vsdx");
    memfs::put(&path, fixture::two_pages_vsdx(), Keep::Once).unwrap();
    opens.push(&path);
    w.step();
    assert!(!w.state().prompt_open() && w.state().open_error().is_some());
    w.state_mut().dismiss_open_error();
    w.rest();
    assert!(w.state().prompt_open());
    press(&mut w, "prompt.dont_save");
    w.rest();
    assert_eq!(page_names(&w), ["One", "Two"]);
}

#[test]
fn a_persisted_view_change_without_a_redraw_revision_is_kept_and_the_opener_gets_the_error() {
    let (mut w, reply) = finish_after_controls(None, &[("window.settings.set", json!({"grid": false}))], 0);
    assert_eq!(page_names(&w), ["Page-1"]);
    assert_eq!(w.state_mut().execute("window.settings", &json!({})).unwrap()["grid"], false);
    assert!(w.state().is_dirty());
    assert_eq!(Some(reply.unwrap().unwrap_err().as_str()), w.state().open_error());
}

#[test]
fn open_replaces_the_same_document_after_no_edit_a_no_op_or_an_edit_undone() {
    for (commands, revision_delta) in [
        (vec![], 0),
        (vec![("window.settings.set", json!({"grid": true})), ("document.inspect", json!({}))], 0),
        (vec![("page.rename", json!({"id": 1, "name": "Temporary"})), ("edit.undo", json!({}))], 2),
    ] {
        let (w, reply) = finish_after_controls(None, &commands, revision_delta);
        assert!(reply.unwrap().is_ok());
        assert_eq!(page_names(&w), ["One", "Two"]);
        assert!(w.state().open_error().is_none());
    }
}
