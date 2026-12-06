//! The web app on the website: the files that have to agree for `cargo xtask site --web` and the release workflow to build and serve it. Nothing
//! here builds the app; these are the numbers and names that two files each hold, read from both.

fn read(rel: &str) -> String {
    std::fs::read_to_string(xtask::root().join(rel)).unwrap_or_else(|e| panic!("{rel}: {e}"))
}

/// The value of `NAME: value` in the `env:` lines of the release workflow's job (the first such line).
fn workflow_value(workflow: &str, name: &str) -> String {
    let prefix = format!("{name}: ");
    let line = workflow.lines().map(str::trim).find(|l| l.starts_with(&prefix)).unwrap_or_else(|| panic!("release.yml has no `{name}:` line"));
    line[prefix.len()..].trim().to_owned()
}

fn lock_version(package: &str) -> String {
    let lock: toml::Table = read("Cargo.lock").parse().unwrap();
    let versions: Vec<&str> = lock["package"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|p| p.get("name").and_then(|n| n.as_str()) == Some(package))
        .filter_map(|p| p.get("version").and_then(|v| v.as_str()))
        .collect();
    assert_eq!(versions.len(), 1, "{package} is in Cargo.lock at {versions:?}");
    versions[0].to_owned()
}

/// Trunk uses a `wasm-bindgen` program only at the version of the `wasm-bindgen` crate the lock holds (the two must match or the glue and the module disagree),
/// and the release workflow installs one by version and checksum. A change to the lock moves the version here, and the checksum with it.
#[test]
fn the_release_workflow_installs_the_wasm_bindgen_the_lock_holds() {
    let workflow = read(".github/workflows/release.yml");
    assert_eq!(workflow_value(&workflow, "WASM_BINDGEN_VERSION"), lock_version("wasm-bindgen"), "move the version and WASM_BINDGEN_SHA256 together");
    for name in ["TRUNK_SHA256", "WASM_BINDGEN_SHA256", "BINARYEN_SHA256"] {
        let sum = workflow_value(&workflow, name);
        assert!(sum.len() == 64 && sum.bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()), "{name} is `{sum}`");
    }
}

/// `wasm-opt` is binaryen's, and Trunk uses one on the PATH only at exactly the version `Trunk.toml` names: the workflow installs that version.
#[test]
fn the_release_workflow_installs_the_binaryen_that_trunk_toml_names() {
    let workflow = read(".github/workflows/release.yml");
    let trunk: toml::Table = read("apps/rdrawcraft-web/Trunk.toml").parse().unwrap();
    assert_eq!(trunk["tools"]["wasm_opt"].as_str(), Some(workflow_value(&workflow, "BINARYEN_VERSION").as_str()));
    // And the version of trunk, which the page's `data-` attributes and `[tools]` table are written for.
    assert_eq!(workflow_value(&workflow, "TRUNK_VERSION"), "0.22.2");
}

/// The release workflow makes the two sites with the command and keeps each as an artifact; the steps that deploy them are `pages_deploy.rs`'s.
#[test]
fn the_release_workflow_has_a_site_job_that_makes_the_two_sites_and_keeps_each_as_an_artifact() {
    let workflow = read(".github/workflows/release.yml");
    for needed in [
        "cargo xtask site --web --out site-dist --app-out app-dist",
        "actions/upload-artifact@",
        "path: site-dist",
        "path: app-dist",
        "wasm32-unknown-unknown",
    ] {
        assert!(workflow.contains(needed), "release.yml does not say `{needed}`");
    }
    // Every action is pinned by a full commit SHA.
    for line in workflow.lines().filter(|l| l.trim_start().starts_with("uses:") || l.trim_start().starts_with("- uses:")) {
        let pinned = line.split('@').nth(1).is_some_and(|r| r.split_whitespace().next().is_some_and(|sha| sha.len() == 40));
        assert!(pinned, "an action that is not pinned by a commit: {line}");
    }
}

/// The two sites have a `_headers` each: the pages' is strict, with nothing of the app's, and the app's is the app's own policy for every path.
#[test]
fn the_pages_and_the_app_have_a_headers_file_each_and_only_the_apps_has_the_wasm_policy() {
    let pages = read("site/_headers");
    let pages_rules: String = pages.lines().filter(|l| !l.trim_start().starts_with('#')).collect::<Vec<_>>().join("\n");
    // The lines that are not comments: the comment above the rules names the keywords it explains.
    assert!(!pages_rules.contains("wasm-unsafe-eval") && !pages_rules.contains("unsafe-inline"), "the pages' policy is as strict as it was");
    assert!(pages_rules.contains("script-src 'self';") && pages_rules.contains("connect-src 'self' https://api.github.com;"), "{pages_rules}");
    assert!(!pages_rules.contains("/app"), "the pages' file has no rule for the app: it is a site of its own\n{pages_rules}");
    assert!(!pages_rules.contains("! Content-Security-Policy"), "no policy of the pages is taken away");
    let app = read("apps/rdrawcraft-web/_headers");
    let app_rules: String = app.lines().filter(|l| !l.trim_start().starts_with('#')).collect::<Vec<_>>().join("\n");
    assert!(app_rules.starts_with("/*\n  Content-Security-Policy:"), "the app's policy is for every path of its site: {app_rules}");
    assert!(app_rules.contains("script-src 'self' 'wasm-unsafe-eval'") && app_rules.contains("connect-src 'self'"), "{app_rules}");
    assert!(!app_rules.to_ascii_lowercase().contains("cross-origin"), "the app uses no threads and no shared memory");
    assert!(!app_rules.contains("! "), "nothing of the pages' policy is there to take away");
    for route in ["/parts/*", "/assets/*", "/rdrawcraft-web-*.js", "/page-*.css", "/rdrawcraft-icon-256-*.png"] {
        assert!(app_rules.contains(&format!("\n{route}\n  Cache-Control: public, max-age=31536000, immutable")), "{route}");
    }
    // The pages' own settings: the two addresses are two sites.
    let settings: serde_json::Value = serde_json::from_str(&read("site/site.json")).unwrap();
    assert_eq!(settings["domain"], "https://diacraft.dev");
    assert_eq!(settings["app_url"], "https://diacraft.app");
}

/// The wasm lock-step: the web profile of the workspace is the one the page asks trunk for, and it is built for size.
#[test]
fn the_page_asks_trunk_for_the_size_profile_the_workspace_defines() {
    let manifest: toml::Table = read("Cargo.toml").parse().unwrap();
    let profile = manifest["profile"]["web"].as_table().expect("[profile.web]");
    assert_eq!(profile["inherits"].as_str(), Some("release"));
    assert_eq!(profile["opt-level"].as_str(), Some("z"));
    assert_eq!(profile["lto"].as_str(), Some("fat"));
    let page = read("apps/rdrawcraft-web/index.html");
    assert!(
        page.contains("data-cargo-profile-release=\"web\"") && page.contains("data-wasm-opt=\"z\""),
        "index.html does not ask for the web profile and wasm-opt -Oz"
    );
    // The desktop programs' own release profile is not the web's.
    assert_eq!(manifest["profile"]["release"]["lto"].as_str(), Some("thin"));
}

/// The anchors of a page as (the start tag, the text up to the closing tag), in order.
fn anchors(html: &str) -> Vec<(String, String)> {
    html.split("<a ")
        .skip(1)
        .filter_map(|piece| {
            let (tag, rest) = piece.split_once('>')?;
            let (text, _) = rest.split_once("</a>")?;
            Some((tag.to_owned(), text.to_owned()))
        })
        .collect()
}

/// The `href` of an anchor's start tag.
fn href(tag: &str) -> &str {
    let start = tag.find("href=\"").map_or(tag.len(), |i| i + 6);
    tag.get(start..).and_then(|rest| rest.split('"').next()).unwrap_or("")
}

/// Every page that has "Open RDrawCraft in your browser" (owner, 2026-11-23: "when I click it on the home page I want to get to the app immediately") links the app itself, at the address
/// of the site of its own (`app_url` of `site.json`: `https://diacraft.app/`), with the mark `data-app` that makes `cargo xtask site --write` keep it there, and never the page about
/// it; the page with the details, `/browser.html`, is linked from the home page's Features section and from every page's footer; and a label that says "Open RDrawCraft in your browser" is
/// on a link to the app.
#[test]
fn open_rdrawcraft_in_your_browser_goes_straight_to_the_app_and_the_details_page_is_linked_from_the_features_and_the_footer() {
    let pages = [
        "index.html",
        "browser.html",
        "privacy.html",
        "changelog.html",
        "features.html",
        "feature-comparison.html",
        "404.html",
        "vsdx-editor.html",
        "flowcharts.html",
        "org-charts.html",
        "architecture-diagrams.html",
        "guides/index.html",
        "guides/agents.html",
        "guides/command-line.html",
        "guides/file-formats.html",
        "guides/getting-started.html",
        "guides/native-format.html",
    ];
    let settings: serde_json::Value = serde_json::from_str(&read("site/site.json")).unwrap();
    let app = format!("{}/", settings["app_url"].as_str().unwrap().trim_end_matches('/'));
    for page in pages {
        let html = read(&format!("site/{page}"));
        for (tag, text) in anchors(&html) {
            if text.contains("Open RDrawCraft in your browser") || tag.contains("aria-label=\"Open RDrawCraft in your browser\"") {
                assert_eq!(href(&tag), app, "{page}: a link that says Open RDrawCraft in your browser goes to {}", href(&tag));
                assert!(tag.starts_with("data-app=\"\" href=\""), "{page}: the link to the app is marked data-app, and href follows it: {tag}");
            }
            // No link to the app is without the mark, and none goes to a folder of the pages: the app is a site of its own.
            assert!(!href(&tag).starts_with(&app) || tag.starts_with("data-app=\"\" "), "{page}: a link to the app without data-app: {tag}");
            assert!(!href(&tag).starts_with("/app"), "{page}: a link to a folder of the pages that is no more: {tag}");
        }
        // The footer's link to the details stays on every page.
        let footer = html.split("<footer").nth(1).unwrap_or_else(|| panic!("{page} has no footer"));
        assert!(
            anchors(footer).iter().any(|(tag, text)| href(tag) == "/browser.html" && text == "In your browser"),
            "{page}: the footer does not link the browser page as In your browser"
        );
    }
    let home = read("site/index.html");
    let open: Vec<String> = anchors(&home)
        .into_iter()
        .filter(|(_, text)| text.contains("Open RDrawCraft in your browser"))
        .map(|(tag, _)| href(&tag).to_owned())
        .collect();
    assert_eq!(
        open,
        [app.as_str(), app.as_str(), app.as_str()],
        "the hero link, the card's button and the answer of the question about trying it each go to the app"
    );
    assert!(home.matches("Open RDrawCraft in your browser").count() >= 3, "the hero link, the card's heading label and its button");
    // The Features section links the page with the details, and the page is the only thing that does so besides the footer, the answer's pointer and that section.
    let features =
        home.split("id=\"features\"").nth(1).and_then(|rest| rest.split("</section>").next()).expect("the home page has a Features section");
    assert!(anchors(features).iter().any(|(tag, _)| href(tag) == "/browser.html"), "the Features section does not link /browser.html");
    let page = read("site/browser.html");
    assert!(page.contains(&format!("href=\"{app}\"")) && page.contains("Open RDrawCraft in your browser"));
    // The address in the picture of the browser's window is the app's own host, which `--write` keeps.
    assert!(page.contains("data-app-host=\"\">diacraft.app</div>"), "the frame's address is the app's host");
    // What the web build lacks is said in plain words.
    for word in [
        "Files.",
        "Export and print",
        "Fonts",
        "Automation",
        "WebGL 2",
        "makes no network request",
        "THIRD-PARTY-LICENSES-WEB.txt",
        "drop a file on the page",
        "Twenty thousand shapes",
        "In a window of its own",
        "Open in its own window",
        "Add to Dock",
        "Firefox has no windows of their own for web apps on Linux or macOS",
        "Full Screen",
    ] {
        assert!(page.contains(word), "browser.html does not say `{word}`");
    }
    // The pages about the privacy and the changes do not link the app.
    for rel in ["site/privacy.html", "site/changelog.html"] {
        assert!(!read(rel).contains("data-app"), "{rel} links the app directly");
    }
    assert!(read("site/privacy.html").contains("When you use RDrawCraft in your browser"));
}

/// The owner's request (2026-11-25): the trademark paragraph of the footer runs the full width of the rule above it, on every page that has the footer, and not in a narrow column. Its small type
/// and its colour stay. The width came from a right padding of `calc(100% - 90ch)`; nothing may hold the paragraph to a measure again.
#[test]
fn the_footers_trademark_paragraph_runs_the_full_width_of_the_rule_above_it_on_every_page() {
    let css = read("site/styles.css");
    let rule = css.lines().find(|l| l.starts_with(".foot-inner .legal {")).expect("the footer paragraph has a rule");
    for held in ["max-width", "ch)", "ch;", "measure", "calc("] {
        assert!(!rule.contains(held), "the paragraph is held to a width by `{held}`: {rule}");
    }
    assert!(rule.contains("grid-column: 1 / -1") && rule.contains("border-top"), "it spans the footer's grid under the rule: {rule}");
    assert!(rule.contains("font-size: .8rem") && rule.contains("color: var(--ink-muted)"), "the type and the colour stay: {rule}");
    // No other rule narrows it, and every page has the one paragraph, in the footer.
    assert!(!css.lines().any(|l| l.contains(".legal") && !l.starts_with(".foot-inner .legal {")), "no other rule for the paragraph");
    let mut pages = vec!["site/index.html".to_owned(), "site/404.html".to_owned()];
    for dir in ["site", "site/guides"] {
        for entry in std::fs::read_dir(xtask::root().join(dir)).unwrap() {
            let name = entry.unwrap().file_name().into_string().unwrap();
            if name.ends_with(".html") {
                pages.push(format!("{dir}/{name}"));
            }
        }
    }
    pages.sort();
    pages.dedup();
    assert_eq!(pages.len(), 17, "the pages, the guides, their index and 404: {pages:?}");
    for page in &pages {
        let text = read(page);
        assert_eq!(text.matches("<p class=\"legal\">").count(), 1, "{page}");
        let (_, footer) = text.split_once("<footer").unwrap_or_else(|| panic!("{page} has a footer"));
        assert!(footer.contains("<p class=\"legal\">"), "{page}: the paragraph is in the footer");
    }
}

/// The owner's ruling (2026-11-25): the official MCP Registry proves that the owner of `diacraft.app` publishes the server `app.rdrawcraft/rdrawcraft` by fetching
/// `https://diacraft.app/.well-known/mcp-registry-auth`, and the web app answers every path that has no file with its page (a `200` of HTML, which the registry refuses). So the app's site
/// has the file: the record (the public key only) is in the repository, `cargo xtask site --web` puts it at that path (the unit tests of `site/app.rs` build it and check it), the headers
/// serve it as text, and both workflows that send the app's folder keep what is hidden in it (`.well-known` starts with a dot).
#[test]
fn the_app_serves_the_registrys_proof_of_the_domain_as_text_from_a_file_of_the_repository() {
    let record = read("apps/rdrawcraft-web/mcp-registry-auth");
    assert_eq!(record.lines().count(), 1, "one record: {record:?}");
    let key = record.strip_prefix("v=MCPv1; k=ed25519; p=").and_then(|rest| rest.strip_suffix("=\n")).unwrap_or_else(|| panic!("{record:?}"));
    assert_eq!(key.len(), 43, "a 32-byte key is 44 characters of base64, the last of them `=`");
    assert!(key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'+' || b == b'/'), "{key}");
    let headers = read("apps/rdrawcraft-web/_headers");
    assert!(headers.contains("\n/.well-known/mcp-registry-auth\n  Content-Type: text/plain; charset=utf-8\n"), "the proof is sent as text");
    // The server's name in the registry is the reverse of the domain the proof is on.
    let domain: serde_json::Value = serde_json::from_str(&read("site/site.json")).unwrap();
    assert_eq!(domain["app_url"], "https://diacraft.app");
    assert!(xtask::mcp::REGISTRY_NAME.starts_with("app.rdrawcraft/"));
    // The artifact of the app's folder keeps the files whose names start with a dot, in the release workflow and in the workflow that deploys by hand: the action leaves them out otherwise.
    for workflow in [".github/workflows/release.yml", ".github/workflows/deploy-site.yml"] {
        let text = read(workflow);
        let step = text.split("Keep the web app as an artifact").nth(1).unwrap_or_else(|| panic!("{workflow}: no step that keeps the app"));
        let step = step.lines().take(9).collect::<Vec<_>>().join("\n");
        assert!(step.contains("path: app-dist") && step.contains("include-hidden-files: true"), "{workflow}: {step}");
    }
}

/// The private key of the registry's key pair is kept outside the repository (the owner's rule: only the public value is committed). No file of the tree holds a private key, and none is
/// named like one.
#[test]
fn no_file_of_the_tree_holds_a_private_key() {
    let root = xtask::root();
    let marker = format!("-----BEGIN {} KEY-----", "PRIVATE");
    let other_markers = [
        format!("-----BEGIN {} PRIVATE KEY-----", "RSA"),
        format!("-----BEGIN {} PRIVATE KEY-----", "OPENSSH"),
        format!("-----BEGIN {} PRIVATE KEY-----", "EC"),
    ];
    for file in xtask::repo_files(&root).unwrap() {
        assert!(!file.ends_with(".pem") && !file.ends_with(".key"), "{file} is named like a key");
        let path = root.join(&file);
        let meta = std::fs::metadata(&path).unwrap();
        if !meta.is_file() || meta.len() > 2 * 1024 * 1024 {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(&path) else { continue };
        assert!(!text.contains(&marker) && !other_markers.iter().any(|m| text.contains(m)), "{file} holds a private key");
    }
}

/// The page files of the website, as paths from the repository's root, sorted.
fn site_pages() -> Vec<String> {
    let mut pages = Vec::new();
    for dir in ["site", "site/guides"] {
        for entry in std::fs::read_dir(xtask::root().join(dir)).unwrap() {
            let name = entry.unwrap().file_name().into_string().unwrap();
            if name.ends_with(".html") {
                pages.push(format!("{dir}/{name}"));
            }
        }
    }
    pages.sort();
    pages
}

/// The owner's ruling (2026-11-26): the Features page (`/features`) describes every feature of the release, area by area. The masthead's Features goes to it on every page (its text and the
/// other items stay), the footer's Product column links it, the home page keeps its own short Features section, and the page itself links the guide of each area that has one.
#[test]
fn the_menus_features_goes_to_the_features_page_and_the_page_links_the_guides() {
    let pages = site_pages();
    assert!(pages.contains(&"site/features.html".to_owned()), "{pages:?}");
    for page in &pages {
        let html = read(page);
        let nav = html
            .split("aria-label=\"Main navigation\">")
            .nth(1)
            .and_then(|rest| rest.split("</nav>").next())
            .unwrap_or_else(|| panic!("{page}: no masthead menu"));
        let items: Vec<(String, String)> = anchors(nav).into_iter().map(|(tag, text)| (href(&tag).to_owned(), text)).collect();
        let texts: Vec<&str> = items.iter().map(|(_, text)| text.split(" <span").next().unwrap_or("")).collect();
        assert_eq!(texts, ["Features", "Guides", "Changelog", "Downloads"], "{page}: the menu's items and their text stay");
        assert_eq!(items[0].0, "/features.html", "{page}: the menu's Features goes to the Features page");
        assert_eq!(
            nav.contains("aria-current=\"page\" ") || nav.contains("aria-current=\"page\">"),
            *page == "site/features.html" || *page == "site/changelog.html",
            "{page}"
        );
        let footer = html.split("<footer").nth(1).unwrap_or_else(|| panic!("{page} has no footer"));
        let product = footer
            .split("<p class=\"label\">Product</p>")
            .nth(1)
            .and_then(|rest| rest.split("</div>").next())
            .unwrap_or_else(|| panic!("{page}: no Product column"));
        assert!(
            anchors(product).iter().any(|(tag, text)| href(tag) == "/features.html" && text == "Features"),
            "{page}: the footer's Product column links the Features page"
        );
        assert!(!html.contains("href=\"/#features\""), "{page}: a link to the home page's section where the page is meant");
    }
    // The home page keeps its own section.
    assert!(read("site/index.html").contains("id=\"features\""), "the home page's Features section stays");
    let features = read("site/features.html");
    assert!(features.contains("<a href=\"/features.html\" aria-current=\"page\">Features</a>"), "the page marks itself in the menu");
    for guide in ["getting-started", "file-formats", "native-format", "command-line", "agents"] {
        assert!(features.contains(&format!("href=\"/guides/{guide}.html\"")), "the Features page links the guide {guide}");
    }
    for other in ["/browser.html", "/privacy.html", "/flowcharts.html", "/org-charts.html"] {
        assert!(features.contains(&format!("href=\"{other}\"")), "the Features page links {other}");
    }
    // Only what ships: no list of what is to come and no section of limits (the owner, 2026-11-26).
    let lower = features.to_lowercase();
    for word in ["coming next", "coming soon", "roadmap", "id=\"limits\"", "not yet", "planned"] {
        assert!(!lower.contains(word), "the Features page says `{word}`");
    }
}

/// The owner's rulings (2026-11-26, 2026-11-29): the changelog's first section is the notes of the release of the workspace's version; every release is one flat section headed "New in
/// <version>" with its date under its heading, newest first, and 0.2.0 is one such section with a single link in "On this page", like the other releases; each release heading and its row in
/// "On this page" carry the two-digit number of the release's place (01 for the workspace's version), from the page's own section counters, which `.doc-changelog` leaves alone, while the
/// release's theme headings carry no number; and the page has no section of limits.
#[test]
fn the_changelog_starts_with_the_release_and_groups_the_overview_of_0_2_0() {
    let manifest: toml::Table = read("Cargo.toml").parse().unwrap();
    let version = manifest["workspace"]["package"]["version"].as_str().unwrap().to_owned();
    let page = read("site/changelog.html");
    assert!(
        page.contains("<div class=\"wrap doc doc-changelog\">"),
        "the changelog marks itself doc-changelog for its release dates and theme headings"
    );
    let first = page.split("<article class=\"prose\">").nth(1).and_then(|rest| rest.split('>').next()).unwrap().trim().to_owned();
    assert_eq!(first, format!("<section id=\"release-{}\"", version.replace('.', "-")), "the first section is the notes of {version}");
    assert!(page.contains(&format!("<h2>New in {version}</h2>")), "the notes of {version} are headed New in {version}");
    for gone in ["What is still limited", "id=\"limits\"", "href=\"#limits\""] {
        assert!(!page.contains(gone), "the changelog still has `{gone}`");
    }
    // In the text: 0.2.0 is one release section headed New in 0.2.0 with no nested <section> tags (no 05.01 / 05.02 numbered headers).
    let group = page.split("<section id=\"release-0-2-0\">").nth(1).expect("a section release-0-2-0");
    let body = group.split("</section>").next().unwrap();
    assert!(body.trim_start().starts_with("<h2>New in 0.2.0</h2>"), "0.2.0 is headed New in 0.2.0");
    assert!(!body.contains("<section"), "0.2.0 must not nest <section> tags under its release section");
    // In the list of sections: one flat <ol> with a single link per release, starting with the current release and ending with #release-0-2-0.
    let toc = page.split("<nav class=\"toc\"").nth(1).and_then(|rest| rest.split("</nav>").next()).unwrap();
    assert_eq!(toc.matches("<ol>").count(), 1, "the changelog TOC is a single flat list with no nested <ol>");
    let links: Vec<String> = anchors(toc).into_iter().map(|(tag, _)| href(&tag).to_owned()).collect();
    assert_eq!(
        links.first().map(String::as_str),
        Some(format!("#release-{}", version.replace('.', "-")).as_str()),
        "the list starts with the release"
    );
    assert_eq!(links.iter().filter(|l| l.as_str() == "#release-0-2-0").count(), 1, "0.2.0 has a single link in On this page");
    assert!(links.iter().all(|l| l.starts_with("#release-")), "every TOC link points to a release section: {links:?}");
    // Every section of the text is a release, none inside another, each headed New in <version> with its date under the heading; and the rows of On this page are those sections in the same
    // order, so the counters give a heading and its row the same number.
    let article = page.split("<article class=\"prose\">").nth(1).and_then(|rest| rest.split("</article>").next()).unwrap();
    // The version of a release is read from its heading, as written, and its anchor is made from it (never the other way, which would lose a hyphen of a pre-release).
    let chunks: Vec<&str> = article.split("</section>").collect();
    let mut releases = Vec::new();
    let mut versions = Vec::new();
    for chunk in &chunks[..chunks.len() - 1] {
        assert_eq!(chunk.matches("<section").count(), 1, "a release section holds no section of its own");
        let rest = chunk.split("<section id=\"").nth(1).expect("each section has an id");
        let (id, body) = rest.split_once("\">").unwrap();
        let body = body.trim_start();
        let shown = body.strip_prefix("<h2>New in ").and_then(|rest| rest.split_once("</h2>")).map(|(version, _)| version);
        let shown = shown.unwrap_or_else(|| panic!("section {id} is headed New in <version>"));
        assert_eq!(id, release_anchor(shown), "the anchor of the release headed New in {shown}");
        let after = body.split_once("</h2>").unwrap().1.trim_start();
        assert!(after.starts_with("<p class=\"release-date\"><time datetime=\""), "section {id} shows its date under its heading");
        releases.push(format!("#{id}"));
        versions.push(shown.to_owned());
    }
    assert!(!chunks[chunks.len() - 1].contains("<section"), "nothing after the last release is a section");
    assert_eq!(links, releases, "On this page lists the release sections, in their order");
    let numbered: Vec<String> = versions.iter().enumerate().map(|(at, shown)| format!("{:02} {shown}", at + 1)).collect();
    assert_eq!(numbered.first(), Some(&format!("01 {version}")), "the workspace's release is numbered 01: {numbered:?}");
    assert_eq!(numbered.last(), Some(&format!("{:02} 0.2.0", releases.len())), "0.2.0 is numbered last: {numbered:?}");
    // In the style: the page's counters number a section's heading and a row of the list, and no rule of the changelog takes the numbers away or numbers a theme heading.
    let css = read("site/styles.css");
    for rule in [
        ".prose { min-width: 0; font-size: 1.125rem; line-height: 1.68; counter-reset: sec; }",
        ".prose > section { counter-increment: sec; }",
        ".prose > section > h2::before { content: counter(sec, decimal-leading-zero);",
        ".toc ol { margin: .7rem 0 0; padding: 0; border-top: var(--stroke) solid var(--ink); list-style: none; counter-reset: toc; }",
        ".toc li { counter-increment: toc;",
        ".toc a { display: grid; grid-template-columns: 1.5rem minmax(0, 1fr) auto;",
        ".toc a::before { content: counter(toc, decimal-leading-zero);",
    ] {
        assert!(css.lines().any(|line| line.starts_with(rule)), "styles.css has no rule `{rule}`");
    }
    for line in css.lines().filter(|line| line.starts_with(".doc-changelog")) {
        for held in ["::before", "counter", "content:", "grid-template-columns"] {
            assert!(!line.contains(held), "a rule of the changelog changes the numbers with `{held}`: {line}");
        }
    }
    assert!(!css.lines().any(|line| line.contains("h3::before") && line.contains("counter(")), "a theme heading is numbered");
}

/// The owner's rulings of 2026-11-29: the website names draw.io as the fourth app. The home page says, in the owner's words, that RDrawCraft opens drawings from the reference
/// product, draw.io, LibreOffice Draw and RDrawCraft and saves editable files for all four; the picture of the flow takes `.vsdx`, `.drawio`, `.odg` and `.rdrawcraft` in, in that order, while its Save as
/// box shows the three types the Save dialog writes; the formats are "one drawing, four file types"; the editor's section shows the doubling of connection points, a RDrawCraft extra, with
/// its commands and keys; and no page says three files or lists LibreOffice Draw before draw.io (the order is the reference product, draw.io, LibreOffice Draw, RDrawCraft).
#[test]
fn the_home_page_names_the_four_apps_and_their_files_in_the_owners_order() {
    let home = read("site/index.html");
    // The product's name is put together from pieces, as the brands tests do, so that the line needs no entry in the export's allowlist.
    let product = ["Vis", "io"].concat();
    let line = format!(
        "Open drawings from {product}, draw.io, LibreOffice Draw and RDrawCraft. Convert and save editable files you can use in all four apps."
    );
    assert!(home.contains(&line), "the hero says the owner's line");
    let codes = |html: &str| -> Vec<String> {
        html.split("<code>").skip(1).filter_map(|piece| piece.split_once("</code>")).map(|(code, _)| code.to_owned()).collect()
    };
    let inputs = home.split("<ul class=\"flow-in\"").nth(1).and_then(|rest| rest.split("</ul>").next()).expect("the flow's inputs");
    assert_eq!(codes(inputs), [".vsdx", ".drawio", ".odg", ".rdrawcraft"], "the four inputs, in the owner's order");
    let save_as = home.split("<span class=\"label\">Save as</span>").nth(1).and_then(|rest| rest.split("</span>").next()).expect("the Save as box");
    assert_eq!(codes(save_as), [".rdrawcraft", ".vsdx", ".odg"], "the Save as box shows what the Save dialog writes");
    assert!(home.contains("<h2 id=\"formats-title\">One drawing, <em>four file types.</em></h2>"), "the formats are one drawing in four file types");
    for words in ["Double the connection points", "Double Connection Points", "Halve Connection Points", "Ctrl+Alt+K", "Ctrl+Alt+Shift+K"] {
        assert!(home.contains(words), "the editor's section says `{words}`");
    }
    for page in xtask::brands::SITE_PAGES {
        let text = read(page);
        for gone in ["three files", "Drawings of three kinds", "LibreOffice Draw and draw.io", "LibreOffice Draw, draw.io"] {
            assert!(!text.contains(gone), "{page} says `{gone}`");
        }
    }
}

/// The owner's standing order of 2026-11-29: wherever the site says what RDrawCraft opens, edits or converts, draw.io comes right after the reference
/// product. The home page's headline says so, the guides' route and the comparison's description follow the order, the product-file page lists `.drawio` after the VSDX types among
/// what it opens, and no page keeps the old headline or route words that left draw.io out. What Save or Save As writes is another list and is not held here.
#[test]
fn draw_io_is_named_right_after_the_reference_product_where_the_site_says_what_rdrawcraft_opens() {
    // The product's name is put together from pieces, as the brands tests do, so that these lines need no entry in the export's allowlist.
    let product = ["Vis", "io"].concat();
    let home = read("site/index.html");
    let headline = format!("<h1 id=\"promise\">Open, edit and convert <em>{product}, draw.io and OpenDocument drawings.</em></h1>");
    assert!(home.contains(&headline), "the home page's headline names draw.io right after the reference product");
    let route = "Open VSDX, draw.io and OpenDocument files and choose a format for your drawing.";
    for page in ["site/index.html", "site/guides/index.html"] {
        assert!(read(page).contains(route), "{page}: the route's file guide names draw.io right after VSDX");
    }
    let opens = read("site/vsdx-editor.html");
    assert!(
        opens.contains("<code>.vstm</code> <code>.drawio</code> <code>.odg</code>"),
        "the product-file page lists .drawio after the VSDX types among what it opens"
    );
    let compare = read("site/feature-comparison.html");
    assert!(
        compare.contains(&format!("Compare {product}, draw.io, LibreOffice® Draw and RDrawCraft feature by feature.")),
        "the comparison's description names the four in the owner's order"
    );
    for page in xtask::brands::SITE_PAGES {
        let text = read(page);
        for gone in [
            format!("convert <em>{product} and OpenDocument drawings.</em>"),
            "Edit VSDX and OpenDocument files, import draw.io diagrams".to_owned(),
            format!("Compare RDrawCraft, {product}, draw.io"),
        ] {
            assert!(!text.contains(&gone), "{page} still says `{gone}`");
        }
    }
}

/// The anchor of a release's section in the changelog: `release-` and its version with every dot a hyphen, so a pre-release keeps its own hyphen (`1.0.0-rc.1` is `release-1-0-0-rc-1`).
fn release_anchor(version: &str) -> String {
    format!("release-{}", version.replace('.', "-"))
}

/// The anchor is made from the version a heading shows, a pre-release's too; the changelog's test reads the version from the heading, never back from the anchor, which cannot tell
/// `1.0.0-rc.1` from `1.0.0.rc.1`.
#[test]
fn a_release_anchor_is_made_from_the_version_its_heading_shows() {
    assert_eq!(release_anchor("0.2.5"), "release-0-2-5");
    assert_eq!(release_anchor("1.0.0-rc.1"), "release-1-0-0-rc-1");
}
