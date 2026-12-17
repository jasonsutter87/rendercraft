"""The licences of everything that goes into the program: python3 packaging/notices.py > NOTICES.txt"""
import json, subprocess, sys
from pathlib import Path
sys.stdout.reconfigure(encoding="utf-8", newline="\n")
root = Path(__file__).parent.parent
meta = json.loads(subprocess.run(["cargo", "metadata", "--format-version", "1", "--locked"], cwd=root, check=True, capture_output=True).stdout)
print("RenderCraft is made with the work below.\n")
print("The .mp4 files are H.264, a patented format. The licences below are for code, and give no rights to patents held by\nothers. If you take that part into something of your own, the risk and any fees are yours.\n\nWhat writes them isn't in here: RenderCraft fetches it from Cisco the first time you save one. These are its terms:\n")
print((root / "assets/OpenH264-BINARY_LICENSE.txt").read_text(encoding="utf-8"))
print((root / "assets/CREDITS.md").read_text(encoding="utf-8"))
print((root / "assets/HankenGrotesk-OFL.txt").read_text(encoding="utf-8"))
for f in ("NOTICE.md", "LICENSE.txt"):
    print((root / "src/denoise" / f).read_text(encoding="utf-8"))
for p in sorted(meta["packages"], key=lambda p: p["name"]):
    if p["id"] == meta["resolve"]["root"]:
        continue
    print("=" * 80 + f"\n{p['name']} {p['version']} ({p['license'] or 'see below'}) {p['repository'] or ''}\n")
    home = Path(p["manifest_path"]).parent
    # (openh264 has the licence of what it's made from in there)
    for f in sorted(home.iterdir()) + sorted((home / "upstream").glob("*")):
        if f.is_file() and f.name.upper().startswith(("LICENSE", "LICENCE", "COPYING", "NOTICE")):
            print(f.read_text(encoding="utf-8", errors="replace") + "\n")
