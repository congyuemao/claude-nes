#!/usr/bin/env python3
"""A small two-pass 6502 assembler, written for the Star Basket sample game.

It needs nothing but Python, so the game can be rebuilt anywhere.

Syntax is a small subset of ca65's. Each line holds one statement. `;` starts
a comment. Labels are `name:`, plus local `@name:` labels scoped to the
previous global label. Constants are `NAME = expr`. Directives:
  .org expr            move the program counter forward, padding with $FF
  .byte a, "text", ... .word a, b, ...
  .incbin "file"       .include "file"
  .zp name[, size]     allocate zero-page RAM (from $00)
  .ram name[, size]    allocate RAM (from $0300)
  .assert expr, "message"
Expressions accept $hex, %bin, decimal and 'c' numbers, symbols, the binary
operators + - * / & | ^ << >>, parentheses, unary - and ~, and a leading
< (low byte) or > (high byte).
"""
import os
import re
import sys


class AsmError(Exception):
    pass


ALU = ("imm", "zp", "zpx", "abs", "absx", "absy", "indx", "indy")


def alu(base, store=False):
    modes = dict(zip(ALU, (base + o for o in (0x09, 0x05, 0x15, 0x0D, 0x1D, 0x19, 0x01, 0x11))))
    if store:
        del modes["imm"]
    return modes


def shift(base):
    return {"acc": base + 0x0A, "zp": base + 0x06, "zpx": base + 0x16, "abs": base + 0x0E, "absx": base + 0x1E}


OPS = {
    "ORA": alu(0x00), "AND": alu(0x20), "EOR": alu(0x40), "ADC": alu(0x60),
    "STA": alu(0x80, store=True), "LDA": alu(0xA0), "CMP": alu(0xC0), "SBC": alu(0xE0),
    "ASL": shift(0x00), "ROL": shift(0x20), "LSR": shift(0x40), "ROR": shift(0x60),
    "BIT": {"zp": 0x24, "abs": 0x2C},
    "CPX": {"imm": 0xE0, "zp": 0xE4, "abs": 0xEC},
    "CPY": {"imm": 0xC0, "zp": 0xC4, "abs": 0xCC},
    "DEC": {"zp": 0xC6, "zpx": 0xD6, "abs": 0xCE, "absx": 0xDE},
    "INC": {"zp": 0xE6, "zpx": 0xF6, "abs": 0xEE, "absx": 0xFE},
    "JMP": {"abs": 0x4C, "ind": 0x6C},
    "JSR": {"abs": 0x20},
    "LDX": {"imm": 0xA2, "zp": 0xA6, "zpy": 0xB6, "abs": 0xAE, "absy": 0xBE},
    "LDY": {"imm": 0xA0, "zp": 0xA4, "zpx": 0xB4, "abs": 0xAC, "absx": 0xBC},
    "STX": {"zp": 0x86, "zpy": 0x96, "abs": 0x8E},
    "STY": {"zp": 0x84, "zpx": 0x94, "abs": 0x8C},
}
for name, code in {"BPL": 0x10, "BMI": 0x30, "BVC": 0x50, "BVS": 0x70,
                   "BCC": 0x90, "BCS": 0xB0, "BNE": 0xD0, "BEQ": 0xF0}.items():
    OPS[name] = {"rel": code}
for name, code in {"BRK": 0x00, "CLC": 0x18, "CLD": 0xD8, "CLI": 0x58, "CLV": 0xB8,
                   "DEX": 0xCA, "DEY": 0x88, "INX": 0xE8, "INY": 0xC8, "NOP": 0xEA,
                   "PHA": 0x48, "PHP": 0x08, "PLA": 0x68, "PLP": 0x28, "RTI": 0x40,
                   "RTS": 0x60, "SEC": 0x38, "SED": 0xF8, "SEI": 0x78, "TAX": 0xAA,
                   "TAY": 0xA8, "TSX": 0xBA, "TXA": 0x8A, "TXS": 0x9A, "TYA": 0x98}.items():
    OPS[name] = {"imp": code}

SIZE = {"imp": 1, "acc": 1, "imm": 2, "zp": 2, "zpx": 2, "zpy": 2, "indx": 2, "indy": 2,
        "rel": 2, "abs": 3, "absx": 3, "absy": 3, "ind": 3}
TOKEN = re.compile(r"\s*(\$[0-9A-Fa-f]+|%[01]+|\d+|'.'|[A-Za-z_@][\w@]*|<<|>>|[-+*/&|^~()])")


def strip_comment(line):
    quote = None
    for i, ch in enumerate(line):
        if quote:
            if ch == quote:
                quote = None
        elif ch in "\"'":
            if ch == "'" and i + 2 < len(line) and line[i + 2] == "'":
                quote = "'"
            elif ch == '"':
                quote = '"'
        elif ch == ";":
            return line[:i]
    return line


def split_args(text):
    args, depth, quote, cur = [], 0, None, ""
    for ch in text:
        if quote:
            cur += ch
            if ch == quote:
                quote = None
            continue
        if ch == '"':
            quote = ch
        elif ch == "(":
            depth += 1
        elif ch == ")":
            depth -= 1
        elif ch == "," and depth == 0:
            args.append(cur.strip())
            cur = ""
            continue
        cur += ch
    if cur.strip():
        args.append(cur.strip())
    return args


class Assembler:
    def __init__(self):
        self.symbols = {}
        self.decisions = {}

    def value(self, expr, strict):
        s = expr.strip()
        post = None
        if s.startswith("<"):
            post, s = 0xFF, s[1:]
        elif s.startswith(">"):
            post, s = 0xFF00, s[1:]
        out, pos, s = [], 0, s.strip()
        while pos < len(s):
            m = TOKEN.match(s, pos)
            if not m:
                raise AsmError("bad expression: " + expr)
            tok, pos = m.group(1), m.end()
            if tok[0] == "$":
                out.append(str(int(tok[1:], 16)))
            elif tok[0] == "%":
                out.append(str(int(tok[1:], 2)))
            elif tok[0].isdigit():
                out.append(tok)
            elif tok[0] == "'":
                out.append(str(ord(tok[1])))
            elif tok[0].isalpha() or tok[0] in "_@":
                name = self.scope + tok if tok[0] == "@" else tok
                if name not in self.symbols:
                    if strict:
                        raise AsmError("undefined symbol: " + tok)
                    return None
                out.append(str(self.symbols[name]))
            else:
                out.append("//" if tok == "/" else tok)
        try:
            v = eval(" ".join(out), {"__builtins__": {}})
        except Exception as e:
            raise AsmError("bad expression: %s (%s)" % (expr, e))
        if post == 0xFF:
            v &= 0xFF
        elif post == 0xFF00:
            v = (v >> 8) & 0xFF
        return v

    def define(self, name, value):
        old = self.symbols.get(name)
        if self.final and old is not None and old != value:
            raise AsmError("symbol %s changed between passes (%d -> %d)" % (name, old, value))
        if name in self.pass_defs:
            raise AsmError("duplicate symbol: " + name)
        self.pass_defs.add(name)
        self.symbols[name] = value

    def emit(self, *values):
        for v in values:
            if self.final:
                if not 0x8000 <= self.pc <= 0xFFFF:
                    raise AsmError("code outside $8000-$FFFF at $%04X" % self.pc)
                self.image[self.pc - 0x8000] = v & 0xFF
            self.pc += 1

    def run_pass(self, path, final):
        self.final, self.pc, self.scope, self.index = final, 0x8000, "", 0
        self.zp_next, self.ram_next, self.pass_defs = 0x00, 0x0300, set()
        self.image = bytearray([0xFF]) * 0x8000
        self.source(path)

    def source(self, path):
        with open(path, encoding="utf-8") as f:
            lines = f.read().splitlines()
        for number, raw in enumerate(lines, 1):
            try:
                self.statement(strip_comment(raw).strip(), os.path.dirname(path))
            except AsmError as e:
                raise AsmError("%s:%d: %s\n    %s" % (path, number, e, raw.strip())) from None

    def statement(self, text, base):
        m = re.match(r"([A-Za-z_@][\w@]*):\s*", text)
        if m:
            name = m.group(1)
            if name[0] == "@":
                name = self.scope + name
            else:
                self.scope = name
            self.define(name, self.pc)
            text = text[m.end():]
        if not text:
            return
        m = re.fullmatch(r"([A-Za-z_]\w*)\s*=\s*(.+)", text)
        if m:
            v = self.value(m.group(2), True)
            self.define(m.group(1), v)
            return
        if text[0] == ".":
            self.directive(text, base)
            return
        m = re.fullmatch(r"([A-Za-z]{3})(?:\s+(.*))?", text)
        if not m or m.group(1).upper() not in OPS:
            raise AsmError("unknown statement")
        self.instruction(m.group(1).upper(), (m.group(2) or "").strip())

    def directive(self, text, base):
        name, _, rest = text.partition(" ")
        name, rest = name.lower(), rest.strip()
        args = split_args(rest)
        if name == ".org":
            target = self.value(rest, True)
            if target < self.pc:
                raise AsmError(".org $%04X is behind the program counter $%04X" % (target, self.pc))
            while self.pc < target:
                self.emit(0xFF)
        elif name == ".byte":
            for a in args:
                if a.startswith('"'):
                    self.emit(*a[1:-1].encode("ascii"))
                else:
                    v = self.value(a, self.final)
                    if v is not None and not -128 <= v <= 255:
                        raise AsmError("byte out of range: " + a)
                    self.emit(v or 0)
        elif name == ".word":
            for a in args:
                v = self.value(a, self.final) or 0
                self.emit(v & 0xFF, v >> 8)
        elif name == ".incbin":
            with open(os.path.join(base, args[0].strip('"')), "rb") as f:
                self.emit(*f.read())
        elif name == ".include":
            self.source(os.path.join(base, args[0].strip('"')))
        elif name in (".zp", ".ram"):
            size = self.value(args[1], True) if len(args) > 1 else 1
            if name == ".zp":
                self.define(args[0], self.zp_next)
                self.zp_next += size
                if self.zp_next > 0x100:
                    raise AsmError("zero page is full")
            else:
                self.define(args[0], self.ram_next)
                self.ram_next += size
                if self.ram_next > 0x800:
                    raise AsmError("RAM is full")
        elif name == ".assert":
            if self.final and not self.value(args[0], True):
                raise AsmError("assertion failed: " + (args[1] if len(args) > 1 else args[0]))
        else:
            raise AsmError("unknown directive " + name)

    def instruction(self, mn, operand):
        modes = OPS[mn]
        key = self.index
        self.index += 1
        expr = None
        if operand == "" or operand.upper() == "A":
            mode = "imp" if "imp" in modes else "acc"
        elif operand.startswith("#"):
            mode, expr = "imm", operand[1:]
        elif re.fullmatch(r"\((.+),\s*[xX]\s*\)", operand):
            mode, expr = "indx", operand[1:operand.rindex(",")]
        elif re.fullmatch(r"\((.+)\)\s*,\s*[yY]", operand):
            mode, expr = "indy", operand[1:operand.rindex(")")]
        elif mn == "JMP" and operand.startswith("("):
            mode, expr = "ind", operand[1:-1]
        else:
            m = re.fullmatch(r"(.+?)\s*,\s*([xXyY])", operand)
            expr, reg = (m.group(1), m.group(2).lower()) if m else (operand, "")
            if "rel" in modes:
                mode = "rel"
            elif self.final:
                mode = self.decisions[key]
            else:
                v = self.value(expr, False)
                small, large = ("zp" + reg, "abs" + reg)
                fits = v is not None and 0 <= v <= 0xFF
                mode = small if (fits and small in modes) or large not in modes else large
                self.decisions[key] = mode
        if mode not in modes:
            raise AsmError("%s does not support %s addressing" % (mn, mode))
        size = SIZE[mode]
        v = self.value(expr, self.final) if expr is not None else None
        if not self.final:
            self.pc += size
            return
        if mode == "rel":
            offset = v - (self.pc + 2)
            if not -128 <= offset <= 127:
                raise AsmError("branch out of range by %d bytes" % (abs(offset) - 127))
            self.emit(modes[mode], offset & 0xFF)
        elif size == 1:
            self.emit(modes[mode])
        elif size == 2:
            if not -128 <= v <= 0xFF:
                raise AsmError("operand $%X does not fit in a byte" % v)
            self.emit(modes[mode], v & 0xFF)
        else:
            self.emit(modes[mode], v & 0xFF, (v >> 8) & 0xFF)

    def assemble(self, path):
        self.run_pass(path, False)
        self.run_pass(path, True)
        return bytes(self.image)


def main(argv):
    if len(argv) < 3:
        print("usage: asm6502.py main.s out.prg [out.sym]")
        return 2
    asm = Assembler()
    try:
        prg = asm.assemble(argv[1])
    except AsmError as e:
        print("error: %s" % e, file=sys.stderr)
        return 1
    with open(argv[2], "wb") as f:
        f.write(prg)
    if len(argv) > 3:
        with open(argv[3], "w") as f:
            for name, v in sorted(asm.symbols.items(), key=lambda kv: kv[1]):
                f.write("%04X %s\n" % (v, name))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
