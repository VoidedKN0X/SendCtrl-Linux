#!/bin/sh
# Builds the phone release tarball: SendCtrl-Linux-<version>-aarch64-alpine.tar.gz
# (sendctrl, icon, desktop entry, LICENSE, install.sh). "Open with" is written by the app when turned on.
set -eu
cd "$(dirname "$0")/.."
V=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
sh scripts/build-phone.sh --release
R=target/release-pkg/SendCtrl-Linux-$V-aarch64-alpine
rm -rf "$R"; mkdir -p "$R"
cp target/aarch64-unknown-linux-musl/release/sendctrl "$R/"
cp data/com.vknxworks.SendCtrl.desktop data/com.vknxworks.SendCtrl.metainfo.xml data/icons/com.vknxworks.SendCtrl.png LICENSE "$R/"
cp scripts/install.sh "$R/install.sh"
chmod +x "$R/install.sh" "$R/sendctrl"
tar -czf "$R.tar.gz" -C target/release-pkg "$(basename "$R")"
sha256sum "$R.tar.gz" | sed 's# .*/#  #' > "$R.tar.gz.sha256"
echo "$R.tar.gz"
