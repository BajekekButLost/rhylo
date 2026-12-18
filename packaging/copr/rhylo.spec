%global debug_package %{nil}

Name:           rhylo
Version:        @VERSION@
Release:        1%{?dist}
Summary:        Synced lyrics for whatever is playing, in a window or in the terminal
License:        MIT
URL:            https://github.com/BajekekButLost/rhylo
Source0:        %{url}/archive/v%{version}/%{name}-%{version}.tar.gz

ExclusiveArch:  x86_64 aarch64

BuildRequires:  cargo >= 1.85
BuildRequires:  rust >= 1.85
BuildRequires:  gcc
BuildRequires:  cmake

Requires:       libxkbcommon
Requires:       libwayland-client
Requires:       (vulkan-loader or libglvnd-egl)
Recommends:     webkit2gtk4.1
Recommends:     ffmpeg-free
Recommends:     wl-clipboard
Recommends:     xdg-utils

%description
Rhylo follows your MPRIS player, finds word-synced lyrics for the song and
animates them line by line, word by word, in a GPU-drawn window over a soft
background made from the album's colours. rhylo tui shows the same lyrics in
the terminal.

%prep
%autosetup -n %{name}-%{version}

%build
cargo build --release --locked

%install
install -Dm755 target/release/rhylo %{buildroot}%{_bindir}/rhylo
install -Dm644 packaging/rhylo.desktop %{buildroot}%{_datadir}/applications/rhylo.desktop
install -Dm644 assets/logo/light/icon.svg %{buildroot}%{_datadir}/icons/hicolor/scalable/apps/rhylo.svg
install -dm755 %{buildroot}%{_datadir}/rhylo
echo copr >%{buildroot}%{_datadir}/rhylo/origin

%files
%license LICENSE
%{_bindir}/rhylo
%{_datadir}/applications/rhylo.desktop
%{_datadir}/icons/hicolor/scalable/apps/rhylo.svg
%{_datadir}/rhylo/

%changelog
* @DATE@ Bajekek <me@bajekek.com> - @VERSION@-1
- Rhylo v@VERSION@, see %{url}/releases/tag/v@VERSION@
