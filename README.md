# gitk-rs

A Rust rewrite of [gitk](https://git-scm.com/docs/gitk), the git repository
browser. It keeps gitk's window layout, menus, context menus, dialogs and key
bindings, and replaces Tcl/Tk with [egui](https://github.com/emilk/egui)
(eframe, OpenGL via glow). It runs on Linux (X11 and Wayland), Windows and
macOS.

```
┌ File Edit View Help ─────────────────────────────────────────────────────┐
│ graph + headline + refs              │ author            │ date          │
│ ...                                  │                   │               │
├──────────────────────────────────────────────────────────────────────────┤
│ Commit ID: [........]  ← →   Row [ n ] / [ m ]   status                  │
│ Find ↓ ↑ commit [containing:▾] [.............] [Exact▾] [All fields▾]    │
├─────────────────────────────────────────────┬────────────────────────────┤
│ Search [....]                               │ (•) Patch ( ) Tree         │
│ (•) Diff ( ) Old ( ) New  Lines of context  │ Comments                   │
│ commit header, message and diff             │ file list                  │
└─────────────────────────────────────────────┴────────────────────────────┘
```

Like gitk, it runs the `git` command-line tool for all repository access, so
every revision and path syntax that `git log` accepts works unchanged.

## Usage

```
gitk-rs [<options>] [<revision range>] [--] [<path>...]
```

Options go to `git log` (`--all`, `--since=2.weeks`, `--author=…`, `-n 100`,
`v1.0..v2.0`, `--merge`, `--bisect`, …). gitk-rs itself also understands
`--argscmd=<cmd>`, `--select-commit=<ref>`, `--cd=<dir>` (run as if started
in `<dir>`), `--foreground`, `-h/--help` and `-V/--version`. Set
`RUST_LOG=debug` for diagnostic logging.

Started from a terminal, gitk-rs gives the prompt back once its window is up
(or, if it cannot start, after its error, with a non-zero exit status), so no
`&` is needed. `--foreground` keeps it attached until the window is closed.

## Features

- **Commit list**: lane graph with merge colours, the HEAD commit's node in
  yellow, branch/remote/tag labels (the checked-out branch in bold), author
  and date columns with draggable splitters, and the "local uncommitted
  changes" / "changes checked in to index" rows. `--left-right` marks branch
  sides. Large histories stream in the background; the graph is laid out
  incrementally and only the visible rows are drawn. Headlines wider than
  their column scroll sideways (Shift-wheel, or the scroll bar that appears
  under the column when something does not fit).
- **Details pane**: the commit header (author, committer, tags, parents,
  children, branches, follows, precedes) with clickable commit ids and URLs,
  followed by the diff. Options for Diff / Old version / New version, lines of
  context, ignore space change, and line, markup-word or colour-word diffs.
  It has incremental search, text selection, copy, "Show origin of this line"
  and "Run git gui blame on this line".
- **Side-by-side diff**: the "Side by side" option (also in the preferences)
  shows the old version at the left and the new one at the right, as meld
  does: each changed line beside the line that replaces it, the words that
  changed highlighted, blank space where a side has no line, and bands
  joining each change across. Line numbers are on both sides; a selection
  stays on one side, so copying gives that version's text. It works in the
  staging view too, with the hunk buttons on each `@@` line.
- **File list**: Patch mode (files in the diff, click to scroll) and Tree mode
  (the commit's tree; click a file to view it). `Shift-Up` and `Shift-Down`
  step through the files as clicks would. The context menu offers highlight
  this too/only, external diff, blame parent commit and copy path.
- **Staging view** (a built-in git gui): selecting a local-changes row, or
  File → Stage and commit, turns the lower panes into the unstaged and staged
  files and a commit message editor. Click a file to see its diff;
  double-click it (or press `Ctrl-T` / `Ctrl-U`) to stage or unstage it; its
  context menu also discards its changes. Each hunk of the diff has Stage (or
  Unstage) and Discard buttons, and the diff's context menu does the same for
  the selected lines. `Shift-Up` and `Shift-Down` step through the changed
  files (the unstaged ones, then the staged ones). Below the diff: Amend last
  commit, Sign off, and Commit (`Ctrl-Enter`). With the preference "Stage and
  commit from the local changes rows" off, those rows show the changes as gitk
  does, and the staging view opens from the File menu only.
- **Untracked files** count as local changes (unlike in gitk): the
  local-changes row appears for them, and its diff shows them as new files.
  A preference turns this off.
- **Find bar**: containing / touching paths / adding-removing string /
  changing lines matching, with exact, ignore-case and regexp modes on all
  fields or just one.
- **Commit context menu**: diff this ↔ selected, make patch, create tag,
  copy commit reference, write commit to file, create branch, cherry-pick,
  reset HEAD branch (soft/mixed/hard), mark / return to mark / find
  descendant / compare with mark / diff against mark, revert.
  The branch label menu has check out, rename, remove and copy branch name.
  Removing a branch that another worktree has checked out asks whether to
  remove the worktree as well, or to keep it on a detached HEAD.
- **Views**: the gitk view editor (refs, author/committer/message filters,
  pickaxe, dates, limit/skip, sort order, first parent, simple history, extra
  arguments, paths, argscmd). Views marked "Remember this view" are saved.
- **Dialogs** share one design: a header with the title and a close button,
  fields lined up in a form, problems shown under the field while typing, and
  the buttons in a footer. The main action is at the outer right next to
  Cancel (on Windows, first and then Cancel), extra actions are at the left,
  and actions that destroy data are red with a warning icon. `Enter` runs the
  main action, never a destructive one, and `Escape` cancels. The view editor,
  key bindings and references windows can stay open beside the main window.
- **Preferences**: graph width limits, local changes (with or without
  untracked files, staging view or gitk's diff), remote refs, auto-copy,
  side-by-side diffs, tab stop, near tags, diff limiting, external diff tool,
  web browser, date format, the theme, the interface, diff, highlight, label
  and graph-line colours, and font sizes. The light theme is gitk's; the dark
  one follows VS Code's default theme, Dark Modern. View → Theme switches
  between them.
- **Window**: it opens on the monitor of the window that has the focus
  (normally the terminal it was started from), with the size, position and
  pane layout it had when it was closed, as far as they fit there. On another
  monitor it keeps its place relative to the monitor, and its size adjusted to
  that monitor's scale; if the monitor it was closed on is gone, it opens
  centred. Moved to a monitor of another scale, it keeps its size in pixels
  (on X11). The panes keep their share of the window when it is resized.
  Positions can be chosen on X11 (and WSLg) only: on Wayland the compositor
  places windows, and on Windows and macOS the window opens where it was
  closed.
- **Key bindings**: all of gitk's (Help → Key bindings), for example
  `p/n`, `j/k`, `z/x`, `b/f`, `Space`, `/`, `Ctrl-F`, `Ctrl-S`, `F5`, `F4`.
- **Updates**: Help → Check for updates asks GitHub for the latest release
  (with `git ls-remote`, anonymously over HTTPS) and links to its page. It
  only runs when asked.

### Differences from gitk

- Fonts: gitk-rs bundles DejaVu Sans and DejaVu Sans Mono, so text looks the
  same on every platform. Preferences set font sizes, not font families.
- The interface is in English only. gitk's translations are not included.
- Update (F5) and Reload (Shift-F5) both reload the view and re-read refs.
- `Shift-Up` and `Shift-Down` step through the files of the commit; in gitk
  they find the previous or next match, which `?` and `Return` still do.
- Preferences and views are stored with eframe's persistence (in the platform's
  application-data directory), not in `~/.config/git/gitk`.

## Building

gitk-rs needs Rust 1.100 or newer (edition 2024) and `git` on the `PATH` at
run time. The application icon's files (the PNGs in `assets/icons/hicolor`
and the Windows icon `assets/icons/gitk-rs.ico`) are in Git LFS: without
`git lfs`, a checkout has pointer files instead, and gitk-rs builds without
an icon (and the icon test fails). `assets/icons/make-icons.py` draws the
icon and renders the PNGs with [resvg](https://github.com/linebender/resvg).

```sh
cargo build --release
./target/release/gitk-rs --all
```

The `Makefile` wraps the usual tasks. It runs cargo in the development
container described below; `make CARGO=cargo …` uses the host's toolchain.

```sh
make                  # release build
make check            # rustfmt, clippy and tests
make run ARGS=--all   # build and open the GUI on the host display
make deb              # Debian package in target/debian/
make install          # build the Debian package and install it with apt
make windows          # Windows installer in target/windows/
make check-windows    # clippy for Windows
```

On Linux the build needs nothing beyond a C toolchain. At run time it uses
libX11/libxkbcommon (X11) or libwayland (Wayland), plus an OpenGL driver
(Mesa). Some Wayland compositors (Weston, and GNOME's Mutter) leave the
window's title bar to the application. There, gitk-rs draws an Adwaita-style
one (winit's `wayland-csd-adwaita` feature).

Under WSLg, gitk-rs uses X11 even when Wayland is available: WSLg leaves a
stale shadow behind when a Wayland window that draws its own frame is
maximized, and only X11 windows can be placed on a chosen monitor. Set
`GITK_RS_BACKEND=x11` or `wayland` to choose explicitly.

WSLg's window manager draws the frames of X11 windows in light colours only,
whatever the window's theme. So under WSLg, gitk-rs draws its own title bar,
as VS Code does: the menu bar shows the window's title and buttons, moves the
window when dragged and maximizes it when double-clicked, and the window's
edges resize it. So does a clear band just outside them, on which gitk-rs
draws the window's shadow instead of WSLg's (which takes no presses, though
the resize cursor stays over it). The preference "Draw the title bar" turns
this off (from the next start); `GITK_RS_TITLE_BAR=own` or `system` forces
the choice, on any platform. Elsewhere, the window frame follows the theme
where the platform allows it (Windows, Wayland, X11 window managers that
honour `_GTK_THEME_VARIANT`).

Under WSLg, X11 does not know where Windows' windows are. With several
monitors, gitk-rs therefore asks Windows (through `powershell.exe`) which
monitor the focused window is on. This runs while gitk-rs starts and takes
about half a second.

WSLg's GPU driver (Mesa's d3d12) is slow for egui: a frame takes 30 to 60 ms,
so moving the mouse or dragging a divider lags. Under WSLg, gitk-rs therefore
uses Mesa's software renderer, which needs about 2 ms per frame. Set
`LIBGL_ALWAYS_SOFTWARE=0` to use the GPU anyway.

### Development container

`scripts/dev.sh` runs everything in a Docker image (see `Dockerfile`) with a
pinned toolchain, so the host needs only Docker:

```sh
scripts/dev.sh cargo build                 # any cargo command
scripts/dev.sh cargo clippy --all-targets
scripts/dev.sh cargo test
scripts/dev.sh run --all                   # build and open the GUI on the host display
GITK_RS_REPO=~/src/linux scripts/dev.sh run v6.0..v6.1   # browse another repository
scripts/dev.sh shell                       # interactive shell in the container
```

`run` forwards the host display (X11, Wayland or WSLg) into the container.
Binaries built in the container link against its glibc (Debian bookworm). If
the host's glibc is older, start them with `scripts/dev.sh run` or install the
Debian package below.

Applications load their mouse cursors from a cursor theme themselves
(Wayland clients, and X11 clients through Xcursor), so the image includes the
Adwaita cursor theme. Without it, the resize cursors over the pane dividers
fall back to a plain arrow, or to old-style X11 cursors. `run` passes the
host's `XCURSOR_THEME` and `XCURSOR_SIZE` through when they are set.

The image also contains Xvfb, xdotool and ImageMagick for headless UI checks
(for example, `Xvfb :99 &`, start the app with `DISPLAY=:99`, then
`import -window root shot.png`).

### Debian package

```sh
scripts/package-deb.sh
sudo apt install ./target/debian/gitk-rs_0.7.2-1_amd64.deb
```

`make install` does both. The script runs [cargo-deb](https://lib.rs/crates/cargo-deb) in a container
based on Ubuntu 20.04 (`packaging/deb/Dockerfile`). Because the binary links
against glibc 2.31, the package installs on Ubuntu 20.04 and later and on
Debian 11 and later. The Maintainer field comes from `DEB_MAINTAINER="Name
<email>"`, or else from `git config user.name` and `user.email`. The package
metadata is under `[package.metadata.deb]` in `Cargo.toml`.

The package installs `/usr/bin/gitk-rs`, a man page, the documentation, the
icons in `/usr/share/icons/hicolor` and a desktop entry (hidden from
application menus, as gitk-rs needs a repository to start in; it gives the
window its name and icon in docks and task bars). It depends on git and the
X11 and OpenGL libraries that the program loads at run time. It recommends
the Wayland libraries and a cursor theme.

It is a drop-in replacement for gitk (`Provides: gitk`):

- `/usr/bin/gitk` runs gitk-rs. It is a script that works both from a shell
  and as Tcl, so `gitk ...` in a shell, `git bisect visualize`, and git gui's
  "Visualize … History" and blame "Show History Context" all open gitk-rs.
  git gui runs gitk through its own Tcl interpreter, which is why the script
  has to be valid Tcl.
- If the Tcl/Tk `gitk` package is installed, now or later, a dpkg diversion
  moves its program and man page to `gitk-tcl`. So the original stays
  available, and the `git` and `git-gui` packages, which expect gitk, are
  left alone.
- Removing gitk-rs removes the diversions and puts the Tcl/Tk gitk back at
  `/usr/bin/gitk`.

### Windows installer

```sh
scripts/package-windows.sh    # or: make windows
```

The script cross-compiles gitk-rs for `x86_64-pc-windows-gnu` with MinGW-w64
in a container (`packaging/windows/Dockerfile`), so the host needs only
Docker, and builds `target/windows/gitk-rs_0.7.2_x64-setup.exe` with NSIS
(`packaging/windows/gitk-rs.nsi`). `scripts/package-windows.sh <command>`
runs a command in that container instead; `make check-windows` runs clippy
for Windows that way. The release workflow also runs the tests on Windows,
built with the MSVC toolchain. `build.rs` gives the Windows program its icon,
version information and manifest (per-monitor DPI awareness, long paths,
Windows 10 or later).

The installer needs 64-bit Windows 10 or later, and warns if `git` is not on
the `PATH` ([Git for Windows](https://git-scm.com/download/win) puts it
there). It installs for the current user, without administrator rights, in
`%LOCALAPPDATA%\Programs\gitk-rs`. Its optional parts are:

- a Start menu shortcut. Started without a console, gitk-rs asks for a
  repository with a folder chooser, and shows its messages in message boxes;
- "Open gitk-rs here" in Explorer's menus of a folder and of a folder's
  background (on Windows 11, under "Show more options"). It runs
  `gitk-rs.exe --cd=<folder>`;
- the program's folder on the user's `PATH`, so that `gitk-rs` works in
  terminals opened after the installation;
- "Use gitk-rs as gitk", which makes Git for Windows' gitk start gitk-rs:
  `gitk` in cmd, PowerShell and Git Bash, `git bisect visualize`, and git
  gui's "Visualize … History" and blame "Show History Context".

All but the last are selected by default. An installation selects "Use
gitk-rs as gitk" if the one before had it; a silent installation (`/S`)
selects it with `/GITK`.

Git for Windows has gitk as a Tcl script, `ucrt64\bin\gitk` in its folder
(`mingw64\bin\gitk` in older versions). Git Bash runs it by name, and Git's
`cmd\gitk.exe` and git gui run it with wish. "Use gitk-rs as gitk" moves it
to `gitk-tcl`, beside it, and writes in its place a script that starts
gitk-rs (`packaging/windows/gitk`, which, like the Debian package's, is both a
shell script and a Tcl script). So the original stays available, as
`gitk-tcl` in Git Bash. Started this way, gitk-rs shows its messages in
message boxes, as when started from Explorer, and `gitk` gives the prompt
back at once (Git's `gitk.exe` does not wait).

- Git for Windows installed for all users, in Program Files, can only be
  changed with administrator rights: the installer asks for them (a UAC
  prompt). If they are refused, gitk is left as it was.
- Updating Git for Windows puts its gitk back. Run the gitk-rs installer
  again afterwards.
- Uninstalling gitk-rs, or installing it again without that part, puts Git's
  gitk back.

Uninstall gitk-rs in Settings → Apps. The preferences and views, in
`%APPDATA%\gitk-rs`, are kept.

The program is installed twice. `gitk-rs.exe` is a GUI program, which
Windows starts without a console window. `gitk-rs.com` is the same program
marked as a console program, and cmd and PowerShell run it when `gitk-rs` is
typed, as they prefer `.com` to `.exe`. It prints the help, the version and
errors in the terminal, starts `gitk-rs.exe` and returns once the window is
up, or with the exit status of a failed start. `gitk-rs.exe` started with an
error output (from Git Bash, for example) does the same.

On Windows:

- gitk-rs needs OpenGL 2.0 or later from the graphics driver. Windows' own
  OpenGL (in virtual machines without a graphics driver, for example) is
  1.1, and the window does not open.
- The title bar follows gitk-rs's theme. If Windows' settings change while
  gitk-rs runs, it can take Windows' app theme instead, until the theme is
  switched in View → Theme.
- The installer is not signed, so SmartScreen warns about an unknown
  publisher ("More info", then "Run anyway").

## Code layout

| Path | Contents |
| --- | --- |
| `src/git/` | `git` process wrapper (`Repo`), object ids, raw commit parsing, refs and near tags, the streaming log loader, diff command lines and parser, trees, worktrees, staging and committing |
| `src/graph.rs` | Incremental lane layout with per-chunk checkpoints |
| `src/store.rs` | Loaded commits, lookup by id and prefix, children |
| `src/view.rs`, `src/cli.rs` | Views (saved `git log` argument sets) and command-line parsing |
| `src/find.rs` | Find bar matching and the `git diff-tree` based searches |
| `src/details.rs` | The details-pane document: header lines, diff rows, filters, links |
| `src/split.rs` | The side-by-side layout of a diff: paired lines, changed blocks and changed words |
| `src/settings.rs` | Preferences, colour themes and date formatting |
| `src/placement/` | Window placement: monitors and the focused window (X11, WSLg), saved geometry and pane layout |
| `src/app.rs` | Application state, background jobs and all actions |
| `src/app/staging.rs` | The staging view's state and actions |
| `src/ui/` | egui rendering: commit list, toolbars, details view (unified and side by side), file list, staging view, menus, the WSLg title bar, keys, the shared dialog frame and the dialogs |
| `src/update.rs` | Help → Check for updates: the newest release on GitHub |
| `src/startup.rs`, `src/detach/` | Starting: messages and the repository chooser without a console (Windows), and returning to the shell once the window is up (Unix, Windows) |
| `build.rs` | The Windows program's icon, version information and manifest |
| `packaging/` | Debian packaging: build image, copyright file, man page, desktop entry |
| `packaging/windows/` | The Windows build image, the NSIS installer script, the program's manifest and the installer's `PATH` script |
| `assets/icons/` | The application icon: `make-icons.py` draws it as SVG and renders the PNGs of the hicolor sizes and the Windows icon (Git LFS) |

Background work (log loading, diffs, near tags, git find, git commands) runs on
threads and reports to the UI thread through a channel. A newer request
replaces an older one, and stale results are dropped.

## License

GPL-2.0-or-later (see `LICENSE`), like gitk, which this program reimplements. The bundled
DejaVu fonts (`assets/fonts`) are under their own permissive license; see
`assets/fonts/LICENSE-DejaVu.txt`.
