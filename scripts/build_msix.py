#!/usr/bin/env python3
"""Builds the package for the Microsoft Store.

    python scripts/build_msix.py             the package for Partner Center
    python scripts/build_msix.py --layout    only the folder that goes into it

Needs Windows, the engines (scripts/fetch_engines.py), Node and the Windows
SDK. The package has no signature: the Store signs it. It uploads nothing.

To try it on this computer, switch on Developer Mode, and then in PowerShell:

    Add-AppxPackage -Register target\\msstore\\layout\\AppxManifest.xml
"""
import json, os, shutil, subprocess, sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
TAURI = ROOT / "src-tauri"
TARGET = Path(os.environ.get("CARGO_TARGET_DIR", ROOT / "target"))
OUT = TARGET / "msstore"
NEEDED = ["llama/llama-server.exe", "llama/msvcp140.dll", "llama/LICENSE-llama", "goose/goose.exe", "goose/msvcp140.dll", "goose/LICENSE-goose"]


def run(*cmd):
    print("$", " ".join(map(str, cmd)))
    subprocess.run(list(map(str, cmd)), check=True, cwd=ROOT)


def tauri(*args):
    run(shutil.which("npx"), "--yes", "@tauri-apps/cli@2", *args)


def sdk(name: str) -> Path:
    found = sorted((Path(os.environ["ProgramFiles(x86)"]) / "Windows Kits/10/bin").glob(f"10.*/x64/{name}"))
    if not found:
        sys.exit(f"{name} is missing: install the Windows SDK")
    return found[-1]


def icons(to: Path) -> None:
    source, made = TAURI / "icons/icon.png", OUT / "icons"
    tauri("icon", source, "-o", made)
    to.mkdir()
    for name in ("StoreLogo", "Square44x44Logo", "Square150x150Logo"):
        shutil.copy2(made / f"{name}.png", to)
    # Without these, Windows puts a small icon on a plate in the taskbar.
    sizes = (16, 24, 32, 48, 256)
    tauri("icon", source, "-o", made, *(a for s in sizes for a in ("-p", s)))
    for s in sizes:
        for form in ("", "_altform-unplated", "_altform-lightunplated"):
            shutil.copy2(made / f"{s}x{s}.png", to / f"Square44x44Logo.targetsize-{s}{form}.png")


def main() -> None:
    missing = [n for n in NEEDED if not (TAURI / "engines" / n).is_file()]
    if missing:
        sys.exit(f"run scripts/fetch_engines.py first, {missing[0]} is missing")
    config = TAURI / "tauri.msstore.conf.json"
    # The Store wants four numbers and keeps the last one for itself.
    version = json.loads(config.read_text())["version"] + ".0"
    tauri("build", "--no-bundle", "--config", config)

    shutil.rmtree(OUT, ignore_errors=True)
    layout = OUT / "layout"
    layout.mkdir(parents=True)
    shutil.copy2(TARGET / "release/kothar.exe", layout)
    shutil.copy2(ROOT / "LICENSE", layout)
    shutil.copytree(TAURI / "engines", layout / "engines", ignore=shutil.ignore_patterns(".gitkeep", "apple"))
    icons(layout / "Assets")
    manifest = (TAURI / "msstore/AppxManifest.xml").read_text(encoding="utf-8")
    (layout / "AppxManifest.xml").write_text(manifest.replace('"VERSION"', f'"{version}"'), encoding="utf-8")

    settings = OUT / "priconfig.xml"
    run(sdk("makepri.exe"), "createconfig", "/cf", settings, "/dq", "en-US", "/o")
    run(sdk("makepri.exe"), "new", "/pr", layout, "/cf", settings, "/of", layout / "resources.pri", "/mn", layout / "AppxManifest.xml", "/o")
    if "--layout" in sys.argv:
        return
    package = OUT / f"Kothar_{version}_x64.msix"
    run(sdk("makeappx.exe"), "pack", "/o", "/h", "SHA256", "/d", layout, "/p", package)
    print(f"made {package}, {package.stat().st_size / 1e6:.0f} MB")


if __name__ == "__main__":
    main()
