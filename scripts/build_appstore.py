#!/usr/bin/env python3
"""Builds the edition for the Mac App Store: app, signatures and package.

    python3 scripts/build_appstore.py          the package for App Store Connect
    python3 scripts/build_appstore.py --test   a copy that opens on this Mac

Needs a Mac with Apple silicon, the engines (scripts/fetch_engines.py), the
certificates "Apple Distribution" and "3rd Party Mac Developer Installer", and
the provisioning profile in src-tauri/appstore/embedded.provisionprofile. That
one is not in the repository. It uploads nothing. If there are several
certificates, name one in KOTHAR_SIGN, such as its SHA-1.
"""
import os, plistlib, shutil, subprocess, sys
from pathlib import Path

from fetch_engines import build_apple

ROOT = Path(__file__).resolve().parent.parent
TAURI = ROOT / "src-tauri"
STORE = TAURI / "appstore"
TARGET = "aarch64-apple-darwin"
MAGIC = {b"\xcf\xfa\xed\xfe", b"\xca\xfe\xba\xbe"}


def run(*cmd, **kw):
    print("$", " ".join(map(str, cmd)))
    return subprocess.run(list(map(str, cmd)), check=True, cwd=ROOT, **kw)


def sign(path, who, entitlements=None):
    extra = ["--entitlements", entitlements] if entitlements else []
    run("codesign", "--force", "--timestamp=none", "--options", "runtime", "--sign", who, *extra, path)


def main() -> None:
    test = "--test" in sys.argv
    if not (STORE / "embedded.provisionprofile").is_file():
        sys.exit("src-tauri/appstore/embedded.provisionprofile is missing")
    build_apple(ROOT / "apple/kothar-apple.swift", TAURI / "engines/apple")
    run("cargo", "build", "--release", "--target", TARGET, "-p", "kothar-core", "--bin", "kothar-helper")
    (TAURI / "bin").mkdir(exist_ok=True)
    shutil.copy2(ROOT / "target" / TARGET / "release/kothar-helper", TAURI / f"bin/kothar-helper-{TARGET}")
    run("npx", "--yes", "@tauri-apps/cli@2", "build", "--target", TARGET, "--bundles", "app", "--no-sign", "--config", "src-tauri/tauri.appstore.conf.json")

    out = ROOT / "target/appstore"
    out.mkdir(parents=True, exist_ok=True)
    app = out / ("Kothar Test.app" if test else "Kothar.app")
    shutil.rmtree(app, ignore_errors=True)
    shutil.copytree(ROOT / "target" / TARGET / "release/bundle/macos/Kothar.app", app, symlinks=True)
    if (app / "Contents/Resources/engines/goose").exists():
        sys.exit("goose must not be in this edition")

    who, rights = "Apple Distribution", STORE / "app.entitlements"
    if test:
        # The store's signature only opens after a download from the store. The
        # other name keeps the test apart from the data of a real copy.
        who = "Apple Development"
        info = app / "Contents/Info.plist"
        plist = plistlib.loads(info.read_bytes())
        plist["CFBundleIdentifier"] += ".test"
        info.write_bytes(plistlib.dumps(plist))
        (app / "Contents/embedded.provisionprofile").unlink()
        keep = {k: v for k, v in plistlib.loads(rights.read_bytes()).items() if k.startswith("com.apple.security.")}
        rights = out / "test.entitlements"
        rights.write_bytes(plistlib.dumps(keep))
    who = os.environ.get("KOTHAR_SIGN", who)
    # A downloaded profile is marked as such, and Apple refuses that.
    run("xattr", "-cr", app)

    main_program = app / "Contents/MacOS" / plistlib.loads((app / "Contents/Info.plist").read_bytes())["CFBundleExecutable"]
    programs, libraries = [], []
    for f in sorted(app.rglob("*")):
        if f.is_symlink() or not f.is_file() or f == main_program:
            continue
        with f.open("rb") as b:
            if b.read(4) in MAGIC:
                (libraries if ".dylib" in f.name or f.suffix == ".so" else programs).append(f)
    # From the inside out. The libraries need no rights, the programs get the app's.
    for f in libraries:
        sign(f, who)
    for f in programs:
        sign(f, who, STORE / "helper.entitlements")
    sign(app, who, rights)
    run("codesign", "--verify", "--deep", "--strict", "--verbose=2", app)
    print(f"signed {len(programs)} programs and {len(libraries)} libraries")
    if not test:
        run("productbuild", "--component", app, "/Applications", "--sign", "3rd Party Mac Developer Installer", out / "Kothar.pkg")
        print("made", out / "Kothar.pkg")


if __name__ == "__main__":
    main()
