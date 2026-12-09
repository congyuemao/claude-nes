#!/usr/bin/env python3
"""Builds star-basket.nes from source. Needs only Python 3.

    python games/star-basket/build.py           # writes star-basket.nes
    python games/star-basket/build.py --check   # fails if the committed ROM differs
"""
import os
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
from asm6502 import Assembler, AsmError  # noqa: E402

ROM = os.path.join(HERE, "star-basket.nes")


def build():
    subprocess.run([sys.executable, os.path.join(HERE, "gen.py")], check=True)
    asm = Assembler()
    prg = asm.assemble(os.path.join(HERE, "main.s"))
    with open(os.path.join(HERE, "build", "chr.bin"), "rb") as f:
        chr_rom = f.read()
    # iNES: 2 x 16 KiB PRG, 1 x 8 KiB CHR, mapper 0, battery-backed RAM at $6000.
    header = b"NES\x1a" + bytes([2, 1, 0x02, 0x00]) + bytes(8)
    with open(os.path.join(HERE, "build", "star-basket.sym"), "w") as f:
        for name, v in sorted(asm.symbols.items(), key=lambda kv: kv[1]):
            f.write("%04X %s\n" % (v, name))
    used = prg[:0x7FFA].rstrip(b"\xff")
    return header + prg + chr_rom, len(used)


def main():
    try:
        rom, used = build()
    except AsmError as e:
        print("error: %s" % e, file=sys.stderr)
        return 1
    if "--check" in sys.argv:
        with open(ROM, "rb") as f:
            if f.read() != rom:
                print("star-basket.nes is out of date: run python games/star-basket/build.py")
                return 1
        print("star-basket.nes matches its source")
        return 0
    with open(ROM, "wb") as f:
        f.write(rom)
    print("star-basket.nes: %d bytes, program uses about %d of 32768 bytes" % (len(rom), used))
    return 0


if __name__ == "__main__":
    sys.exit(main())
