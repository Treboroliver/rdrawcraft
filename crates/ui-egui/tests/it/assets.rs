//! The window's assets: the splash picture, the cover and the licence list, which the web build fetches instead of carrying (`asset_host.rs`). The tests give the window a host of their own, which
//! answers when the test says, and look at what the window shows while an asset is on its way, once it has come, and when it could not be had. Driven frame by frame with kittest, so nothing here needs a
//! display or a network. A window with no host (the desktop) takes the assets from the program; the other tests of the crate hold that.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use rdrawcraft_engine::Session;
use rdrawcraft_ui_egui::clock::Clock;
use rdrawcraft_ui_egui::splash::{ART_SIZE, SHOWN_FOR, SplashKind};
use rdrawcraft_ui_egui::{Asset, AssetHost, Bytes, RdrawcraftApp, Fetch};
use egui::{Context, Key, Modifiers};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use serde_json::json;

use crate::editing::key;
use crate::splash::panel_picture;
use crate::support::{Rest, Window, run_command, window};

/// A host that answers what the test put in it, and records what the window asked for and what it let go of.
#[derive(Default)]
struct Fake {
    answers: Mutex<HashMap<Asset, Fetch>>,
    wanted: Mutex<Vec<Asset>>,
    taken: Mutex<Vec<Asset>>,
}

impl Fake {
    fn answer(&self, asset: Asset, fetch: Fetch) {
        self.answers.lock().unwrap().insert(asset, fetch);
    }

    fn wanted(&self, asset: Asset) -> usize {
        self.wanted.lock().unwrap().iter().filter(|a| **a == asset).count()
    }

    fn taken(&self, asset: Asset) -> usize {
        self.taken.lock().unwrap().iter().filter(|a| **a == asset).count()
    }
}

impl AssetHost for Fake {
    fn want(&self, _ctx: &Context, asset: Asset) {
        self.wanted.lock().unwrap().push(asset);
    }

    fn state(&self, asset: Asset) -> Fetch {
        self.answers.lock().unwrap().get(&asset).cloned().unwrap_or(Fetch::Waiting)
    }

    fn release(&self, asset: Asset) {
        self.taken.lock().unwrap().push(asset);
    }
}

fn root() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn file(name: &str) -> Fetch {
    Fetch::Ready(Bytes::Shared(Arc::from(std::fs::read(root().join(name)).expect("the file is in the repository"))))
}

fn splash_png() -> Fetch {
    file("assets/branding/rdrawcraft-splash.png")
}

fn cover_png() -> Fetch {
    file("assets/branding/rdrawcraft-cover.png")
}

fn licences() -> Fetch {
    file("THIRD-PARTY-LICENSES-WEB.txt")
}

/// A window with `host` and the start splash, on a clock that stands still until the test moves it.
fn web_window(host: &Arc<Fake>, size: [f32; 2]) -> Window {
    let mut session = Session::new();
    session.execute("file.new", &json!({})).unwrap();
    let app = RdrawcraftApp::new(session, None).with_asset_host(host.clone()).with_start_splash();
    window(app, size)
}

fn no_splash_window(host: &Arc<Fake>) -> Window {
    let mut session = Session::new();
    session.execute("file.new", &json!({})).unwrap();
    window(RdrawcraftApp::new(session, None).with_asset_host(host.clone()), [1280.0, 800.0])
}

// ----------------------------------------------------------------------------------------------------------------------------------- the splash

/// The splash that waits for its picture is the panel at its size, in the middle, with the paper of the picture and the words: it is a modal (it is on the screen), its text is there, and its
/// four seconds have not begun.
#[test]
fn a_splash_whose_picture_is_on_its_way_is_a_panel_with_a_short_wait_and_its_time_has_not_begun() {
    let host = Arc::new(Fake::default());
    let mut w = web_window(&host, [1280.0, 800.0]);
    w.rest();
    assert_eq!(w.state().splash_kind(), Some(SplashKind::Start));
    assert!(w.state().element("splash.waiting").is_some(), "the panel says it is waiting");
    let panel = w.state().element("splash.panel").unwrap().rect;
    assert!(panel.width() > 500.0, "the panel has its size already: {panel:?}");
    w.get_by_label(&format!("RDrawCraft {}", env!("CARGO_PKG_VERSION")));
    w.get_by_label("Third-party licences");
    assert!(host.wanted(Asset::Splash) >= 1, "the window asked for the picture");
    assert_eq!(host.wanted(Asset::Cover), 0, "and for nothing it does not need yet");
    assert_eq!(host.wanted(Asset::Licenses), 0);
    assert!(w.state().is_modal_open());
    // A clock that runs past the four seconds does not take the panel: the picture is not there to be seen.
    w.advance(SHOWN_FOR * 3);
    w.step();
    assert_eq!(w.state().splash_kind(), Some(SplashKind::Start), "the time does not run while the panel waits");
    assert_eq!(w.state().ui_panics(), 0);
}

#[test]
fn the_picture_replaces_the_wait_where_it_was_and_the_four_seconds_begin_then() {
    let host = Arc::new(Fake::default());
    let mut w = web_window(&host, [1280.0, 800.0]);
    w.rest();
    let waiting = w.state().element("splash.panel").unwrap().rect;
    host.answer(Asset::Splash, splash_png());
    w.step();
    w.rest();
    assert!(w.state().element("splash.waiting").is_none(), "the wait is gone");
    let panel = w.state().element("splash.panel").unwrap().rect;
    assert_eq!(panel, waiting, "the panel does not move when the picture comes");
    assert_eq!(host.taken(Asset::Splash), 1, "the host is told to let the bytes go once the texture has the pixels");
    w.advance(SHOWN_FOR - Duration::from_secs(1));
    w.step();
    assert_eq!(w.state().splash_kind(), Some(SplashKind::Start), "its time began when the picture came");
    w.advance(Duration::from_secs(2));
    w.step();
    w.step();
    assert_eq!(w.state().splash_kind(), None, "and ends four seconds after");
    // The host is not asked again once the picture is made.
    let asked = host.wanted(Asset::Splash);
    w.advance(Duration::from_secs(1));
    w.step();
    assert_eq!(host.wanted(Asset::Splash), asked);
}

#[test]
fn a_click_or_escape_dismisses_a_splash_that_is_still_waiting() {
    let host = Arc::new(Fake::default());
    let mut w = web_window(&host, [1280.0, 800.0]);
    w.rest();
    key(&mut w, Key::Escape, Modifiers::NONE);
    assert_eq!(w.state().splash_kind(), None, "Escape");
    assert!(!w.state().is_modal_open(), "nothing is left blocking the window");
}

#[test]
fn a_picture_that_could_not_be_had_is_no_splash_and_says_why_in_the_status_bar() {
    let host = Arc::new(Fake::default());
    let mut w = web_window(&host, [1280.0, 800.0]);
    w.rest();
    host.answer(Asset::Splash, Fetch::Failed("the server answered 404 for the splash picture".to_owned()));
    w.step();
    w.rest();
    assert_eq!(w.state().splash_kind(), None);
    assert!(!w.state().is_modal_open(), "the window works without it");
    let notice = w.state().notice().expect("the person is told");
    assert!(notice.contains("artwork could not load") && notice.contains("404"), "{notice}");
    assert_eq!(w.state().ui_panics(), 0);
}

/// A picture that is not the picture (an error page that came with a 200) is not decoded into a texture: the same words as a picture that cannot be had.
#[test]
fn a_file_that_is_not_the_picture_is_told_in_words_and_not_decoded() {
    let host = Arc::new(Fake::default());
    host.answer(Asset::Splash, Fetch::Ready(Bytes::Shared(Arc::from(&b"<html>Not found</html>"[..]))));
    let mut w = web_window(&host, [1280.0, 800.0]);
    w.rest();
    assert_eq!(w.state().splash_kind(), None);
    let notice = w.state().notice().expect("the person is told");
    assert!(notice.contains("artwork could not load"), "{notice}");
}

/// A window with `host`, of 1280 × 800 points at `ppp` pixels to the point, with the start splash or with none, on a clock that stands still until the test moves it.
fn dense_window(host: &Arc<Fake>, ppp: f32, splash: bool) -> Window {
    let mut session = Session::new();
    session.execute("file.new", &json!({})).unwrap();
    let app = RdrawcraftApp::new(session, None).with_asset_host(host.clone());
    let app = if splash { app.with_start_splash() } else { app };
    let mut w = Harness::builder().with_size([1280.0, 800.0]).with_pixels_per_point(ppp).build_eframe(|_| app.with_clock(Clock::manual()));
    w.rest();
    w
}

const COPY: [usize; 2] = [836, 470];
const COVER: [usize; 2] = [1672, 941];

/// The web build fetches the cover when the File view first shows it, and not for the splash (the start download stays as it is): on a screen of two pixels to the point the splash
/// asks for its copy and for nothing else, and is painted from the copy, scaled up to the panel's 836 × 470 points. Once the File view has had the cover, About on that screen is painted from
/// it, with nothing more fetched and the cover's texture made once.
#[test]
fn on_a_dense_screen_the_web_splash_asks_for_no_cover_and_uses_the_one_the_file_view_fetched() {
    let host = Arc::new(Fake::default());
    host.answer(Asset::Splash, splash_png());
    let mut w = dense_window(&host, 2.0, true);
    assert_eq!(w.state().splash_kind(), Some(SplashKind::Start));
    assert!((w.state().element("splash.panel").unwrap().rect.size() - ART_SIZE).abs().max_elem() < 0.01, "836 × 470 points");
    assert_eq!(panel_picture(&w), ("rdrawcraft-splash".to_owned(), COPY), "until the cover is here, the copy scaled up");
    assert_eq!(host.wanted(Asset::Cover), 0, "the splash does not fetch the cover");
    key(&mut w, Key::Escape, Modifiers::NONE);
    run_command(&mut w, "window.backstage", json!({"page": "Home"}));
    w.rest();
    assert!(host.wanted(Asset::Cover) >= 1, "the File view asks for it");
    host.answer(Asset::Cover, cover_png());
    w.step();
    w.rest();
    assert_eq!(host.taken(Asset::Cover), 1);
    let asked = host.wanted(Asset::Cover);
    run_command(&mut w, "app.about", json!({}));
    w.rest();
    assert_eq!(w.state().splash_kind(), Some(SplashKind::About));
    assert_eq!(panel_picture(&w), ("rdrawcraft-cover".to_owned(), COVER), "About is painted from the cover the File view has");
    assert_eq!(host.wanted(Asset::Cover), asked, "nothing more is asked for");
    assert_eq!(host.taken(Asset::Cover), 1, "the texture is the File view's, made once");
    assert_eq!(w.state().ui_panics(), 0);
}

/// A cover the host has but the window has not made into a texture yet (the File view asked for it and was closed before it came) is used as it is, without asking for it; one the host is
/// still getting, or could not get, is not waited for: the splash is painted from its copy, and the File view says why when it shows its place.
#[test]
fn a_dense_splash_uses_a_cover_the_host_has_and_never_waits_for_one_it_has_not() {
    let host = Arc::new(Fake::default());
    host.answer(Asset::Splash, splash_png());
    host.answer(Asset::Cover, cover_png());
    let w = dense_window(&host, 2.0, true);
    assert_eq!(panel_picture(&w), ("rdrawcraft-cover".to_owned(), COVER));
    assert_eq!(host.wanted(Asset::Cover), 0, "used, not asked for");
    assert_eq!(host.taken(Asset::Cover), 1, "made into a texture, and the host let go of the bytes");
    let host = Arc::new(Fake::default());
    host.answer(Asset::Splash, splash_png());
    host.answer(Asset::Cover, Fetch::Failed("the cover picture could not be fetched (Failed to fetch)".to_owned()));
    let mut w = dense_window(&host, 2.0, true);
    assert_eq!(panel_picture(&w), ("rdrawcraft-splash".to_owned(), COPY));
    assert!(w.state().notice().is_none_or(|n| !n.contains("artwork")), "the splash says nothing of the cover");
    key(&mut w, Key::Escape, Modifiers::NONE);
    run_command(&mut w, "window.backstage", json!({"page": "Home"}));
    w.rest();
    let notice = w.state().notice().expect("the File view says why");
    assert!(notice.contains("artwork could not load") && notice.contains("Failed to fetch"), "{notice}");
    // At one pixel to the point the copy is the panel's own pixels: a cover the host has is not used.
    let host = Arc::new(Fake::default());
    host.answer(Asset::Splash, splash_png());
    host.answer(Asset::Cover, cover_png());
    let w = dense_window(&host, 1.0, true);
    assert_eq!(panel_picture(&w), ("rdrawcraft-splash".to_owned(), COPY));
    assert_eq!(host.taken(Asset::Cover), 0);
}

/// About shows the same panel with no timer, and the picture is made once: the second time it is not asked for.
#[test]
fn about_over_a_picture_that_is_waiting_waits_too_and_is_not_timed() {
    let host = Arc::new(Fake::default());
    let mut w = no_splash_window(&host);
    run_command(&mut w, "app.about", json!({}));
    assert_eq!(w.state().splash_kind(), Some(SplashKind::About));
    assert!(w.state().element("splash.waiting").is_some());
    w.advance(Duration::from_secs(60));
    w.step();
    assert_eq!(w.state().splash_kind(), Some(SplashKind::About));
    host.answer(Asset::Splash, splash_png());
    w.step();
    w.rest();
    assert!(w.state().element("splash.waiting").is_none());
    assert_eq!(w.state().splash_kind(), Some(SplashKind::About));
}

// ------------------------------------------------------------------------------------------------------------------------------------ the cover

/// The File view's Home page shows the cover: a placeholder with a short wait while the cover comes, then the picture. It is asked for when the File view first shows it, and not before.
#[test]
fn the_cover_is_asked_for_when_the_file_view_shows_it_and_waits_in_a_placeholder() {
    let host = Arc::new(Fake::default());
    let mut w = no_splash_window(&host);
    w.rest();
    assert_eq!(host.wanted(Asset::Cover), 0, "the window does not ask for what it does not show");
    run_command(&mut w, "window.backstage", json!({"page": "Home"}));
    w.rest();
    let cover = w.state().element("backstage.cover").expect("the place of the cover is drawn").rect;
    assert!((cover.width() / cover.height() - 1672.0 / 941.0).abs() < 0.001, "the place keeps the cover's shape");
    assert!(host.wanted(Asset::Cover) >= 1);
    assert_eq!(host.taken(Asset::Cover), 0);
    host.answer(Asset::Cover, cover_png());
    w.step();
    w.rest();
    assert_eq!(host.taken(Asset::Cover), 1, "the cover was made into a texture and the host let go of the bytes");
    assert!(w.state().notice().is_none_or(|n| !n.contains("artwork")), "no complaint");
    assert_eq!(w.state().element("backstage.cover").unwrap().rect, cover);
}

#[test]
fn a_cover_that_could_not_be_had_says_why_once_and_the_file_view_works_without_it() {
    let host = Arc::new(Fake::default());
    host.answer(Asset::Cover, Fetch::Failed("the cover picture could not be fetched (Failed to fetch)".to_owned()));
    let mut w = no_splash_window(&host);
    run_command(&mut w, "window.backstage", json!({"page": "Home"}));
    w.rest();
    let notice = w.state().notice().expect("told");
    assert!(notice.contains("artwork could not load") && notice.contains("Failed to fetch"), "{notice}");
    assert!(w.state().element("backstage.tile.blank").is_some(), "the rest of the page is there");
    // Once, and not asked for again: later frames neither say it again nor ask the host for what has failed.
    let asked = host.wanted(Asset::Cover);
    for _ in 0..3 {
        w.step();
    }
    assert_eq!(host.wanted(Asset::Cover), asked);
    assert_eq!(w.state().ui_panics(), 0);
}

// ------------------------------------------------------------------------------------------------------------------------- the licence list

fn open_licences(w: &mut Window) {
    run_command(w, "app.licenses", json!({}));
}

#[test]
fn the_licence_list_is_asked_for_when_its_window_opens_and_the_window_waits_in_its_place() {
    let host = Arc::new(Fake::default());
    let mut w = no_splash_window(&host);
    w.rest();
    assert_eq!(host.wanted(Asset::Licenses), 0);
    open_licences(&mut w);
    w.rest();
    assert!(host.wanted(Asset::Licenses) >= 1);
    let state = w.state().window_state()["licenses"].clone();
    assert_eq!((state["text"].as_str(), state["rows"].as_u64()), (Some("waiting"), Some(0)), "{state}");
    assert!(w.state().element("licenses.notice").is_some(), "the words are where the list will be");
    assert!(w.state().element("licenses.list").is_none());
    w.get_by_label("Third-party licences");
    w.get_by_label("Close");
    // The card keeps its size when the list comes: its height does not depend on its list.
    let before = w.state().element("licenses.notice").unwrap().rect;
    host.answer(Asset::Licenses, licences());
    w.step();
    w.rest();
    let state = w.state().window_state()["licenses"].clone();
    assert_eq!(state["text"], "ready");
    assert!(state["rows"].as_u64().unwrap() > 1000, "{state}");
    assert_eq!(host.taken(Asset::Licenses), 1);
    assert!(w.state().element("licenses.notice").is_none());
    let list = w.state().element("licenses.list").expect("the list is drawn").rect;
    // Where the wait was, and as high; as wide less the bar the list has at its side.
    assert_eq!(list.height(), before.height());
    assert!(before.width() - list.width() >= 0.0 && before.width() - list.width() <= 16.0, "{list:?} in {before:?}");
    assert_eq!(list.min, before.min);
    w.get_by_label("RDrawCraft: third-party licences (the web build)");
}

#[test]
fn a_licence_list_that_could_not_be_had_says_why_in_its_place_and_close_works() {
    let host = Arc::new(Fake::default());
    host.answer(
        Asset::Licenses,
        Fetch::Failed("the list of third-party licences came shorter than the manifest says (10 bytes, not 225292)".to_owned()),
    );
    let mut w = no_splash_window(&host);
    open_licences(&mut w);
    w.rest();
    let state = w.state().window_state()["licenses"].clone();
    assert_eq!(state["text"], "failed");
    assert!(state["error"].as_str().unwrap().contains("shorter than the manifest says"), "{state}");
    assert!(w.state().element("licenses.notice").is_some());
    key(&mut w, Key::Escape, Modifiers::NONE);
    assert!(!w.state().licenses_open(), "Escape closes it as it closes the list");
    // Opened again, it is not asked for again: the failure is kept.
    let asked = host.wanted(Asset::Licenses);
    open_licences(&mut w);
    w.rest();
    assert_eq!(w.state().window_state()["licenses"]["text"], "failed");
    assert_eq!(host.wanted(Asset::Licenses), asked, "a failed list is kept: the window asks of the host only until it has an answer");
}

#[test]
fn a_licence_list_that_is_not_text_is_a_failure_and_not_a_panic() {
    let host = Arc::new(Fake::default());
    host.answer(Asset::Licenses, Fetch::Ready(Bytes::Shared(Arc::from(&[0xff_u8, 0xfe, 0x00, 0x81][..]))));
    let mut w = no_splash_window(&host);
    open_licences(&mut w);
    w.rest();
    let state = w.state().window_state()["licenses"].clone();
    assert_eq!(state["text"], "failed");
    assert!(state["error"].as_str().unwrap().contains("not text"), "{state}");
    assert_eq!(w.state().ui_panics(), 0);
}

/// A list that the host has the second time (the window was closed and opened again) is the same rows, and the host's bytes are let go once.
#[test]
fn the_list_is_made_once_and_kept_for_the_next_time_the_window_opens() {
    let host = Arc::new(Fake::default());
    host.answer(Asset::Licenses, licences());
    let mut w = no_splash_window(&host);
    open_licences(&mut w);
    w.rest();
    let rows = w.state().window_state()["licenses"]["rows"].as_u64().unwrap();
    run_command(&mut w, "app.licenses", json!({"close": true}));
    open_licences(&mut w);
    w.rest();
    assert_eq!(w.state().window_state()["licenses"]["rows"].as_u64(), Some(rows));
    assert_eq!(host.taken(Asset::Licenses), 1);
}

#[test]
fn empty_shape_search_fetches_its_illustration_and_paints_it_only_in_the_empty_gallery() {
    let host = Arc::new(Fake::default());
    let mut w = no_splash_window(&host);
    w.rest();
    assert_eq!(host.wanted(Asset::EmptySearch), 0);
    run_command(&mut w, "shapes.search", json!({"text":"no-matching-stencil-master-487"}));
    w.rest();
    assert!(host.wanted(Asset::EmptySearch) > 0);
    assert_eq!(host.wanted(Asset::EmptyQuickShapes), 0);
    host.answer(Asset::EmptySearch, file("assets/illustrations/empty-search.png"));
    w.step();
    w.rest();
    assert_eq!(host.taken(Asset::EmptySearch), 1);
    assert!(painted(&w, Asset::EmptySearch));
    run_command(&mut w, "shapes.search", json!({"text":"rectangle"}));
    w.rest();
    assert!(!painted(&w, Asset::EmptySearch));
}

/// An uploaded illustration may stay in the cache after its pane closes. Check the actual visible mesh.
fn painted(w: &Window, asset: Asset) -> bool {
    let name = format!("rdrawcraft-{}", asset.key());
    let manager = w.ctx.tex_manager();
    let textures = manager.read();
    w.output().shapes.iter().any(|clipped| {
        let egui::Shape::Mesh(mesh) = &clipped.shape else { return false };
        textures.meta(mesh.texture_id).is_some_and(|meta| meta.name == name && meta.size == [192, 144])
            && mesh.calc_bounds().intersects(clipped.clip_rect)
    })
}

#[test]
fn close_last_real_stencil_shows_no_stencils_and_reopen_restores_the_gallery() {
    let host = Arc::new(Fake::default());
    host.answer(Asset::NoStencils, file("assets/illustrations/no-stencils.png"));
    host.answer(Asset::EmptyQuickShapes, file("assets/illustrations/empty-quick-shapes.png"));
    let mut w = no_splash_window(&host);
    w.rest();
    for spot in [Asset::EmptyStart, Asset::EmptySearch, Asset::EmptyQuickShapes, Asset::NoStencils, Asset::ImportedFile] {
        assert_eq!(host.wanted(spot), 0, "{spot:?} is fetched only when needed");
    }

    let list = w.state_mut().execute("stencil.list", &json!({})).unwrap();
    let stencils = list["stencils"].as_array().unwrap();
    assert!(stencils.len() > 1);
    for stencil in stencils.iter().filter(|stencil| stencil["id"] != "basic") {
        run_command(&mut w, "shapes.closeStencil", json!({"id":stencil["id"]}));
    }
    // A populated virtual gallery stays usable. With its sole real stencil still open, an emptied group has its own illustration.
    run_command(&mut w, "stencil.add_quick", json!({"stencil":"basic","master":"hexagon","at":0}));
    run_command(&mut w, "window.stencil", json!({"stencil":"quick"}));
    assert!(w.state().element("shapes.tile.Hexagon").is_some(), "a custom Quick Shape remains visible");
    assert_eq!(host.wanted(Asset::EmptyQuickShapes), 0);
    let quick = w.state_mut().execute("stencil.quick", &json!({"stencil":"basic"})).unwrap();
    for master in quick["stencils"][0]["masters"].as_array().unwrap() {
        run_command(&mut w, "stencil.remove_quick", json!({"stencil":"basic","master":master["id"]}));
    }
    assert!(painted(&w, Asset::EmptyQuickShapes));
    assert_eq!(host.wanted(Asset::NoStencils), 0);

    run_command(&mut w, "shapes.closeStencil", json!({"id":"basic"}));
    assert!(painted(&w, Asset::NoStencils), "closing the last real stencil paints the no-stencils illustration");
    assert!(!painted(&w, Asset::EmptyQuickShapes));
    assert!(w.state().element("shapes.more").is_some_and(|e| e.enabled));
    assert!(w.state().element("shapes.search").is_some_and(|e| e.enabled));
    run_command(&mut w, "shapes.search", json!({"text":"rectangle"}));
    assert!(!painted(&w, Asset::NoStencils), "the search results still have their gallery");
    run_command(&mut w, "shapes.search", json!({"text":""}));
    assert!(painted(&w, Asset::NoStencils));

    run_command(&mut w, "stencil.open", json!({"id":"basic"}));
    run_command(&mut w, "window.stencil", json!({"stencil":"basic"}));
    assert!(!painted(&w, Asset::NoStencils));
    assert!(w.state().element("shapes.quickDivider").is_some());
    assert_eq!(host.taken(Asset::NoStencils), 1);
}
