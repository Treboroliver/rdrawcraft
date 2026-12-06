RDrawCraft @NAME@ for Linux (@ARCH@: 64-bit @CPU@)

RDrawCraft is a free, open-source diagram editor. It opens and saves .rdrawcraft, .vsdx and .odg drawings.
This is an early release: expect rough edges, and keep copies of drawings that matter to you.
Project page, documentation and bug reports: @REPO_URL@

What is in this folder
  rdrawcraft                      the drawing application
  rdrawcraft-cli                  the command line: convert and export drawings, run commands, serve MCP
  install.sh                    installs both for your user (see below)
  app.rdrawcraft.desktop the launcher entry that install.sh puts in your application menu
  documents/          document types and their file-manager icons, installed under share/
  app.rdrawcraft.png     the icon
  LICENSE-MIT, LICENSE-APACHE   the two licences RDrawCraft is offered under; you may choose either
  NOTICE, ATTRIBUTION.md        credits, and where the pictures and fonts come from
  THIRD-PARTY-LICENSES.txt      the licence and notice texts of the libraries RDrawCraft is built from (File, About,
                                Third-party licences shows the same text in the window)

Run it without installing
  ./rdrawcraft              opens the window
  ./rdrawcraft some.vsdx    opens a drawing
  ./rdrawcraft-cli --help   lists what the command line does

Shell completions
  rdrawcraft-cli writes the completion script of your shell (bash, zsh, fish, powershell or elvish) to standard output:
    ./rdrawcraft-cli completions bash > ~/.local/share/bash-completion/completions/rdrawcraft-cli
    ./rdrawcraft-cli completions zsh > ~/.zfunc/_rdrawcraft-cli        (put ~/.zfunc on your fpath, before compinit, in ~/.zshrc)
    ./rdrawcraft-cli completions fish > ~/.config/fish/completions/rdrawcraft-cli.fish
  Add --program rdrawcraft for the completions of the window program. Manual pages: ./rdrawcraft-cli man | man -l -
  The .deb and the .rpm on the release page install both for every user; the AppImage writes them too (./file.AppImage --cli completions bash).

Other forms of this download, on the same release page: a .deb for Debian and Ubuntu (sudo apt install ./the-file.deb), an .rpm for Fedora (sudo dnf install ./the-file.rpm) and an AppImage (make it executable and run it).

Install it
  ./install.sh            copies the programs to ~/.local/bin, the entry and the icon to ~/.local/share
  ./install.sh --uninstall

What it needs
  A 64-bit @CPU@ Linux with glibc @GLIBC@ or newer (@DISTROS@ are new enough), and a desktop session
  (Wayland or X11) with a Vulkan or OpenGL graphics driver. The window is drawn on the GPU through wgpu. The
  program loads the window system's libraries (libxkbcommon, libwayland-client or libX11) when it starts, so
  nothing is linked that a desktop does not already have; rdrawcraft-cli needs no more than the C library.

If the window does not open, run ./rdrawcraft in a terminal to see why. RDrawCraft tries the graphics your computer has in turn (its usual choice, the software
renderer, OpenGL alone), and when none works it says why and where the log is: in the terminal, or, when it was started from a launcher, in a message box (zenity shows it).
To pick the graphics by hand, start it with WGPU_BACKEND=vulkan or WGPU_BACKEND=gl (the only kind it then tries). Attach the log file to a bug report:
  ~/.config/rdrawcraft/logs/rdrawcraft.log

Check your download against SHA256SUMS.txt on the release page:
  sha256sum --check --ignore-missing SHA256SUMS.txt
