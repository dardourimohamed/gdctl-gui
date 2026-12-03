# gdctl-gui

[![CI](https://github.com/dardourimohamed/gdctl-gui/actions/workflows/ci.yml/badge.svg)](https://github.com/dardourimohamed/gdctl-gui/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/dardourimohamed/gdctl-gui)](https://github.com/dardourimohamed/gdctl-gui/releases/latest)

Display settings for the GNOME compositor, on top of `gdctl` — the display tool
that ships with mutter — with a canvas you can drag monitors around.

Everything `gdctl` can express is reachable without leaving the mouse: mirrored
and standalone monitors in one layout, per-monitor modes and refresh rates,
fractional scaling, rotation, colour modes, leasing, backlight, and both layout
modes. The footer shows the exact `gdctl` command a layout applies with, so the
tool never hides what it will do.

![The layout canvas](docs/screenshots/layout.png)

## What it does

- **Canvas.** Logical monitors are cards at their logical size. Drag to move,
  with snapping to edges and centres and guides that show the alignment you are
  about to get. Drop one monitor card onto another to mirror it; drop it on the
  off or lease tray to park it.
- **Sharing.** A logical monitor may drive several panels (clone), or exactly
  one, on the same layout. Panels of a shared group are retuned to a resolution
  they all offer, which is what the compositor requires.
- **Per monitor.** Mode and refresh (including VRR variants), colour mode,
  RGB range, backlight where the panel reports it.
- **Per logical monitor.** Scale picked from the scales every member offers
  (fractional included), orientation, position by spin button or by dragging,
  primary flag.
- **Layout mode.** Logical (fractional scaling, tiling) or physical (real
  geometry, whole-number scales). Shown as unavailable when the session
  forbids the change.
- **Applying.** Verify first (`-V`), apply temporarily and keep or revert
  (`gdctl`'s default behaviour), or apply persistently (`-P`). A temporary
  configuration shows a bar counting down, with Keep and Revert.
- **Profiles.** Save the layout being built and reload it later; profiles are
  plain JSON under `$XDG_CONFIG_HOME/gdctl-gui/profiles/`.
- **Live.** The compositor is polled every two seconds, so unplugging a dock
  updates the window instead of surprising it.

## Requirements

| | minimum |
| --- | --- |
| Session | GNOME with mutter 50 or newer (`gdctl`, `org.gnome.Mutter.DisplayConfig`) |
| GTK | 4.12 |
| libadwaita | 1.5 |
| Rust (to build) | 1.77 |

Wayland and X11 sessions both work; an X11 session is told it cannot mix scale
factors, because it cannot.

## Install

All three packages are on the [latest release](https://github.com/dardourimohamed/gdctl-gui/releases/latest).

**Fedora**

```sh
sudo dnf install ./gdctl-gui-0.1.0-1.fc44.x86_64.rpm
```

**Debian / Ubuntu**

```sh
sudo apt install ./gdctl-gui_0.1.0_amd64.deb
```

**Any supported distribution**

```sh
chmod +x gdctl-gui-0.1.0-x86_64.AppImage
./gdctl-gui-0.1.0-x86_64.AppImage
```

The AppImage bundles the toolkit but not `gdctl`: the tool has to come from the
running compositor's own package, so install mutter 50 or newer on the host.

## Build

On a machine with the development packages (`gtk4-devel`, `libadwaita-devel`):

```sh
make check      # fmt, clippy, tests
make build      # target/release/gdctl-gui
sudo make install PREFIX=/usr
```

With nothing but podman:

```sh
make container        # build the Fedora development image
make check-container  # the same gate inside it
```

## From the command line

```
gdctl-gui                 open the window
gdctl-gui --print-current print the configuration in use, like gdctl show
gdctl-gui --print-command print the gdctl command for the configuration in use
gdctl-gui --verify        ask the compositor whether the current configuration
                          would be accepted, and exit
gdctl-gui --screenshot P  draw the window once, write it to path P, and exit
```

Exit codes: `0` success, `1` the compositor rejected the configuration, `2` no
compositor to talk to, `3` no `gdctl` installed.

`GDCTL_GUI_GDCTL` points the app at a different `gdctl`, which is how a mutter
checkout gets exercised.

## Keyboard

| Keys | Action |
| --- | --- |
| <kbd>Ctrl</kbd>+<kbd>Return</kbd> | Apply |
| <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>V</kbd> | Verify without applying |
| <kbd>Ctrl</kbd>+<kbd>Z</kbd> / <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>Z</kbd> | Undo, redo |
| <kbd>Ctrl</kbd>+<kbd>R</kbd> | Reload from the compositor |
| <kbd>Ctrl</kbd>+<kbd>F</kbd> / <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>F</kbd> | Arrange left to right, top to bottom |
| <kbd>Ctrl</kbd>+<kbd>P</kbd> | Profiles |
| <kbd>Ctrl</kbd>+<kbd>+</kbd> / <kbd>-</kbd> / <kbd>0</kbd> / <kbd>9</kbd> | Zoom in, out, actual size, fit |
| arrow keys, <kbd>Shift</kbd>+arrows | Nudge the selection 1 px, 10 px |
| <kbd>F1</kbd> | Shortcuts window |

## How it works

State is read from the compositor over D-Bus (`GetCurrentState`, plus the
`Backlight` and `ApplyMonitorsConfigAllowed` properties) and turned into a model
of monitors, modes and logical monitors. Edits happen against that model, which
is checked against the same rules mutter enforces before `ApplyMonitorsConfig`
is asked for them. Writes go through `gdctl` itself, so the command line shown
in the footer is literally the command that runs, and every option the tool has
is an option the GUI has. See [docs/architecture.md](docs/architecture.md).

## Validation before applying

The banner names the problem in the compositor's own terms rather than letting
the apply fail: logical monitors that overlap or leave a gap, positions that are
not integers, superimposed monitors offering different resolutions, a scale that
one member of a group does not offer, a fractional scale in physical layout mode,
a leased monitor that is also driven, more than one primary or none.

## Limitations

- Monitor properties other than backlight (`gdctl prefs` only offers backlight)
  are shown, not editable.
- Cloned groups require the shared resolution; the GUI offers it and retunes,
  which is what mutter allows and nothing more.
- The AppImage needs the host's `gdctl`, and therefore a recent mutter.

## License

GPL-3.0-or-later. See [LICENSE](LICENSE).
