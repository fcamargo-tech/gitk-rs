gitk-rs is a Rust rewrite of [gitk](https://git-scm.com/docs/gitk), the git repository browser. It keeps gitk's layout, menus, dialogs and key bindings, and uses [egui](https://github.com/emilk/egui) instead of Tcl/Tk.

## Install

### Debian and Ubuntu

For Ubuntu 20.04 or later and Debian 11 or later, on amd64:

```sh
wget https://github.com/@REPOSITORY@/releases/download/@TAG@/@DEB@
sudo apt install ./@DEB@
```

The package is a drop-in replacement for gitk. `gitk` opens gitk-rs, including from `git bisect visualize` and git gui. If the Tcl/Tk `gitk` package is installed, it is kept as `gitk-tcl`. Removing gitk-rs puts it back as `gitk`.

### Windows

For 64-bit Windows 10 or later, with [Git for Windows](https://git-scm.com/download/win): download and run [@SETUP@](https://github.com/@REPOSITORY@/releases/download/@TAG@/@SETUP@). It installs gitk-rs for your user, without administrator rights. Then run `gitk-rs` in a terminal in a repository (a terminal opened after the installation), choose "Open gitk-rs here" in a folder's menu in Explorer, or start gitk-rs from the Start menu and choose a repository.

To have `gitk` open gitk-rs too, in terminals, Git Bash and git gui, select "Use gitk-rs as gitk" in the installer. It keeps Git's gitk as `gitk-tcl`, and may ask for administrator rights. Run the installer again after updating Git for Windows.

The installer is not signed, so Windows may warn that it comes from an unknown publisher: choose "More info", then "Run anyway". Uninstall gitk-rs in Settings > Apps.

## Checksums

```
@SHA256@  @DEB@
@SETUP_SHA256@  @SETUP@
```

Check them with `sha256sum -c <file>.sha256`.
