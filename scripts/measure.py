#!/usr/bin/env python3
"""Prints the installer size, and the app's memory when idle with no model."""
import os, subprocess, sys, time
from pathlib import Path

import psutil

release = Path(__file__).resolve().parent.parent / "target" / "release"
MAX_INSTALLER_MB, MAX_IDLE_MB = 120, 250
bad = False

installers = [*release.glob("bundle/dmg/*.dmg"), *release.glob("bundle/nsis/*.exe")]
if not installers:
    sys.exit("no installer was built")
for f in installers:
    mb = f.stat().st_size / 1e6
    print(f"installer {f.name}: {mb:.0f} MB (target under {MAX_INSTALLER_MB})")
    bad |= mb >= MAX_INSTALLER_MB

mac_app = release / "bundle/macos/Kothar.app/Contents/MacOS/kothar"
app = next((p for p in (mac_app, release / "kothar.exe", release / "kothar") if p.exists()), None)


def web_views() -> set:
    """On a Mac the web view's processes belong to the system, not to the app."""
    return {p.pid for p in psutil.process_iter(["name"]) if "WebKit" in (p.info["name"] or "")}


def memory(pid: int) -> float:
    try:
        info = psutil.Process(pid).memory_info()
        return getattr(info, "private", info.rss) / 1e6 if os.name == "nt" else info.rss / 1e6
    except psutil.Error:
        return 0


before = web_views()
proc = subprocess.Popen([str(app)])
time.sleep(20)
if proc.poll() is not None:
    sys.exit(f"the app closed by itself (exit code {proc.returncode})")
pids = {proc.pid} | {c.pid for c in psutil.Process(proc.pid).children(recursive=True)} | (web_views() - before)
for pid in sorted(pids):
    try:
        print(f"  {memory(pid):6.0f} MB  {psutil.Process(pid).name()}")
    except psutil.Error:
        pass
total = sum(map(memory, pids))
print(f"idle memory: {total:.0f} MB in {len(pids)} processes (target under {MAX_IDLE_MB})")
bad |= total >= MAX_IDLE_MB
proc.terminate()
sys.exit(1 if bad else 0)
