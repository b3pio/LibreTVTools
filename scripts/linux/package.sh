#!/usr/bin/env bash
# Builds the Linux downloads into release/: .deb, .rpm, .pkg.tar.zst and .AppImage.
# Needs podman or docker, on any distribution.
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
engine="$(command -v podman || command -v docker)" || { echo "Install podman or docker first."; exit 1; }
mkdir -p "$root/release"

image() {
  "$engine" build -q -t "$1" -f "$root/scripts/linux/$2" "$root/scripts/linux"
}
image libre-tv-tools-build Containerfile &
build=$!
image libre-tv-tools-arch Containerfile.arch &
arch=$!
wait "$build"
wait "$arch"

"$engine" run --rm \
  -v "$root:/src:ro" \
  -v "$root/release:/out" \
  -v libre-tv-tools-work:/work \
  -v libre-tv-tools-cargo:/root/.cargo/registry \
  -v libre-tv-tools-cache:/root/.cache \
  libre-tv-tools-build bash /src/scripts/linux/build.sh

"$engine" run --rm \
  -v "$root/release:/out" \
  -v libre-tv-tools-work:/work:ro \
  libre-tv-tools-arch bash -c '
    set -euo pipefail
    cp -r /work/src-tauri/target/release/bundle/pacman /home/build/pkg
    chown -R build /home/build/pkg
    cd /home/build/pkg
    runuser -u build -- env PACKAGER="Libre TV Tools <packages@libretvtools.invalid>" makepkg --nodeps --noconfirm
    cp ./*.pkg.tar.zst /out/'

# Rootless podman already writes as the calling user.
if [ "$(basename "$engine")" = docker ]; then
  "$engine" run --rm -v "$root/release:/out" libre-tv-tools-arch chown -R "$(id -u):$(id -g)" /out
fi

ls -lh "$root/release"
