%global debug_package %{nil}
Name: hydrogen-music-rust
Version: %{package_version}
Release: 1
Summary: Hydrogen Music native desktop player
License: MIT AND OFL-1.1
URL: https://github.com/jinghuashang/Hydrogen-Music
Requires: alsa-lib, libX11, libXi, libXcursor, libXrandr, libxkbcommon, libxkbcommon-x11, libglvnd-glx, libglvnd-egl, wayland-libs
Recommends: xdg-desktop-portal, xdg-utils

%description
Native player for local music and NetEase Cloud Music with synchronized lyrics.

%install
mkdir -p "%{buildroot}"
cp -a "%{staging}/usr" "%{buildroot}/"

%files
%{_bindir}/hydrogen-music
%{_datadir}/applications/cn.hydrogen.music.rust.desktop
%{_datadir}/icons/hicolor/256x256/apps/cn.hydrogen.music.rust.png
%license %{_datadir}/doc/hydrogen-music-rust
