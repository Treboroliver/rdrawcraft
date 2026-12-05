//! The window's settings: the window holds a profile, saves what changed at the next frame and when it closes, and tells the person what the profile has to say.
//! The profile here is in a memory host: nothing reads or writes the real settings.

use std::sync::Arc;

use rdrawcraft_engine::Session;
use rdrawcraft_engine::prefs::SCHEMA_VERSION;
use rdrawcraft_ui_egui::RdrawcraftApp;
use rdrawcraft_ui_egui::prefs_host::{LocaleSource, MemoryHost, Profile, WindowPrefs};
use eframe::App;
use serde_json::json;

use crate::support::{run_command, window};

fn profile(host: &Arc<MemoryHost>) -> Profile<WindowPrefs> {
    Profile::<WindowPrefs>::open_host(host.clone(), LocaleSource::Fixed(Some("fr_FR.UTF-8".to_owned()))).0
}

#[test]
fn the_window_saves_what_changed_at_the_next_frame() {
    let host = Arc::new(MemoryHost::default());
    let mut w = window(RdrawcraftApp::new(Session::new(), None).with_prefs(profile(&host)), [900.0, 600.0]);
    w.step();
    assert_eq!(host.config_text(), None, "a window that nobody changed writes nothing");
    let named = w.state_mut().prefs_mut().unwrap().update(|p| p.engine.proofing.grammar = true);
    assert_eq!(named.len(), 1);
    assert_eq!(named[0].describe(), "proofing.grammar: false -> true");
    w.step();
    let text = host.config_text().unwrap();
    assert!(text.contains("grammar = true") && text.contains("editing = [\"fr-FR\"]"), "{text}");
}

#[test]
fn the_window_saves_when_it_closes() {
    let host = Arc::new(MemoryHost::default());
    let mut w = window(RdrawcraftApp::new(Session::new(), None).with_prefs(profile(&host)), [900.0, 600.0]);
    w.step();
    w.state_mut().prefs_mut().unwrap().update(|p| p.engine.autocorrect.smart_quotes = false);
    // No frame in between: the window is closing.
    w.state_mut().on_exit();
    let text = host.config_text().unwrap();
    assert!(text.contains("smart_quotes = false"), "{text}");
}

#[test]
fn the_window_keeps_the_engines_sections_and_its_own_in_one_file() {
    let host = Arc::new(MemoryHost::default());
    let mut p = profile(&host);
    p.flush().unwrap();
    let text = host.config_text().unwrap();
    for section in ["[proofing]", "[autocorrect]", "[autocorrect.exceptions]", "[language]", "[interface]"] {
        assert!(text.contains(section), "{section} in\n{text}");
    }
    assert!(text.starts_with(&format!("schema_version = {SCHEMA_VERSION}")), "{text}");
}

#[test]
fn what_the_profile_has_to_say_is_the_status_bars_notice() {
    let host = Arc::new(MemoryHost::default());
    let mut w = window(RdrawcraftApp::new(Session::new(), None).with_prefs(profile(&host)), [900.0, 600.0]);
    w.step();
    assert_eq!(w.state().notice(), None);
    // A program set an editing language that is not a language tag: it was brought into range, and the person is told once.
    w.state_mut().prefs_mut().unwrap().update(|p| p.engine.language.editing = vec!["not a tag".to_owned(), "de-DE".to_owned()]);
    w.step();
    let notice = w.state().notice().unwrap_or_default().to_owned();
    assert!(notice.contains("editing languages dropped"), "{notice}");
    assert_eq!(w.state().prefs().unwrap().get().engine.language.editing, vec!["de-DE".to_owned()]);
}

#[test]
fn a_window_with_no_settings_is_as_it_was() {
    let mut w = window(RdrawcraftApp::new(Session::new(), None), [900.0, 600.0]);
    w.step();
    assert!(w.state().prefs().is_none());
    w.state_mut().on_exit();
}

/// A window on a settings text, with what opening it said.
fn open_text(text: Option<&str>) -> (Arc<MemoryHost>, RdrawcraftApp, Vec<String>) {
    let host = Arc::new(MemoryHost::default());
    if let Some(text) = text {
        host.set_config(text);
    }
    let (profile, report) = Profile::<WindowPrefs>::open_host(host.clone(), LocaleSource::Fixed(None));
    (host, RdrawcraftApp::new(Session::new(), None).with_prefs(profile), report.notes)
}

/// The minimum distance between doubled connection points the window holds, in paper inches.
fn min_gap(app: &RdrawcraftApp) -> f64 {
    app.window_state()["connectionMinGap"].as_f64().unwrap()
}

/// The minimum distance between doubled points of a settings file. A file with none (every file from before it was kept) reads 3 mm and says nothing; one in
/// range is taken as it is; one outside it is brought to the nearest end and a number that is no distance gives 3 mm, each said in words; and what was brought into range is
/// what is saved, so the next opening says nothing.
#[test]
fn the_minimum_distance_of_a_settings_file_is_taken_bounded_or_defaulted() {
    const DEFAULT: f64 = 3.0 / 25.4;
    for text in
        [None, Some("schema_version = 1\n"), Some("schema_version = 1\n\n[interface]\n"), Some("schema_version = 1\n\n[proofing]\ngrammar = true\n")]
    {
        let (_, app, notes) = open_text(text);
        assert_eq!((min_gap(&app), notes.len()), (DEFAULT, 0), "{text:?}: {notes:?}");
    }
    let file = |value: &str| format!("schema_version = 1\n\n[interface]\nconnection_min_gap = {value}\n");
    for (value, want) in [("0.01", 0.01), ("2.0", 2.0), ("0.25", 0.25), ("1", 1.0)] {
        let (_, app, notes) = open_text(Some(&file(value)));
        assert_eq!((min_gap(&app), notes.len()), (want, 0), "{value}: {notes:?}");
    }
    let outside = [("0.005", 0.01), ("0.0", 0.01), ("-1.0", 0.01), ("-0.0", 0.01), ("2.5", 2.0), ("1e300", 2.0)];
    let no_number = ["nan", "-nan", "inf", "-inf"].map(|value| (value, DEFAULT));
    for (value, want) in outside.into_iter().chain(no_number) {
        let (host, mut app, notes) = open_text(Some(&file(value)));
        assert_eq!(min_gap(&app), want, "{value}");
        assert!(notes.len() == 1 && notes[0].contains("interface.connection_min_gap") && notes[0].contains("0.01 in to 2 in"), "{value}: {notes:?}");
        app.prefs_mut().unwrap().flush().unwrap();
        let saved = host.config_text().unwrap();
        let (again, notes) = Profile::<WindowPrefs>::open_host(host.clone(), LocaleSource::Fixed(None));
        assert!(notes.notes.is_empty(), "{value}: saved in range, so said once: {:?}\n{saved}", notes.notes);
        assert_eq!(min_gap(&RdrawcraftApp::new(Session::new(), None).with_prefs(again)), want, "{value}: {saved}");
    }
    // A value that is no number at all resets its section, as any part of the settings that does not fit does.
    let (_, app, notes) = open_text(Some(&file("\"3 mm\"")));
    assert_eq!(min_gap(&app), DEFAULT);
    assert!(notes.iter().any(|n| n.contains("[interface]") && n.contains("does not fit")), "{notes:?}");
}

/// A run with no profile of its own (`RDRAWCRAFT_NO_PREFS`) keeps the distance for the run, and a newer file is shown and never written over.
#[test]
fn the_minimum_distance_lasts_a_run_in_memory_and_leaves_a_newer_file_alone() {
    let mut w =
        window(RdrawcraftApp::new(Session::new(), None).with_prefs(Profile::<WindowPrefs>::in_memory(LocaleSource::Fixed(None))), [900.0, 600.0]);
    run_command(&mut w, "window.connectionMinGap", json!({"inches": 0.25}));
    assert_eq!(min_gap(w.state()), 0.25);
    let newer = "schema_version = 99\n\n[interface]\nconnection_min_gap = 0.5\n";
    let (host, app, _) = open_text(Some(newer));
    let mut w = window(app, [900.0, 600.0]);
    w.step();
    assert_eq!(min_gap(w.state()), 0.5, "a newer file is read");
    run_command(&mut w, "window.connectionMinGap", json!({"inches": 0.125}));
    assert_eq!(min_gap(w.state()), 0.125, "the change lasts the run");
    w.state_mut().on_exit();
    assert_eq!(host.config_text().as_deref(), Some(newer));
}

#[test]
fn a_read_only_profile_does_not_stop_the_window_closing() {
    let host = Arc::new(MemoryHost::default());
    host.set_config("schema_version = 99\n");
    let mut w = window(RdrawcraftApp::new(Session::new(), None).with_prefs(profile(&host)), [900.0, 600.0]);
    w.step();
    w.state_mut().prefs_mut().unwrap().update(|p| p.engine.proofing.hide_errors = true);
    w.step();
    w.state_mut().on_exit();
    assert_eq!(host.config_text().as_deref(), Some("schema_version = 99\n"), "a newer file is never written over");
}
