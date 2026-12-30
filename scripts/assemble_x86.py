#!/usr/bin/env python3
"""Assembles OpenH264's x86-64 sources into the objects the build links.

OpenH264's x86 vector code is NASM source. `openh264-sys2/assembled/` holds it
assembled for the three x86-64 object formats, so building the crate needs no
assembler on any host:

    elf64    Linux, Android, the BSDs
    win64    Windows
    macho64  macOS

`assembled/SOURCES` states the digest of the sources the objects were made
from. The build script computes the digest of the sources it finds and refuses
objects made from others, so run this after anything changes an `.asm` file
under `openh264-sys2/upstream/`, and commit what it writes:

    python3 scripts/assemble_x86.py            # writes openh264-sys2/assembled/
    python3 scripts/assemble_x86.py --check    # assembles again and compares

The objects in the repository were made with NASM 3.02. Its output for one
source is the same bytes on every host; another release may choose other
encodings, which `--check` reports as a difference.
"""

import argparse
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

CRATE = Path(__file__).resolve().parents[1] / "openh264-sys2"
CODEC = CRATE / "upstream" / "codec"
ASSEMBLED = CRATE / "assembled"
LIBRARIES = ("common", "processing", "decoder", "encoder")
INCLUDE = "asm_inc.asm"

# The defines of each object format, as upstream's makefiles pass them.
# HAVE_AVX2 is on in upstream's own x86 builds; the build script passes it to
# the C++ sources, whose tables reach the AVX2 routines through it.
FORMATS = {
    "elf64": ("UNIX64", "HAVE_AVX2"),
    "win64": ("WIN64", "HAVE_AVX2"),
    "macho64": ("UNIX64", "PREFIX", "HAVE_AVX2"),
}


def sources() -> list[str]:
    """Every NASM source, as its path under `upstream/codec`, in byte order."""
    return sorted(path.relative_to(CODEC).as_posix() for path in CODEC.rglob("*.asm"))


def digest() -> str:
    """64-bit FNV-1a over each source's path and bytes, carriage returns left
    out. `build.rs` computes the same."""
    value = 0xCBF29CE484222325
    for name in sources():
        for byte in name.encode() + b"\0" + (CODEC / name).read_bytes().replace(b"\r", b"") + b"\0":
            value = ((value ^ byte) * 0x100000001B3) & 0xFFFFFFFFFFFFFFFF
    return f"{value:016x}"


def assemble(nasm: str, out: Path) -> None:
    """Writes every object and the digest of their sources under `out`."""
    for form, defines in FORMATS.items():
        for name in sources():
            if name.endswith(INCLUDE):
                continue
            library = name.split("/", 1)[0]
            assert library in LIBRARIES, name
            target = out / form / library / (Path(name).stem + ".o")
            target.parent.mkdir(parents=True, exist_ok=True)
            assert not target.exists(), f"two sources of {library} are called {Path(name).name}"
            # Run from `upstream/codec`: an object names its source as given.
            subprocess.run(
                [nasm, f"-f{form}", "--reproducible", "-w-all", *(f"-D{d}" for d in defines),
                 "-Icommon/x86/", name, "-o", str(target)],
                cwd=CODEC, check=True)
    (out / "SOURCES").write_text(digest() + "\n", encoding="utf-8")


def files(root: Path) -> dict[str, bytes]:
    return {p.relative_to(root).as_posix(): p.read_bytes() for p in sorted(root.rglob("*")) if p.is_file()}


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--check", action="store_true", help="compare with the committed objects, writing nothing")
    parser.add_argument("--nasm", default="nasm", help="the NASM to run")
    args = parser.parse_args()

    with tempfile.TemporaryDirectory() as scratch:
        made = Path(scratch) / "assembled"
        assemble(args.nasm, made)
        if args.check:
            ours, fresh = files(ASSEMBLED), files(made)
            differ = sorted(name for name in ours.keys() | fresh.keys() if ours.get(name) != fresh.get(name))
            for name in differ:
                print(f"assembled/{name} is not what the sources assemble to")
            print(f"{len(fresh)} files, {len(differ)} differ")
            return 1 if differ else 0
        if ASSEMBLED.exists():
            shutil.rmtree(ASSEMBLED)
        shutil.copytree(made, ASSEMBLED)
    print(f"wrote {ASSEMBLED}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
