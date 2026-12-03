gitk-rs is a Rust rewrite of [gitk](https://git-scm.com/docs/gitk), the git repository browser. It keeps gitk's layout, menus, dialogs and key bindings, and uses [egui](https://github.com/emilk/egui) instead of Tcl/Tk.

## Install

For Ubuntu 20.04 or later and Debian 11 or later, on amd64:

```sh
wget https://github.com/@REPOSITORY@/releases/download/@TAG@/@DEB@
sudo apt install ./@DEB@
```

The package is a drop-in replacement for gitk. `gitk` opens gitk-rs, including from `git bisect visualize` and git gui. If the Tcl/Tk `gitk` package is installed, it is kept as `gitk-tcl`. Removing gitk-rs puts it back as `gitk`.

## Checksum

```
@SHA256@  @DEB@
```

Check it with `sha256sum -c @DEB@.sha256`.
