#!/bin/bash
# RenderCraft.app in a .dmg: packaging/mac.sh [targets...]  (this Mac's own kind if you don't say)
set -euo pipefail
cd "$(dirname "$0")/.."
export MACOSX_DEPLOYMENT_TARGET=12.0
v=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
[ $# -gt 0 ] || set -- "$(rustc -vV | sed -n 's/^host: //p')"
bins=()
for t in "$@"; do
  cargo build --release --locked --target "$t"
  bins+=("target/$t/release/rendercraft")
done
rm -rf dist/mac && mkdir -p dist/mac/RenderCraft.app/Contents/{MacOS,Resources}
app=dist/mac/RenderCraft.app/Contents
lipo -create "${bins[@]}" -output "$app/MacOS/rendercraft"
strip -x "$app/MacOS/rendercraft"
cp packaging/icon.icns "$app/Resources/"
cp LICENSE "$app/Resources/"
python3 packaging/notices.py > "$app/Resources/NOTICES.txt"
cat > "$app/Info.plist" <<XML
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleName</key><string>RenderCraft</string>
<key>CFBundleIdentifier</key><string>com.sketchcraft.rendercraft</string>
<key>CFBundleExecutable</key><string>rendercraft</string>
<key>CFBundleIconFile</key><string>icon</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleShortVersionString</key><string>$v</string>
<key>CFBundleVersion</key><string>$v</string>
<key>LSMinimumSystemVersion</key><string>$MACOSX_DEPLOYMENT_TARGET</string>
<key>LSApplicationCategoryType</key><string>public.app-category.graphics-design</string>
<key>NSHighResolutionCapable</key><true/>
</dict></plist>
XML
# signed by nobody in particular: enough to run, not enough for macOS to open it without asking
codesign --force --sign - dist/mac/RenderCraft.app
codesign --verify --strict dist/mac/RenderCraft.app
ln -s /Applications dist/mac/Applications
hdiutil create -quiet -ov -volname RenderCraft -srcfolder dist/mac -format UDZO "dist/RenderCraft-$v-mac.dmg"
echo "dist/RenderCraft-$v-mac.dmg"
