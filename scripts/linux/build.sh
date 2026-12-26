#!/usr/bin/env bash
# Runs inside the image of scripts/linux/Containerfile, started by package.sh.
# /src is the project (read-only), /work keeps the build between runs, /out receives the packages.
set -euo pipefail

mkdir -p /work
tar -C /src --exclude=./.git --exclude=./node_modules --exclude=./dist --exclude=./release --exclude=./src-tauri/target -cf - . | tar -C /work -xf -
cd /work

# Error messages contain the path of every source file. These keep the build folder out of them.
export RUSTFLAGS="--remap-path-prefix=/root/.cargo/registry/src=crates --remap-path-prefix=/work=libre-tv-tools"
# Containers have no FUSE, which the AppImage tools would otherwise need.
export APPIMAGE_EXTRACT_AND_RUN=1

pnpm install --frozen-lockfile --silent
rm -rf src-tauri/target/release/bundle
pnpm tauri build

bundle=src-tauri/target/release/bundle
cp "$bundle"/deb/*.deb "$bundle"/rpm/*.rpm "$bundle"/appimage/*.AppImage /out/
