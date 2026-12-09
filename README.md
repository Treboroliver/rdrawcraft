# RDrawCraft

![RDrawCraft — diagramming software, with an engraved octopus connecting diagram shapes](assets/branding/rdrawcraft-cover.png)

**[Watch the 7-minute tour](https://youtu.be/eEROjf1YHEA)** on YouTube, or the [55-second Short](https://www.youtube.com/shorts/lcnmzfaxEDA). [Subscribe on YouTube](https://www.youtube.com/@RDrawCraft-app) for the next ones.

RDrawCraft is an open-source, pure-Rust diagramming application: stencils and masters, ShapeSheet formulas, smart connectors,
the VSDX file formats, draw.io diagrams, and the other diagram formats people commonly use alongside them. It targets macOS, Windows, Linux
and the web, and everything a person can do can also be driven by an agent through a CLI and an MCP server. An agent's files can be kept to the folders you grant
(`--automation-read-root` and `--automation-write-root`, for the MCP server and the app's control channel: [`docs/mcp.md`](docs/mcp.md)); with none given it reaches any file you can.

RDrawCraft opens and saves Visio drawings, stencils and templates (`.vsdx`, `.vsdm`, `.vssx`, `.vssm`, `.vstx`, `.vstm`),
opens draw.io diagrams (`.drawio`, `.dio`) as new drawings, opens and saves OpenDocument drawings and templates (`.odg`,
`.otg`, `.fodg`) and its own `.rdrawcraft` files, and exports a page as PNG, SVG or PDF. A draw.io diagram brings its pages,
shapes, connectors, text and data (pictures and stencil shapes are not read yet), and RDrawCraft saves it as a VSDX,
OpenDocument or `.rdrawcraft` file, never as a `.drawio` file.

**Status: 0.2.5, an early release.** Foundations are in place: a window laid out like a diagramming app (ribbon, Shapes window, rulers and
grid, page tabs, status bar, File view) that opens on an empty drawing, a `.vsdx` file, a draw.io diagram or an OpenDocument drawing (`.odg`, `.fodg`) (`rdrawcraft FILE`, or File, Open) and draws every page of it, a command engine, a control channel, a CLI and an MCP
server. It can draw a small diagram by hand (drop shapes from the Shapes window, move and resize them, join them with connectors, type their labels, colour them, set their fonts, turn, flip, align and reorder them) and save it as `.rdrawcraft`, `.vsdx` or `.odg`, and it opens the file again (a drawing that came from a VSDX, OpenDocument or `.rdrawcraft` file is saved in that file's format unless another is chosen, and a draw.io diagram is saved with Save As); many of the window's other controls are drawn and not yet working. RDrawCraft's own format, `.rdrawcraft`, has a [public specification](docs/rdrawcraft-format.md), and the engine opens and saves it through the command line, the MCP server and the control channel (a new drawing is a `.rdrawcraft` drawing, which keeps no file's bytes: its first save is `.rdrawcraft`, a Save As to a VSDX type writes it from the model, and a `.vsdx` that was opened is saved as a `.vsdx`; the window's file dialogs offer the format first, and it is the default of the 0.2 release). `rdrawcraft-cli convert FILE --out PATH` writes a drawing as another type by the extension of `PATH` (the engine's own Save As for a drawing type, `.png`, `.svg` or `.pdf` for a picture: [`docs/cli.md`](docs/cli.md)). See [`ROADMAP.md`](ROADMAP.md).
The Shapes gallery uses a compact stencil chooser, a filter for the active stencil and uniform square cards with centered graphite previews and name-only hover tooltips in both light and dark themes. The interface uses neutral surfaces, a quieter grid and regular open interface fonts when available. The app uses its original octopus icon and a matching cover on File Home ([artwork and provenance](docs/branding.md)).

The built-in catalogue contains **sixteen stencils and 174 masters**: Basic Shapes, Basic Flowchart, Decorative Shapes, Arrow Shapes, basic Gane-Sarson, the Cross-Functional Flowchart Shapes, the Organization Chart Shapes, UML Class, UML Use Case, UML Sequence, BPMN Shapes, C4 Model, Network Devices, Computers and Devices, Crow's Foot Database Notation and Chen's Database Notation, with thirteen templates on File, New (Basic Diagram, Basic Flowchart, Cross-Functional Flowchart, Organization Chart, UML Class, UML Use Case, UML Sequence, BPMN Diagram, C4 Model Diagram, Data Flow Model (Gane-Sarson), Basic Network Diagram, Crow's Foot Database Notation and Chen's Database Notation); the nine of the second batch open with their template or from More Shapes. Every master saves and reopens in a `.vsdx`, and in a drawing that came from an `.odg` (they are written there as the outlines they draw, and read back as the session had them). The ShapeSheet window shows the cells of a shape, a page or the document, edits them, and adds and deletes their rows and sections, and commands set any cell and add and delete rows and sections. A shape, a page and a master carry alt text, typed in the Format Shape pane's Alt Text tab and Page Setup's, checked in the Accessibility pane that Review, Check Accessibility opens, set and checked by commands (`shape.alt_text`, `page.alt_text`, `master.alt_text`, `review.check_accessibility`) and written by an SVG export as each shape's title and description. The shape operations are Union, Combine, Fragment, Intersect, Subtract, Join, Trim, Offset and Fit Curve; Reverse Ends swaps a connector's ends (Ctrl+Alt+R); Ctrl+Alt+K doubles and Ctrl+Alt+Shift+K halves the connection points of a shape's edges, with every connector kept glued; a right-to-left paragraph is mirrored and edited right to left; and the inside of a hollow line end takes the shape's fill. An `.odg` that RDrawCraft writes carries its dashes, its connectors' glue and its connection points to other programs.

To try what exists: `cargo run --release -p rdrawcraft`. The web build (`apps/rdrawcraft-web`) runs the same window in a browser tab: `cargo xtask site --web` builds it with [trunk](https://trunkrs.dev/) into a folder of its own, the root of the app's own site, beside the folder of the website's pages (the module is 17.35 MiB, in three parts of at most 8 MiB where Cloudflare Pages allows a file 25 MiB, and the splash picture, the cover and the licence list are fetched when they are shown), and the site's "Open RDrawCraft in your browser" page says what it leaves out. It opens, saves and exports files on the reader's computer (the file chooser or a drop, a download or a write to the file the reader chose) and sends nothing anywhere; it refuses in words a drawing too large for the browser's memory, and has no printer, only a PDF ([`docs/website.md`](docs/website.md), "The web app").

## Install

From the first release (0.2), each version has downloads for Linux, Windows and macOS on the project's GitHub releases page, with a `SHA256SUMS.txt` file to check them against: an installer and an archive for each system, for Intel/AMD (x86_64) and for ARM64 where there is one. Each holds the app (`rdrawcraft`) and the command line tool (`rdrawcraft-cli`), the licences (RDrawCraft's own, and those of the libraries it is built from), and an archive has a `README.txt` that says how to start them. **The downloads are not signed in 0.2**, so Windows and macOS ask you to confirm the first time you open the app ([how](docs/releasing.md#opening-an-unsigned-download)). Each release also has six MCP bundles, `rdrawcraft-mcp-<version>-<system>-<cpu>.mcpb`, one for each build below: RDrawCraft's MCP server for an app that installs MCP servers ([`docs/mcp.md`](docs/mcp.md), "Installing it from a bundle or a directory").

| System | Download | Needs |
|---|---|---|
| Linux, Intel/AMD (x86_64) and ARM64 | `rdrawcraft-<version>-linux-<arch>.AppImage` (make it executable and run it), `.deb` (`sudo apt install ./file.deb` on Debian and Ubuntu, which also installs the shell completions and manual pages of the command line), `.rpm` (from 0.2.4; `sudo dnf install ./file.rpm` on Fedora, which installs them too) or `.tar.gz` (unpack it, run `./rdrawcraft`, or run `./install.sh` to add it to your application menu); `<arch>` is `x86_64` or `aarch64` | glibc 2.35 or newer on either CPU (Ubuntu 22.04, Debian 12), Wayland or X11, a Vulkan or OpenGL driver |
| Windows, Intel/AMD (x64) and ARM64 | `rdrawcraft-<version>-windows-<arch>.msi`, with `<arch>` `x64` or `arm64`: an installer for you alone, no administrator rights, with a Start menu shortcut, `rdrawcraft-cli` on your `PATH` and RDrawCraft in "Open with" for `.rdrawcraft`, `.vsdx` and `.odg`; or `-portable.zip`: unpack it and double-click `rdrawcraft.exe` | Windows 10 or 11, a DirectX 12, Vulkan or OpenGL driver |
| macOS, Apple silicon and Intel | `rdrawcraft-<version>-macos-<arch>.dmg`: drag `RDrawCraft.app` onto Applications; or `.zip`; `<arch>` is `arm64` (Apple silicon) or `x86_64` (Intel) | macOS 11 or newer |

To build from source instead: `cargo build --release --locked -p rdrawcraft -p rdrawcraft-cli` (Rust 1.100.1 is what CI uses; on Linux the window-system and font development packages that `.github/workflows/ci.yml` lists). `rdrawcraft-cli --version` and `rdrawcraft --version` print the version. `rdrawcraft-cli --help` lists what the command line does (in colour and wrapped to the window at a terminal, plain in a pipe; `--color` and `NO_COLOR` decide), `rdrawcraft-cli completions bash|zsh|fish|powershell|elvish` writes the completion script of your shell and `rdrawcraft-cli man` a manual page ([`docs/cli.md`](docs/cli.md) says where each goes). How a release is made and signed: [`docs/releasing.md`](docs/releasing.md).

## How it is built

Most of RDrawCraft's code and documentation is written by AI coding agents, and the human maintainer decides what is built, in
what order, and what ships. The agents follow the rules in [`AGENTS.md`](AGENTS.md): behaviour comes only from public
documentation and public sample files, never from taking apart the proprietary apps whose files RDrawCraft opens;
lints refuse `unsafe`, `unwrap`, `expect` and `panic` in shipped code; the file readers are fuzzed; more than 260 properties
are proved with Kani; and a full gate of more than 12,000 tests passes before anything is pushed. Code copied from
other projects is listed in [`docs/provenance.md`](docs/provenance.md) and every asset in [`ATTRIBUTION.md`](ATTRIBUTION.md);
the branding art is AI-assisted, as [`NOTICE`](NOTICE) says.

RDrawCraft is written from public information only. Nothing from another vendor's program is used (no binaries, stencils,
templates, fonts or help files), and no code under a copyleft licence is copied. The desktop application whose files RDrawCraft
opens and saves, which the docs call the reference app, is never taken apart: how it behaves comes from its public
documentation and public sample files, and claims about that stay marked unverified. **The files RDrawCraft writes are being
tested by opening them in the reference app, in LibreOffice Draw and in draw.io.** If a RDrawCraft file does not open as you
expect in one of them, a public issue saying what happened helps a lot.

The architecture and standards follow the [storytold craft apps](https://github.com/storytold/vectorcraft), and some of
their permissively licensed code is reused with attribution ([`docs/provenance.md`](docs/provenance.md)).

RDrawCraft is an independent project. The trademarks it names, and the owners it is not affiliated with or endorsed by, are in
[`NOTICE`](NOTICE).

How to build it, run the checks and send a change: [`CONTRIBUTING.md`](CONTRIBUTING.md).

## License

Code and original assets are licensed under either of [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE), at your option.

The libraries RDrawCraft is built from have licences of their own, and those licences ask that their notices travel with the programs. They are in
[`THIRD-PARTY-LICENSES.txt`](THIRD-PARTY-LICENSES.txt): every crate the app and the command line are built from on Linux, Windows and macOS, the licence RDrawCraft
uses it under, and each licence text. `cargo xtask licenses` makes the file and `cargo xtask licenses --check` keeps it current. Every download carries it
beside [`NOTICE`](NOTICE) and [`ATTRIBUTION.md`](ATTRIBUTION.md) (the fonts and the pictures), and the window shows it under File, About, Third-party licences. The web build has a list of its own, [`THIRD-PARTY-LICENSES-WEB.txt`](THIRD-PARTY-LICENSES-WEB.txt), which the web app's window shows.
