#!/usr/bin/env python3
"""Downloads the pinned llama.cpp and goose builds into src-tauri/engines.

On a Mac it also builds the small Apple Intelligence program from apple/. On
Windows it adds Microsoft's C++ runtime, which both engines need and a new
computer does not have.

Every file is checked against the SHA-256 below before it is unpacked. To
update a version, change it here together with its hashes.
"""
import hashlib, io, os, platform, shutil, subprocess, sys, tarfile, urllib.request, zipfile
from pathlib import Path

LLAMA, GOOSE = "b13837", "v1.64.0"
LLAMA_URL = f"https://github.com/ggml-org/llama.cpp/releases/download/{LLAMA}/llama-{LLAMA}-bin-"
GOOSE_URL = f"https://github.com/aaif-goose/goose/releases/download/{GOOSE}/goose-"
FILES = {
    "Darwin-arm64": [
        ("llama", LLAMA_URL + "macos-arm64.tar.gz", "b43bb212f0c573e2912521107c1ab6cabb42ea26773da54722c3e62f9c7b2814"),
        ("goose", GOOSE_URL + "aarch64-apple-darwin.tar.bz2", "b9bd8c8618e0d3d09786c541f80fca02b20e05e1b62b938f3d8d558f0ebbca4c"),
    ],
    "Windows-AMD64": [
        ("llama", LLAMA_URL + "win-vulkan-x64.zip", "ec871399ee85e862c5c4062e423d11ecbaeefb13707724241fae65d44aad5ccd"),
        ("goose", GOOSE_URL + "x86_64-pc-windows-msvc.zip", "a02da1200886369806c601bc0772acfdd8da6814d20b936a6ff3928b6537ba60"),
    ],
    "Linux-x86_64": [
        ("llama", LLAMA_URL + "ubuntu-x64.tar.gz", "48f38fdb05d9a7e254c964e8512859e51a319608142fdfeba648a1df0e116be7"),
        ("goose", GOOSE_URL + "x86_64-unknown-linux-gnu.tar.bz2", "60d18abe7a93a38b4986192e317e11346761c4d25a5bd6faf831a1fc3246f4ad"),
    ],
}

# The licenses ask to come along, and not every download has its own.
LICENSES = {
    "llama": (f"https://raw.githubusercontent.com/ggml-org/llama.cpp/{LLAMA}/LICENSE", "94f29bbed6a22c35b992c5c6ebf0e7c92f13b836b90f36f461c9cf2f0f1d010d"),
    "goose": (f"https://raw.githubusercontent.com/aaif-goose/goose/{GOOSE}/LICENSE", "44459b86c2e96fdbfd8a6b5c33d30d4b04b5293fcb2ec96fe4dcc4e0f90b8962"),
}
RUNTIME = ("msvcp140.dll", "vcruntime140.dll", "vcruntime140_1.dll")


def wanted(engine: str, name: str) -> bool:
    """The server and its libraries. The other llama.cpp programs stay out."""
    if engine == "goose":
        return name in ("goose", "goose.exe")
    if name in ("llama-server", "llama-server.exe") or name.startswith("LICENSE"):
        return True
    library = ".dylib" in name or ".so" in name or name.endswith(".dll")
    # ggml-rpc runs models on other computers, which Kothar does not do, but
    # llama.cpp's own libraries are linked to it on some systems.
    return library


def unpack(engine: str, url: str, data: bytes, out: Path) -> None:
    if url.endswith(".zip"):
        with zipfile.ZipFile(io.BytesIO(data)) as z:
            for info in z.infolist():
                name = Path(info.filename).name
                if not info.is_dir() and wanted(engine, name):
                    (out / name).write_bytes(z.read(info))
        return
    links = {}
    with tarfile.open(fileobj=io.BytesIO(data)) as t:
        for m in t.getmembers():
            name = Path(m.name).name
            if not wanted(engine, name):
                continue
            if m.issym():
                links[name] = Path(m.linkname).name
            elif m.isfile():
                (out / name).write_bytes(t.extractfile(m).read())
                (out / name).chmod(0o755)
    # Installers do not keep links, so keep one real file under the name the
    # programs ask for (libllama.1.dylib) and leave out the other names.
    for name in list(links):
        target = name
        while target in links:
            target = links[target]
        if (out / target).exists():
            shutil.copy2(out / target, out / name)
    asked = {n for n in links if links[n] not in links}
    for name in links:
        real = links[name]
        while real in links:
            real = links[real]
        if name not in asked:
            (out / name).unlink(missing_ok=True)
        (out / real).unlink(missing_ok=True)


def build_apple(source: Path, out: Path) -> None:
    """Needs Xcode or its command line tools, with the macOS 26 SDK or later."""
    out.mkdir(parents=True, exist_ok=True)
    subprocess.run(["swiftc", "-O", "-parse-as-library", "-target", "arm64-apple-macos26.0",
                    "-o", str(out / "kothar-apple"), str(source)], check=True)
    print("  apple: built")


def add_runtime(out: Path) -> None:
    """Copies the files that Visual Studio has for passing on with an app."""
    studio = Path(os.environ["ProgramFiles(x86)"]) / "Microsoft Visual Studio"
    where = subprocess.run([studio / "Installer/vswhere.exe", "-products", "*", "-latest", "-property", "installationPath"],
                           check=True, capture_output=True, text=True).stdout.strip()
    found = sorted(Path(where).glob("VC/Redist/MSVC/*/x64/Microsoft.VC*.CRT"))
    if not found:
        sys.exit("Visual Studio's C++ runtime is missing: install the C++ build tools")
    for name in RUNTIME:
        shutil.copy2(found[-1] / name, out / name)


def get(url: str, want: str) -> bytes:
    print("getting", url)
    with urllib.request.urlopen(url) as r:
        data = r.read()
    got = hashlib.sha256(data).hexdigest()
    if got != want:
        sys.exit(f"wrong SHA-256 for {url}\n  expected {want}\n  got      {got}")
    return data


def main() -> None:
    key = f"{platform.system()}-{platform.machine()}"
    if key not in FILES:
        sys.exit(f"no engines for {key}. Kothar supports: {', '.join(FILES)}")
    root = Path(__file__).resolve().parent.parent / "src-tauri" / "engines"
    if platform.system() == "Darwin":
        build_apple(root.parent.parent / "apple" / "kothar-apple.swift", root / "apple")
    for engine, url, want in FILES[key]:
        data = get(url, want)
        out = root / engine
        shutil.rmtree(out, ignore_errors=True)
        out.mkdir(parents=True)
        unpack(engine, url, data, out)
        (out / f"LICENSE-{engine}").write_bytes(get(*LICENSES[engine]))
        if platform.system() == "Windows":
            add_runtime(out)
        size = sum(f.stat().st_size for f in out.iterdir())
        print(f"  {engine}: {len(list(out.iterdir()))} files, {size / 1e6:.0f} MB")


if __name__ == "__main__":
    main()
