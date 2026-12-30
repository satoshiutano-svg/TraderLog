#!/usr/bin/env bash
# Build the TraderLog Linux .deb package.
#
#   ./package-deb.sh
#
# Rebuilds the brand icons and the release binary, stages a Debian package tree
# (binary, desktop entry, hicolor icons, AppStream metainfo, docs), and writes
#   dist/traderlog_<version>_<arch>.deb
#
# Install with:  sudo apt install ./dist/traderlog_<version>_<arch>.deb
set -euo pipefail
cd "$(dirname "$0")"
ROOT="$PWD"

export PATH="$HOME/.cargo/bin:$PATH"

VERSION="$(awk -F'"' '/^version = / { print $2; exit }' Cargo.toml)"
ARCH="$(dpkg --print-architecture)"
PKG="traderlog"
STAGE="$ROOT/target/deb/${PKG}_${VERSION}_${ARCH}"
DEB="$ROOT/dist/${PKG}_${VERSION}_${ARCH}.deb"
BUILD_LOG="$ROOT/target/deb/build.log"

[[ -n "$VERSION" ]] || { echo "FAIL could not read version from Cargo.toml"; exit 1; }

step() { printf '\n==> %s\n' "$*"; }

step "1/5 brand icons (scripts/make_icon.py)"
python3 "$ROOT/scripts/make_icon.py" | tail -n 3

step "2/5 release binary (build.sh)"
mkdir -p "$ROOT/target/deb" "$ROOT/dist"
if ! "$ROOT/build.sh" --offline >"$BUILD_LOG" 2>&1; then
  cat "$BUILD_LOG"
  echo "FAIL cargo build --release"
  exit 1
fi
tail -n 1 "$BUILD_LOG"
BIN="$ROOT/target/release/traderlog"
[[ -x "$BIN" ]] || { echo "FAIL $BIN missing"; exit 1; }

if command -v desktop-file-validate >/dev/null 2>&1; then
  desktop-file-validate "$ROOT/packaging/traderlog.desktop"
fi

step "3/5 stage package tree"
rm -rf "$STAGE"
install -d -m 0755 \
  "$STAGE/DEBIAN" \
  "$STAGE/usr/bin" \
  "$STAGE/usr/share/applications" \
  "$STAGE/usr/share/metainfo" \
  "$STAGE/usr/share/doc/$PKG" \
  "$STAGE/usr/share/icons/hicolor/scalable/apps"

install -m 0755 "$BIN" "$STAGE/usr/bin/$PKG"
install -m 0644 "$ROOT/packaging/traderlog.desktop" "$STAGE/usr/share/applications/$PKG.desktop"
install -m 0644 "$ROOT/packaging/io.traderlog.TraderLog.metainfo.xml" \
  "$STAGE/usr/share/metainfo/io.traderlog.TraderLog.metainfo.xml"
install -m 0644 "$ROOT/packaging/copyright" "$STAGE/usr/share/doc/$PKG/copyright"
install -m 0644 "$ROOT/README.md" "$STAGE/usr/share/doc/$PKG/README.md"
gzip -9nc "$ROOT/packaging/changelog.Debian" > "$STAGE/usr/share/doc/$PKG/changelog.Debian.gz"
chmod 0644 "$STAGE/usr/share/doc/$PKG/changelog.Debian.gz"

for size in 16 24 32 48 64 128 256 512; do
  icon_dir="$STAGE/usr/share/icons/hicolor/${size}x${size}/apps"
  install -d -m 0755 "$icon_dir"
  install -m 0644 "$ROOT/assets/icons/traderlog-$size.png" "$icon_dir/traderlog.png"
done
install -m 0644 "$ROOT/assets/icons/traderlog.svg" \
  "$STAGE/usr/share/icons/hicolor/scalable/apps/traderlog.svg"

step "4/5 control metadata"
INSTALLED_SIZE="$(du -sk "$STAGE/usr" | cut -f1)"
cat > "$STAGE/DEBIAN/control" <<EOF
Package: $PKG
Version: $VERSION
Architecture: $ARCH
Maintainer: Ulfat Khan <trader@local>
Installed-Size: $INSTALLED_SIZE
Depends: libc6, libgcc-s1
Section: office
Priority: optional
Homepage: https://github.com/satoshiutano-svg/TraderLog
Description: local-first trading journal
 TraderLog is a fast, private trading journal for your desktop. Log your
 trades, review your equity curve, tag setups and keep a daily journal —
 everything is stored in a single SQLite file on your PC.
 .
 No account, no subscription, no telemetry, no browser.
EOF
chmod 0644 "$STAGE/DEBIAN/control"
(cd "$STAGE" && find usr -type f -print0 | sort -z | xargs -0 md5sum > DEBIAN/md5sums)
chmod 0644 "$STAGE/DEBIAN/md5sums"

step "5/5 build .deb (fakeroot + dpkg-deb)"
rm -f "$DEB"
fakeroot -- bash -c '
  set -euo pipefail
  chown -R root:root "$1"
  dpkg-deb --root-owner-group --build "$1" "$2" >/dev/null
' _ "$STAGE" "$DEB"

echo "PASS  $DEB"
echo "      $(du -h "$DEB" | cut -f1)  sha256 $(sha256sum "$DEB" | cut -d' ' -f1)"
echo "      install: sudo apt install $DEB"
