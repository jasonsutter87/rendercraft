#!/usr/bin/env bash
# Windows: the shader compiler built into the program (DXC, see Cargo.toml) comes as a library that the
# mach-dxcompiler-rs build script downloads, unchecked. This checks that what it downloaded, and so what was
# linked in, is the one we looked at. Run it after the build: bash packaging/dxc/check.sh
set -euo pipefail
# mach-dxcompiler release 2024.11.22+284d956.1, x86_64-windows-msvc
known="cc3ae4ede81cc0d9c212420c97d6c98a580acf116acbf1d62caed6f3fd1b1b16  ReleaseFast_lib (static CRT, the release)
b5e1a7dd3c2d57e1ac27a357003b39d1c58ecdac3d548aca0ef4127f2833d2e1  ReleaseFast_Dynamic_lib (the tests)"
found=0
while IFS= read -r -d '' f; do
  sum=$( (sha256sum "$f" 2>/dev/null || shasum -a 256 "$f") | cut -d' ' -f1)
  grep -q "^$sum " <<<"$known" || { echo "the DXC library at $f is not one we know ($sum): don't ship this"; exit 1; }
  echo "DXC ok: $(grep "^$sum " <<<"$known" | cut -d' ' -f3-)"
  found=1
done < <(find target -path '*mach-dxcompiler-rs-*/out/machdxcompiler.tar.gz' -print0)
[ "$found" = 1 ] || { echo "no DXC library in target/: was the program built for Windows, with static-dxc?"; exit 1; }
