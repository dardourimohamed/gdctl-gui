# Packaging

Three artifacts are built from one tree. All of them run the same
`make install DESTDIR=... PREFIX=/usr`, so the file layout is defined once, in
the `Makefile`.

| Artifact | Recipe | Built by |
| --- | --- | --- |
| RPM | `packaging/gdctl-gui.spec` | `make rpm` (or `rpmbuild -tb`) |
| .deb | `debian/` | `make deb` (or `dpkg-buildpackage -b`) |
| AppImage | `packaging/appimage/` | `make appimage` |

## What the package needs

At build time: Rust ≥ 1.77 with `rustfmt` and `clippy` (only for the gate),
`pkg-config`, GTK 4 ≥ 4.12 development files, libadwaita ≥ 1.5 development files,
`desktop-file-utils`, and `libappstream-glib` or `appstream` for the metadata
checks.
At run time it needs the same shared libraries, and a session whose compositor
provides `gdctl` and `org.gnome.Mutter.DisplayConfig` — mutter 50 or newer, i.e.
GNOME 50; Fedora 44 ships mutter 50.x, which has it. Debian ships it in `forky`
and later; on older releases the program builds and runs, but there is no
`gdctl` to drive until mutter is updated.

The AppImage carries GTK and libadwaita; it does not carry `gdctl`, because that
tool belongs to the running compositor and must match it.

## Reproducible builds

`cargo build --locked` pins the dependency graph in `Cargo.lock`. For a build
without network, vendor first and point cargo at the directory:

```sh
cargo vendor --locked vendor >/dev/null
mkdir -p .cargo
cat > .cargo/config.toml <<'EOF'
[source.crates-io]
replace-with = "vendored-sources"
[vendored-sources]
directory = "vendor"
EOF
tar -cJf gdctl-gui-0.1.0-vendored.tar.xz --transform 's,^,gdctl-gui-0.1.0/,' \
    vendor .cargo/config.toml Cargo.lock src data packaging debian
```

Debian buildds and Fedora Koji run without network, so a distro patch should use
the vendored tarball as `Source1` and unpack it in `%prep`/`override_dh_auto_configure`.

## The source tarball

`make dist` builds the metainfo file (it is generated from
`data/metainfo/*.xml.in` with the version and date) and produces
`gdctl-gui-<version>.tar.gz` from `git archive`, so it is exactly the tagged
commit plus the generated file. Release assets are that tarball, its signature,
and the three artifacts.

## Version bumps

1. Change `version` in `Cargo.toml`.
2. Add a `CHANGELOG.md` section and a `<release>` entry in
   `data/metainfo/io.github.dardourimohamed.GdctlGui.xml.in`.
3. Add a `debian/changelog` entry (`dch -r` or by hand, RFC 2822 date).
4. Tag `v<version>`; the release workflow builds and publishes.

## CI

`.github/workflows/ci.yml` runs the gate and builds the RPM and the .deb on every
push. `.github/workflows/release.yml` runs on a `v*` tag: it builds all three
artifacts, hashes them and attaches them to a GitHub Release.
