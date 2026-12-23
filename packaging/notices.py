"""The licences of everything that goes into the program: python3 packaging/notices.py > NOTICES.txt"""
import json, subprocess, sys
from pathlib import Path
sys.stdout.reconfigure(encoding="utf-8", newline="\n")
root = Path(__file__).parent.parent
meta = json.loads(subprocess.run(["cargo", "metadata", "--format-version", "1", "--locked"], cwd=root, check=True, capture_output=True).stdout)
print("RenderCraft is made with the work below.\n")
print("Films are saved as AV1 or H.264. H.264 is a patented format, but RenderCraft carries no encoder for it: it uses the\none your operating system already provides, so there is nothing for it here. AV1 is patent-free, encoded by rav1e,\nwhich is built in and whose licence is among those below. The licences here are for code and give no rights to\nanyone's patents. If you take H.264 output into something of your own, the risk and any fees are yours.\n")
print((root / "assets/CREDITS.md").read_text(encoding="utf-8"))
print((root / "assets/HankenGrotesk-OFL.txt").read_text(encoding="utf-8"))
for f in ("NOTICE.md", "LICENSE.txt"):
    print((root / "src/denoise" / f).read_text(encoding="utf-8"))
print("=" * 80 + "\nDirectX Shader Compiler (built into the Windows program, from the mach-dxcompiler build) https://github.com/microsoft/DirectXShaderCompiler\n")
for f in ("LICENSE-LLVM.txt", "LICENSE-MIT.txt"):
    print((root / "packaging/dxc" / f).read_text(encoding="utf-8") + "\n")
for p in sorted(meta["packages"], key=lambda p: p["name"]):
    if p["id"] == meta["resolve"]["root"]:
        continue
    print("=" * 80 + f"\n{p['name']} {p['version']} ({p['license'] or 'see below'}) {p['repository'] or ''}\n")
    home = Path(p["manifest_path"]).parent
    for f in sorted(home.iterdir()) + sorted((home / "upstream").glob("*")) + sorted((home / "quickjs").glob("LICENSE*")):
        if f.is_file() and f.name.upper().startswith(("LICENSE", "LICENCE", "COPYING", "NOTICE")):
            print(f.read_text(encoding="utf-8", errors="replace") + "\n")
