%global app_id io.github.dardourimohamed.GdctlGui

Name:           gdctl-gui
Version:        0.1.0
Release:        1%{?dist}
Summary:        Display settings for the GNOME compositor, driving gdctl
License:        GPL-3.0-or-later
URL:            https://github.com/dardourimohamed/gdctl-gui
Source0:        %{name}-%{version}.tar.gz
VCS:            git:https://github.com/dardourimohamed/gdctl-gui

BuildRequires:  cargo
BuildRequires:  rust >= 1.77
BuildRequires:  pkgconfig
BuildRequires:  pkgconfig(gtk4) >= 4.12
BuildRequires:  pkgconfig(libadwaita-1) >= 1.5
BuildRequires:  desktop-file-utils
BuildRequires:  appstream
BuildRequires:  make

Requires:       /usr/bin/gdctl

%description
A display manager for the GNOME compositor. Layouts are edited on a canvas and
applied with gdctl, the tool that ships with mutter: shared and standalone
logical monitors, modes and refresh rates, fractional scaling, rotation, colour
modes, leasing and backlight, with the exact command line shown before it runs.

%prep
%autosetup -p1

%build
make metainfo
cargo build --release --locked

%check
cargo test --release --locked
desktop-file-validate data/%{app_id}.desktop
appstreamcli validate --no-net data/metainfo/%{app_id}.xml

%install
make install DESTDIR=%{buildroot} PREFIX=%{_prefix}

%files
%license %{_defaultdocdir}/%{name}/LICENSE
%doc %{_defaultdocdir}/%{name}/README.md
%{_bindir}/%{name}
%{_datadir}/applications/%{app_id}.desktop
%{_datadir}/icons/hicolor/scalable/apps/%{app_id}.svg
%{_datadir}/metainfo/%{app_id}.metainfo.xml

%changelog
* Thu Dec 03 2026 Mohamed Dardour <dardourimohamed@users.noreply.github.com> - 0.1.0-1
- First release: canvas editing, shared and standalone logical monitors,
  per-monitor modes, scaling and refresh rates, leasing, backlight, profiles.
