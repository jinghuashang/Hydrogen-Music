#!/usr/bin/env bash
set -euo pipefail

# 三种格式共用同一个安装树，桌面文件名与 eframe 的 app_id 一致。
work=$(mktemp -d)
out="$PWD/out/Hydrogen.Music-$VERSION-linux-x64"
app=cn.hydrogen.music.rust
stage="$work/stage"
bin="$stage/usr/bin/hydrogen-music"
share="$stage/usr/share"
icon="icons/hicolor/256x256/apps/$app.png"
# Debian 和 RPM 均用 ~ 确保同号正式版高于预览版。
version=${VERSION/-preview./~preview.}
mkdir -p out "$share/doc/hydrogen-music-rust" "$share/icons/hicolor/256x256/apps"
install -Dm755 "native/target/$TARGET/release/hydrogen-music" "$bin"
install -Dm644 "native/packaging/$app.desktop" "$share/applications/$app.desktop"
install -m644 LICENSE native/hydrogen/assets/*-OFL.txt "$share/doc/hydrogen-music-rust/"
convert img/icon.png -resize 256x256 "$share/$icon"
desktop-file-validate "$share/applications/$app.desktop"

# 除 ELF 直接依赖外，窗口后端还会按会话动态加载显示和图形库。
deb="$work/debian/hydrogen-music-rust"
mkdir -p "$deb/DEBIAN"
cp -a "$stage/usr" "$deb/"
cat > "$work/debian/control" <<'EOF'
Source: hydrogen-music-rust
Section: sound
Priority: optional
Maintainer: Hydrogen Music contributors <jinghuashang@users.noreply.github.com>

Package: hydrogen-music-rust
Architecture: amd64
Description: Hydrogen Music native desktop player
EOF
deps=$(cd "$work" && dpkg-shlibdeps -O -edebian/hydrogen-music-rust/usr/bin/hydrogen-music)
cat > "$deb/DEBIAN/control" <<EOF
Package: hydrogen-music-rust
Version: $version
Architecture: amd64
Section: sound
Priority: optional
Maintainer: Hydrogen Music contributors <jinghuashang@users.noreply.github.com>
Depends: ${deps#shlibs:Depends=}, libgl1, libegl1, libx11-6, libxi6, libxcursor1, libxrandr2, libxkbcommon0, libxkbcommon-x11-0, libwayland-client0
Recommends: xdg-desktop-portal, xdg-utils
Description: Hydrogen Music native desktop player
EOF
dpkg-deb --root-owner-group --build "$deb" "$out.deb"
dpkg-deb --info "$out.deb"
mkdir "$work/deb-check"
dpkg-deb -x "$out.deb" "$work/deb-check"
cmp "$bin" "$work/deb-check/usr/bin/hydrogen-music"
"$work/deb-check/usr/bin/hydrogen-music" --help

rpmbuild -bb --define "_topdir $work/rpm" --define "staging $stage" \
  --define "package_version $version" native/packaging/hydrogen-music.spec
cp "$work/rpm/RPMS/x86_64/"*.rpm "$out.rpm"
rpm -K --nosignature "$out.rpm"
rpm -qp --requires "$out.rpm"
mkdir "$work/rpm-check"
(cd "$work/rpm-check" && rpm2cpio "$out.rpm" | cpio -id --quiet)
"$work/rpm-check/usr/bin/hydrogen-music" --help

# 固定工具与运行时，构建机不需要挂载 FUSE。
fetch() {
  curl -fsSL --proto '=https' "$1" -o "$work/$2"
  echo "$3  $work/$2" | sha256sum -c -
}
fetch 'https://github.com/AppImage/appimagetool/releases/download/1.9.1/appimagetool-x86_64.AppImage' appimagetool \
  ed4ce84f0d9caff66f50bcca6ff6f35aae54ce8135408b3fa33abfc3cb384eb0
fetch 'https://github.com/AppImage/type2-runtime/releases/download/20251108/runtime-x86_64' runtime \
  2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d
chmod +x "$work/appimagetool"
ln -s usr/bin/hydrogen-music "$stage/AppRun"
ln -s "usr/share/applications/$app.desktop" "$stage/$app.desktop"
ln -s "usr/share/$icon" "$stage/$app.png"
ARCH=x86_64 "$work/appimagetool" --appimage-extract-and-run --runtime-file "$work/runtime" "$stage" "$out.AppImage"
"$out.AppImage" --appimage-extract-and-run --help
