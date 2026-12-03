# Architecture

```mermaid
flowchart LR
  M[mutter over D-Bus] -->|GetCurrentState| S[DisplayState]
  S --> D[Draft]
  D -->|validate| V[Issues]
  D -->|gdctl_argv| G[gdctl set]
  G --> M
  P[profiles JSON] <--> D
  D --> U[canvas, sidebar, inspector]
```

Three layers, and the seams are deliberate.

## Model (`src/model`) — pure

`state.rs` mirrors what the compositor reports: monitors with their modes,
scales, refresh limits and capabilities, the logical monitors configured now,
the layout mode in use, whether applying is allowed right now. It is
deserialised from the `GetCurrentState` reply by position rather than as one
nested type, so an unexpected or missing property costs one field, not the read.

`draft.rs` is the same shape as a proposed configuration, plus the operations
the UI performs — enable, disable, lease, detach, merge, move, set scale, set
mode, arrange. Every operation leaves the draft *applicable-or-explained* rather
than corrupt: merging a panel into a group retunes it to the group's resolution
when it offers that, setting a scale one member cannot render repairs to the
nearest one it can (`repair_scale`), and leasing a panel removes it from its
group, because the compositor allows one or the other.

`geometry.rs` knows about rects, snapping and adjacency. It is where "place this
next to that" and "snap within 8 px" become numbers.

`validate.rs` reproduces the compositor's own rejections: overlap, non-integer
or non-aligned positions in logical layout mode, mixed resolutions in one logical
monitor, a scale some member does not offer, fractional scale in physical mode,
more than one primary or none, lease plus assignment, unsupported colour mode,
uniform scales on X11. Messages use mutter's wording, since the point of the
banner is to explain a rejection that would otherwise arrive after Apply.

`Draft::gdctl_argv` renders the command: global options first (`-P`/`-V`/`-l`),
then one `--logical-monitor` block per logical monitor, each with `--monitor`
blocks after it — the positional scoping `gdctl`'s parser requires. Ordering is
pinned by tests, because a reordering would silently change what gets applied.

## Backend (`src/backend`) — one trait

`Backend` is the seam another desktop would plug into: `state`, `apply`,
`set_backlight`, `watch`, `gdctl_path`. `MutterBackend` reads the
`org.gnome.Mutter.DisplayConfig` interface directly — structured, no text
parsing of `gdctl show` — and applies by running `gdctl`, so the command line
the app previews is the command that runs, and error strings arrive verbatim.
`watch` polls `GetCurrentState` every two seconds and compares a fingerprint of
serial, layout mode, applying permission and monitor topology; at about a
millisecond a read, that is cheaper to reason about than the signal API and
cannot miss an event.

`gdctl_cmd.rs` keeps argument construction free of shell quoting (`Command`
takes an argv), turns non-zero exits into `BackendError::Rejected` with the usage
block stripped, and honours `GDCTL_GUI_GDCTL` so a mutter checkout's own script
can be exercised.

## UI (`src/ui`) — presentation only

`app.rs` owns the window, the actions, the apply flow and the temporary
configuration countdown. The other files paint from the session on every change:
`sidebar.rs` lists monitors and the off/lease trays, `canvas.rs` draws cards at
their logical size with drag, drop and snapping, `inspector.rs` edits the
selected logical monitor and the panels inside it, `pages.rs` holds saved
layouts and preferences. Widgets are rebuilt rather than patched in place: the
whole tree is a handful of rows, so the simpler code is also the correct one.

Edits go through `App::edit`, which runs one closure over the session, pushes the
previous draft onto the undo stack, validates and repaints. There is exactly one
way for the draft to change, which is why undo and the banner never disagree with
the canvas.

## Profiles (`src/profiles.rs`)

A profile is a serialised `Draft` plus a name, in
`$XDG_CONFIG_HOME/gdctl-gui/profiles/<name>.json`. Loading one repairs hardware
references that no longer exist (a monitor unplugged, a mode that a new driver
dropped) and reports what it had to change, rather than failing or silently
applying something else.
