#!/bin/bash
# The .deb and the .rpm, from what is in dist/rendercraft (the same files as in the .tar.gz): packaging/linux.sh
# What's in them is in packaging/linux.yaml. Try them with packaging/try-linux.sh.
set -euo pipefail
cd "$(dirname "$0")/.."
VERSION=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
export VERSION
rm -rf dist/linux && mkdir -p dist/linux
echo deb > dist/linux/deb
echo rpm > dist/linux/rpm
# (what is said there about AppImages is for the AppImage)
sed '/^#/d; /^X-AppImage/d' packaging/rendercraft.desktop > dist/linux/rendercraft.desktop
# nfpm, pinned to a release and checked against its published hash (NFPM: one that you have already)
if [ -z "${NFPM:-}" ]; then
  curl -fsSL https://github.com/goreleaser/nfpm/releases/download/v2.48.0/nfpm_2.48.0_Linux_x86_64.tar.gz -o dist/linux/nfpm.tar.gz
  echo "6d7f9a28b2f397934403950fcbba83f598b08d02edbe79a0815b3b4897341750  dist/linux/nfpm.tar.gz" | sha256sum -c -
  tar -xzf dist/linux/nfpm.tar.gz -C dist/linux nfpm
  NFPM=dist/linux/nfpm
fi
for kind in deb rpm; do
  "$NFPM" package -f packaging/linux.yaml -p "$kind" -t "dist/RenderCraft-$VERSION-linux-x86_64.$kind"
done
