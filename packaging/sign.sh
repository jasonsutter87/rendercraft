#!/bin/bash
# Signs the apps of a draft release, so that the ones people have will take it as an update:
#
#   packaging/sign.sh v0.2.0
#
# This is done by hand, on a computer of ours, with a key that is nowhere on GitHub. That's the point of it: with the account,
# or a workflow, someone could put up a release, but no RenderCraft would install it by itself.
#
# The key is made once. Keep a copy of the file, and its password, somewhere else too: without it no update can ever be signed
# for the versions that are out.
#
#   minisign -G -s ~/.minisign/rendercraft.key -p packaging/update.pub      (then commit packaging/update.pub)
set -euo pipefail
cd "$(dirname "$0")/.."
tag=${1:?which release? packaging/sign.sh v0.2.0}
key=${RENDERCRAFT_KEY:-$HOME/.minisign/rendercraft.key}
repo=jasonsutter87/rendercraft
[ -f "$key" ] || { echo "there is no key at $key (see the top of this file)"; exit 1; }
[ "$(gh release view "$tag" -R "$repo" --json isDraft -q .isDraft)" = true ] || { echo "$tag isn't a draft: sign it before it's published"; exit 1; }
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
gh release download "$tag" -R "$repo" -D "$work" -p "RenderCraft-${tag#v}-*" -p SHA256SUMS
rm -f "$work"/*.minisig
(cd "$work" && shasum -a 256 -c SHA256SUMS)
# the three the app updates itself from (src/update.rs, MINE); the AppImage has its own way, with its .zsync
apps=()
for kind in mac.dmg windows.zip linux-x86_64.tar.gz; do
  app="$work/RenderCraft-${tag#v}-$kind"
  [ -f "$app" ] || { echo "there's no $(basename "$app") in $tag"; exit 1; }
  apps+=("$app")
done
for app in "${apps[@]}"; do
  # (the name is signed along: the app looks for its own there, with the version it was told of)
  minisign -S -s "$key" -m "$app" -t "$(basename "$app")"
  minisign -V -q -p packaging/update.pub -m "$app"
done
gh release upload "$tag" -R "$repo" --clobber "$work"/*.minisig
echo "signed. Publish it when it's ready."
