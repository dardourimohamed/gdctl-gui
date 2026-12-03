# Changelog

All notable changes to this project are documented here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project uses
[Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.1.0] - 2026-12-03

Initial release.

### Added

- Layout canvas: drag logical monitors, snap to edges and centres with guides,
  zoom (including fit to window, `Ctrl`+`9`), arrange with no gaps or overlaps.
- Shared and standalone logical monitors; drop a panel onto another to mirror
  it, onto the off or lease tray to park it.
- Per-monitor mode and refresh (including VRR variants), colour mode, RGB
  range, and backlight where the panel reports one.
- Per-logical-monitor scale picked from the scales every member offers,
  fractional included; orientation; position; primary flag.
- Logical and physical layout modes, with the reason shown when the session
  refuses the change.
- Apply persistently, apply temporarily with keep-or-revert, and verify without
  applying; the footer shows the `gdctl` command being run.
- Validation before applying, in the compositor's own terms.
- Saved layouts as JSON, and settings remembered between runs.
- Command line: `--print-current`, `--print-command`, `--verify`, `--screenshot`.
- RPM spec, Debian packaging, AppImage recipe.
