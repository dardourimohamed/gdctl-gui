# Contributing

Thank you for reading this far. The project is small on purpose; the rules below
keep it that way.

## Ground rules

- The model in `src/model` is pure: no GTK, no D-Bus, no process calls. That is
  what lets the rules engine be tested without a display server, so keep it
  that way.
- Reads come from the compositor over D-Bus; writes go through `gdctl`. Adding a
  second way to apply a configuration means two sets of bugs, so prefer a new
  flag over a new D-Bus call.
- Anything the GUI shows must come from the state the compositor reported. A
  scale, mode or colour mode that is not offered is not offered; the UI says so
  instead of accepting it and failing later.
- Validation messages use mutter's own wording where it has one. The point of
  the banner is that a rejection is explained before it happens.

## Layout

```
src/model/       state, draft, geometry, validation       (pure)
src/backend/     D-Bus reads, gdctl writes, change watch
src/ui/          window, canvas, sidebar, inspector, pages
src/profiles.rs  named layouts and settings, as JSON
packaging/       rpm spec, debian/, appimage recipe
data/            desktop entry, icon, metainfo template
tests/           fixture-driven model tests, live-session test
```

## Making a change

```sh
make check            # fmt, clippy with -D warnings, tests
make container && make check-container   # the same gate in a clean Fedora
```

`cargo fmt --all` before committing; `make fmt-check` is part of the gate and CI
will tell you about it.

Tests live next to the behaviour they protect. `tests/model.rs` covers the rules
engine and the exact `gdctl` command line a draft produces, against a recorded
compositor state (`tests/state_fixture.json`), so it needs no display server.
`tests/live.rs` runs the built binary against a running session: it reads the
configuration, prints the command, and has `gdctl` verify it, which is the
cross-check that our arguments are the arguments `gdctl` takes. It skips itself
when there is no compositor to talk to.

## Commits

Imperative subject, 72 columns, body explaining why. One logical change per
commit. Add a `CHANGELOG.md` entry under *Unreleased* whenever behaviour
observable from outside changes.

## Adding an option that gdctl grows

1. Parse it in `src/model/state.rs` (read side) and `src/model/draft.rs`
   (write side, `gdctl_argv`).
2. Show it where the thing it belongs to is edited.
3. Add the flag to the command line test in `tests/model.rs` so it is pinned.
