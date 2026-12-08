//! Ricoh 2A03 CPU core (MOS 6502 without decimal mode), cycle-accurate at the bus level:
//! every read and write the real chip performs (including dummy reads/writes) is a separate
//! clocked bus access. All 256 opcodes are implemented, including unofficial ones.

use crate::nes::Nes;

pub const FLAG_C: u8 = 0x01;
pub const FLAG_Z: u8 = 0x02;
pub const FLAG_I: u8 = 0x04;
pub const FLAG_D: u8 = 0x08;
pub const FLAG_B: u8 = 0x10;
pub const FLAG_U: u8 = 0x20;
pub const FLAG_V: u8 = 0x40;
pub const FLAG_N: u8 = 0x80;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    Imp,
    Acc,
    Imm,
    Rel,
    Zp,
    ZpX,
    ZpY,
    Abs,
    /// abs,X for read instructions (dummy read only on page cross)
    AbsX,
    /// abs,X for write / read-modify-write instructions (dummy read always)
    AbsXW,
    AbsY,
    AbsYW,
    Ind,
    IndX,
    IndY,
    IndYW,
}

use Mode::*;

impl Nes {
    // ------------------------------------------------------------------ helpers

    #[inline]
    fn set_zn(&mut self, v: u8) {
        self.p = (self.p & !(FLAG_Z | FLAG_N)) | if v == 0 { FLAG_Z } else { 0 } | (v & FLAG_N);
    }

    #[inline]
    fn set_flag(&mut self, f: u8, on: bool) {
        if on {
            self.p |= f;
        } else {
            self.p &= !f;
        }
    }

    #[inline]
    fn flag(&self, f: u8) -> bool {
        self.p & f != 0
    }

    #[inline]
    pub(crate) fn read_pc(&mut self) -> u8 {
        let v = self.read(self.pc);
        self.pc = self.pc.wrapping_add(1);
        v
    }

    #[inline]
    fn read_pc_word(&mut self) -> u16 {
        let lo = self.read_pc() as u16;
        let hi = self.read_pc() as u16;
        (hi << 8) | lo
    }

    #[inline]
    fn dummy_read(&mut self) {
        self.read(self.pc);
    }

    #[inline]
    fn push(&mut self, v: u8) {
        self.write(0x100 | self.sp as u16, v);
        self.sp = self.sp.wrapping_sub(1);
    }

    #[inline]
    fn pop(&mut self) -> u8 {
        self.sp = self.sp.wrapping_add(1);
        self.read(0x100 | self.sp as u16)
    }

    #[inline]
    fn dummy_stack_read(&mut self) {
        self.read(0x100 | self.sp as u16);
    }

    /// Performs the addressing-mode bus cycles and returns the effective address
    /// (or the immediate value for Imm/Rel).
    fn fetch_operand(&mut self, mode: Mode) -> u16 {
        match mode {
            Imp | Acc => {
                self.dummy_read();
                0
            }
            Imm | Rel | Zp => self.read_pc() as u16,
            ZpX => {
                let z = self.read_pc();
                self.read(z as u16);
                z.wrapping_add(self.x) as u16
            }
            ZpY => {
                let z = self.read_pc();
                self.read(z as u16);
                z.wrapping_add(self.y) as u16
            }
            Abs | Ind => self.read_pc_word(),
            AbsX | AbsXW => {
                let base = self.read_pc_word();
                let idx = self.x;
                self.indexed(base, idx, mode == AbsXW)
            }
            AbsY | AbsYW => {
                let base = self.read_pc_word();
                let idx = self.y;
                self.indexed(base, idx, mode == AbsYW)
            }
            IndX => {
                let z = self.read_pc();
                self.read(z as u16);
                let z = z.wrapping_add(self.x);
                let lo = self.read(z as u16) as u16;
                let hi = self.read(z.wrapping_add(1) as u16) as u16;
                (hi << 8) | lo
            }
            IndY | IndYW => {
                let z = self.read_pc();
                let lo = self.read(z as u16) as u16;
                let hi = self.read(z.wrapping_add(1) as u16) as u16;
                let base = (hi << 8) | lo;
                let idx = self.y;
                self.indexed(base, idx, mode == IndYW)
            }
        }
    }

    #[inline]
    fn indexed(&mut self, base: u16, idx: u8, always_dummy: bool) -> u16 {
        let addr = base.wrapping_add(idx as u16);
        let crossed = (base ^ addr) & 0xFF00 != 0;
        if crossed || always_dummy {
            // The 6502 first reads from the address with the un-carried high byte.
            self.read((base & 0xFF00) | (addr & 0x00FF));
        }
        self.base_addr = base;
        addr
    }

    #[inline]
    fn operand_value(&mut self, mode: Mode, operand: u16) -> u8 {
        match mode {
            Imm | Rel => operand as u8,
            Acc => self.a,
            Imp => 0,
            _ => self.read(operand),
        }
    }

    #[inline]
    fn load(&mut self, mode: Mode) -> u8 {
        let op = self.fetch_operand(mode);
        self.operand_value(mode, op)
    }

    /// Read-modify-write: read, dummy write of the original value, write of the result.
    #[inline]
    fn rmw(&mut self, mode: Mode, f: impl FnOnce(&mut Nes, u8) -> u8) -> u8 {
        if mode == Acc {
            self.dummy_read();
            let r = f(self, self.a);
            self.a = r;
            return r;
        }
        let addr = self.fetch_operand(mode);
        let v = self.read(addr);
        self.write(addr, v);
        let r = f(self, v);
        self.write(addr, r);
        r
    }

    // ------------------------------------------------------------------ ALU

    #[inline]
    fn adc_value(&mut self, v: u8) {
        let a = self.a as u16;
        let sum = a + v as u16 + (self.p & FLAG_C) as u16;
        let r = sum as u8;
        self.set_flag(FLAG_C, sum > 0xFF);
        self.set_flag(FLAG_V, (!(self.a ^ v) & (self.a ^ r) & 0x80) != 0);
        self.a = r;
        self.set_zn(r);
    }

    #[inline]
    fn compare(&mut self, reg: u8, v: u8) {
        self.set_flag(FLAG_C, reg >= v);
        self.set_zn(reg.wrapping_sub(v));
    }

    #[inline]
    fn asl_v(&mut self, v: u8) -> u8 {
        self.set_flag(FLAG_C, v & 0x80 != 0);
        let r = v << 1;
        self.set_zn(r);
        r
    }
    #[inline]
    fn lsr_v(&mut self, v: u8) -> u8 {
        self.set_flag(FLAG_C, v & 1 != 0);
        let r = v >> 1;
        self.set_zn(r);
        r
    }
    #[inline]
    fn rol_v(&mut self, v: u8) -> u8 {
        let c = self.p & FLAG_C;
        self.set_flag(FLAG_C, v & 0x80 != 0);
        let r = (v << 1) | c;
        self.set_zn(r);
        r
    }
    #[inline]
    fn ror_v(&mut self, v: u8) -> u8 {
        let c = (self.p & FLAG_C) << 7;
        self.set_flag(FLAG_C, v & 1 != 0);
        let r = (v >> 1) | c;
        self.set_zn(r);
        r
    }

    // ------------------------------------------------------------------ control flow

    fn branch(&mut self, cond: bool) {
        let off = self.fetch_operand(Rel) as u8 as i8;
        if cond {
            // Interrupt polling of taken branches (nesdev "CPU interrupts", AccuracyCoin
            // "Interrupt flag latency" 9/A/B/E): IRQs are polled before cycle 2 and, only when
            // a page is crossed, again before cycle 4 - never before cycle 3. A successful
            // poll is latched even if the IRQ line drops before the later poll.
            // The NMI edge latch follows the same poll points.
            let poll_before_cycle2 = self.prev_run_irq;
            let nmi_before_cycle2 = self.prev_need_nmi;
            self.read(self.pc);
            let target = self.pc.wrapping_add(off as i16 as u16);
            if (target ^ self.pc) & 0xFF00 != 0 {
                self.read((self.pc & 0xFF00) | (target & 0x00FF));
                self.prev_run_irq |= poll_before_cycle2;
            } else {
                self.prev_run_irq = poll_before_cycle2;
                self.prev_need_nmi = nmi_before_cycle2;
            }
            self.pc = target;
        }
    }

    fn brk(&mut self) {
        self.read_pc(); // padding byte, PC incremented
        let pc = self.pc;
        self.push((pc >> 8) as u8);
        self.push(pc as u8);
        let flags = self.p | FLAG_B | FLAG_U;
        let vector = if self.need_nmi {
            self.need_nmi = false;
            0xFFFA
        } else {
            0xFFFE
        };
        self.push(flags);
        self.p |= FLAG_I;
        let lo = self.read(vector) as u16;
        let hi = self.read(vector + 1) as u16;
        self.pc = (hi << 8) | lo;
        // The first instruction of the handler always runs before an NMI is taken.
        self.prev_need_nmi = false;
    }

    /// Hardware interrupt sequence (IRQ or NMI), 7 cycles.
    pub(crate) fn interrupt(&mut self) {
        self.dummy_read();
        self.dummy_read();
        let pc = self.pc;
        self.push((pc >> 8) as u8);
        self.push(pc as u8);
        let vector = if self.need_nmi {
            self.need_nmi = false;
            0xFFFA
        } else {
            0xFFFE
        };
        self.push((self.p | FLAG_U) & !FLAG_B);
        self.p |= FLAG_I;
        let lo = self.read(vector) as u16;
        let hi = self.read(vector + 1) as u16;
        self.pc = (hi << 8) | lo;
    }

    fn jsr(&mut self) {
        let lo = self.read_pc() as u16;
        self.dummy_stack_read();
        let pc = self.pc;
        self.push((pc >> 8) as u8);
        self.push(pc as u8);
        let hi = self.read(self.pc) as u16;
        self.pc = (hi << 8) | lo;
    }

    fn rts(&mut self) {
        self.dummy_read();
        self.dummy_stack_read();
        let lo = self.pop() as u16;
        let hi = self.pop() as u16;
        self.pc = (hi << 8) | lo;
        self.read_pc();
    }

    fn rti(&mut self) {
        self.dummy_read();
        self.dummy_stack_read();
        let p = self.pop();
        self.p = (p & !FLAG_B) | FLAG_U;
        let lo = self.pop() as u16;
        let hi = self.pop() as u16;
        self.pc = (hi << 8) | lo;
    }

    fn jmp_ind(&mut self) {
        let ptr = self.read_pc_word();
        let lo = self.read(ptr) as u16;
        // 6502 bug: the high byte is fetched without carrying into the pointer's high byte.
        let hi = self.read((ptr & 0xFF00) | (ptr.wrapping_add(1) & 0x00FF)) as u16;
        self.pc = (hi << 8) | lo;
    }

    // ------------------------------------------------------------------ unstable stores

    /// SHA/SHX/SHY/TAS: value = reg & (H+1), where H is the high byte of the base address;
    /// on a page cross the high byte of the target address is replaced by that value.
    ///
    /// If a DMA halts the CPU on the dummy read just before the write (RDY low), the
    /// high-byte term drops out and the instruction behaves like a plain STA/STX/STY.
    fn unstable_store(&mut self, mode: Mode, reg: u8) {
        let (base, idx) = match mode {
            AbsXW => (self.read_pc_word(), self.x),
            AbsYW => (self.read_pc_word(), self.y),
            IndYW => {
                let z = self.read_pc();
                let lo = self.read(z as u16) as u16;
                let hi = self.read(z.wrapping_add(1) as u16) as u16;
                ((hi << 8) | lo, self.y)
            }
            _ => unreachable!(),
        };
        let addr = base.wrapping_add(idx as u16);
        let dma_on_dummy = self.need_halt;
        self.read((base & 0xFF00) | (addr & 0x00FF));
        if dma_on_dummy {
            self.write(addr, reg);
            return;
        }
        let h = (base >> 8) as u8;
        let value = reg & h.wrapping_add(1);
        let crossed = (base ^ addr) & 0xFF00 != 0;
        let target = if crossed { ((value as u16) << 8) | (addr & 0xFF) } else { addr };
        self.write(target, value);
    }

    // ------------------------------------------------------------------ instructions

    fn op_lda(&mut self, m: Mode) {
        let v = self.load(m);
        self.a = v;
        self.set_zn(v);
    }
    fn op_ldx(&mut self, m: Mode) {
        let v = self.load(m);
        self.x = v;
        self.set_zn(v);
    }
    fn op_ldy(&mut self, m: Mode) {
        let v = self.load(m);
        self.y = v;
        self.set_zn(v);
    }
    fn op_lax(&mut self, m: Mode) {
        let v = self.load(m);
        self.a = v;
        self.x = v;
        self.set_zn(v);
    }
    fn store(&mut self, m: Mode, v: u8) {
        let addr = self.fetch_operand(m);
        self.write(addr, v);
    }
    fn op_ora(&mut self, m: Mode) {
        let v = self.load(m);
        self.a |= v;
        self.set_zn(self.a);
    }
    fn op_and(&mut self, m: Mode) {
        let v = self.load(m);
        self.a &= v;
        self.set_zn(self.a);
    }
    fn op_eor(&mut self, m: Mode) {
        let v = self.load(m);
        self.a ^= v;
        self.set_zn(self.a);
    }
    fn op_adc(&mut self, m: Mode) {
        let v = self.load(m);
        self.adc_value(v);
    }
    fn op_sbc(&mut self, m: Mode) {
        let v = self.load(m);
        self.adc_value(!v);
    }
    fn op_cmp(&mut self, m: Mode) {
        let v = self.load(m);
        self.compare(self.a, v);
    }
    fn op_cpx(&mut self, m: Mode) {
        let v = self.load(m);
        self.compare(self.x, v);
    }
    fn op_cpy(&mut self, m: Mode) {
        let v = self.load(m);
        self.compare(self.y, v);
    }
    fn op_bit(&mut self, m: Mode) {
        let v = self.load(m);
        self.set_flag(FLAG_Z, self.a & v == 0);
        self.p = (self.p & 0x3F) | (v & 0xC0);
    }
    fn op_nop(&mut self, m: Mode) {
        // Unofficial NOPs with memory operands still perform the read.
        let _ = self.load(m);
    }
    fn implied(&mut self, f: impl FnOnce(&mut Nes)) {
        self.dummy_read();
        f(self);
    }

    pub(crate) fn execute(&mut self, opcode: u8) {
        match opcode {
            // ---------------------------------------------------------------- loads / stores
            0xA9 => self.op_lda(Imm),
            0xA5 => self.op_lda(Zp),
            0xB5 => self.op_lda(ZpX),
            0xAD => self.op_lda(Abs),
            0xBD => self.op_lda(AbsX),
            0xB9 => self.op_lda(AbsY),
            0xA1 => self.op_lda(IndX),
            0xB1 => self.op_lda(IndY),
            0xA2 => self.op_ldx(Imm),
            0xA6 => self.op_ldx(Zp),
            0xB6 => self.op_ldx(ZpY),
            0xAE => self.op_ldx(Abs),
            0xBE => self.op_ldx(AbsY),
            0xA0 => self.op_ldy(Imm),
            0xA4 => self.op_ldy(Zp),
            0xB4 => self.op_ldy(ZpX),
            0xAC => self.op_ldy(Abs),
            0xBC => self.op_ldy(AbsX),
            0x85 => self.store(Zp, self.a),
            0x95 => self.store(ZpX, self.a),
            0x8D => self.store(Abs, self.a),
            0x9D => self.store(AbsXW, self.a),
            0x99 => self.store(AbsYW, self.a),
            0x81 => self.store(IndX, self.a),
            0x91 => self.store(IndYW, self.a),
            0x86 => self.store(Zp, self.x),
            0x96 => self.store(ZpY, self.x),
            0x8E => self.store(Abs, self.x),
            0x84 => self.store(Zp, self.y),
            0x94 => self.store(ZpX, self.y),
            0x8C => self.store(Abs, self.y),

            // ---------------------------------------------------------------- transfers
            0xAA => self.implied(|c| {
                c.x = c.a;
                c.set_zn(c.x)
            }),
            0xA8 => self.implied(|c| {
                c.y = c.a;
                c.set_zn(c.y)
            }),
            0x8A => self.implied(|c| {
                c.a = c.x;
                c.set_zn(c.a)
            }),
            0x98 => self.implied(|c| {
                c.a = c.y;
                c.set_zn(c.a)
            }),
            0xBA => self.implied(|c| {
                c.x = c.sp;
                c.set_zn(c.x)
            }),
            0x9A => self.implied(|c| c.sp = c.x),

            // ---------------------------------------------------------------- stack
            0x48 => {
                self.dummy_read();
                self.push(self.a)
            }
            0x08 => {
                self.dummy_read();
                self.push(self.p | FLAG_B | FLAG_U)
            }
            0x68 => {
                self.dummy_read();
                self.dummy_stack_read();
                let v = self.pop();
                self.a = v;
                self.set_zn(v);
            }
            0x28 => {
                self.dummy_read();
                self.dummy_stack_read();
                let v = self.pop();
                self.p = (v & !FLAG_B) | FLAG_U;
            }

            // ---------------------------------------------------------------- logic / arithmetic
            0x09 => self.op_ora(Imm),
            0x05 => self.op_ora(Zp),
            0x15 => self.op_ora(ZpX),
            0x0D => self.op_ora(Abs),
            0x1D => self.op_ora(AbsX),
            0x19 => self.op_ora(AbsY),
            0x01 => self.op_ora(IndX),
            0x11 => self.op_ora(IndY),
            0x29 => self.op_and(Imm),
            0x25 => self.op_and(Zp),
            0x35 => self.op_and(ZpX),
            0x2D => self.op_and(Abs),
            0x3D => self.op_and(AbsX),
            0x39 => self.op_and(AbsY),
            0x21 => self.op_and(IndX),
            0x31 => self.op_and(IndY),
            0x49 => self.op_eor(Imm),
            0x45 => self.op_eor(Zp),
            0x55 => self.op_eor(ZpX),
            0x4D => self.op_eor(Abs),
            0x5D => self.op_eor(AbsX),
            0x59 => self.op_eor(AbsY),
            0x41 => self.op_eor(IndX),
            0x51 => self.op_eor(IndY),
            0x69 => self.op_adc(Imm),
            0x65 => self.op_adc(Zp),
            0x75 => self.op_adc(ZpX),
            0x6D => self.op_adc(Abs),
            0x7D => self.op_adc(AbsX),
            0x79 => self.op_adc(AbsY),
            0x61 => self.op_adc(IndX),
            0x71 => self.op_adc(IndY),
            0xE9 | 0xEB => self.op_sbc(Imm),
            0xE5 => self.op_sbc(Zp),
            0xF5 => self.op_sbc(ZpX),
            0xED => self.op_sbc(Abs),
            0xFD => self.op_sbc(AbsX),
            0xF9 => self.op_sbc(AbsY),
            0xE1 => self.op_sbc(IndX),
            0xF1 => self.op_sbc(IndY),
            0xC9 => self.op_cmp(Imm),
            0xC5 => self.op_cmp(Zp),
            0xD5 => self.op_cmp(ZpX),
            0xCD => self.op_cmp(Abs),
            0xDD => self.op_cmp(AbsX),
            0xD9 => self.op_cmp(AbsY),
            0xC1 => self.op_cmp(IndX),
            0xD1 => self.op_cmp(IndY),
            0xE0 => self.op_cpx(Imm),
            0xE4 => self.op_cpx(Zp),
            0xEC => self.op_cpx(Abs),
            0xC0 => self.op_cpy(Imm),
            0xC4 => self.op_cpy(Zp),
            0xCC => self.op_cpy(Abs),
            0x24 => self.op_bit(Zp),
            0x2C => self.op_bit(Abs),

            // ---------------------------------------------------------------- inc / dec
            0xE6 => {
                self.rmw(Zp, |c, v| {
                    let r = v.wrapping_add(1);
                    c.set_zn(r);
                    r
                });
            }
            0xF6 => {
                self.rmw(ZpX, |c, v| {
                    let r = v.wrapping_add(1);
                    c.set_zn(r);
                    r
                });
            }
            0xEE => {
                self.rmw(Abs, |c, v| {
                    let r = v.wrapping_add(1);
                    c.set_zn(r);
                    r
                });
            }
            0xFE => {
                self.rmw(AbsXW, |c, v| {
                    let r = v.wrapping_add(1);
                    c.set_zn(r);
                    r
                });
            }
            0xC6 => {
                self.rmw(Zp, |c, v| {
                    let r = v.wrapping_sub(1);
                    c.set_zn(r);
                    r
                });
            }
            0xD6 => {
                self.rmw(ZpX, |c, v| {
                    let r = v.wrapping_sub(1);
                    c.set_zn(r);
                    r
                });
            }
            0xCE => {
                self.rmw(Abs, |c, v| {
                    let r = v.wrapping_sub(1);
                    c.set_zn(r);
                    r
                });
            }
            0xDE => {
                self.rmw(AbsXW, |c, v| {
                    let r = v.wrapping_sub(1);
                    c.set_zn(r);
                    r
                });
            }
            0xE8 => self.implied(|c| {
                c.x = c.x.wrapping_add(1);
                c.set_zn(c.x)
            }),
            0xC8 => self.implied(|c| {
                c.y = c.y.wrapping_add(1);
                c.set_zn(c.y)
            }),
            0xCA => self.implied(|c| {
                c.x = c.x.wrapping_sub(1);
                c.set_zn(c.x)
            }),
            0x88 => self.implied(|c| {
                c.y = c.y.wrapping_sub(1);
                c.set_zn(c.y)
            }),

            // ---------------------------------------------------------------- shifts
            0x0A => {
                self.rmw(Acc, |c, v| c.asl_v(v));
            }
            0x06 => {
                self.rmw(Zp, |c, v| c.asl_v(v));
            }
            0x16 => {
                self.rmw(ZpX, |c, v| c.asl_v(v));
            }
            0x0E => {
                self.rmw(Abs, |c, v| c.asl_v(v));
            }
            0x1E => {
                self.rmw(AbsXW, |c, v| c.asl_v(v));
            }
            0x4A => {
                self.rmw(Acc, |c, v| c.lsr_v(v));
            }
            0x46 => {
                self.rmw(Zp, |c, v| c.lsr_v(v));
            }
            0x56 => {
                self.rmw(ZpX, |c, v| c.lsr_v(v));
            }
            0x4E => {
                self.rmw(Abs, |c, v| c.lsr_v(v));
            }
            0x5E => {
                self.rmw(AbsXW, |c, v| c.lsr_v(v));
            }
            0x2A => {
                self.rmw(Acc, |c, v| c.rol_v(v));
            }
            0x26 => {
                self.rmw(Zp, |c, v| c.rol_v(v));
            }
            0x36 => {
                self.rmw(ZpX, |c, v| c.rol_v(v));
            }
            0x2E => {
                self.rmw(Abs, |c, v| c.rol_v(v));
            }
            0x3E => {
                self.rmw(AbsXW, |c, v| c.rol_v(v));
            }
            0x6A => {
                self.rmw(Acc, |c, v| c.ror_v(v));
            }
            0x66 => {
                self.rmw(Zp, |c, v| c.ror_v(v));
            }
            0x76 => {
                self.rmw(ZpX, |c, v| c.ror_v(v));
            }
            0x6E => {
                self.rmw(Abs, |c, v| c.ror_v(v));
            }
            0x7E => {
                self.rmw(AbsXW, |c, v| c.ror_v(v));
            }

            // ---------------------------------------------------------------- jumps / branches
            0x4C => {
                self.pc = self.read_pc_word();
            }
            0x6C => self.jmp_ind(),
            0x20 => self.jsr(),
            0x60 => self.rts(),
            0x40 => self.rti(),
            0x00 => self.brk(),
            0x10 => self.branch(!self.flag(FLAG_N)),
            0x30 => self.branch(self.flag(FLAG_N)),
            0x50 => self.branch(!self.flag(FLAG_V)),
            0x70 => self.branch(self.flag(FLAG_V)),
            0x90 => self.branch(!self.flag(FLAG_C)),
            0xB0 => self.branch(self.flag(FLAG_C)),
            0xD0 => self.branch(!self.flag(FLAG_Z)),
            0xF0 => self.branch(self.flag(FLAG_Z)),

            // ---------------------------------------------------------------- flags
            0x18 => self.implied(|c| c.p &= !FLAG_C),
            0x38 => self.implied(|c| c.p |= FLAG_C),
            0x58 => self.implied(|c| c.p &= !FLAG_I),
            0x78 => self.implied(|c| c.p |= FLAG_I),
            0xB8 => self.implied(|c| c.p &= !FLAG_V),
            0xD8 => self.implied(|c| c.p &= !FLAG_D),
            0xF8 => self.implied(|c| c.p |= FLAG_D),

            // ---------------------------------------------------------------- NOPs
            0xEA | 0x1A | 0x3A | 0x5A | 0x7A | 0xDA | 0xFA => self.op_nop(Imp),
            0x80 | 0x82 | 0x89 | 0xC2 | 0xE2 => self.op_nop(Imm),
            0x04 | 0x44 | 0x64 => self.op_nop(Zp),
            0x14 | 0x34 | 0x54 | 0x74 | 0xD4 | 0xF4 => self.op_nop(ZpX),
            0x0C => self.op_nop(Abs),
            0x1C | 0x3C | 0x5C | 0x7C | 0xDC | 0xFC => self.op_nop(AbsX),

            // ---------------------------------------------------------------- JAM
            0x02 | 0x12 | 0x22 | 0x32 | 0x42 | 0x52 | 0x62 | 0x72 | 0x92 | 0xB2 | 0xD2 | 0xF2 => {
                self.jammed = true;
            }

            // ---------------------------------------------------------------- unofficial
            // LAX
            0xA7 => self.op_lax(Zp),
            0xB7 => self.op_lax(ZpY),
            0xAF => self.op_lax(Abs),
            0xBF => self.op_lax(AbsY),
            0xA3 => self.op_lax(IndX),
            0xB3 => self.op_lax(IndY),
            // SAX
            0x87 => self.store(Zp, self.a & self.x),
            0x97 => self.store(ZpY, self.a & self.x),
            0x8F => self.store(Abs, self.a & self.x),
            0x83 => self.store(IndX, self.a & self.x),
            // SLO = ASL + ORA
            0x07 | 0x17 | 0x0F | 0x1F | 0x1B | 0x03 | 0x13 => {
                let m = rmw_mode(opcode);
                self.rmw(m, |c, v| {
                    let r = c.asl_v(v);
                    c.a |= r;
                    c.set_zn(c.a);
                    r
                });
            }
            // RLA = ROL + AND
            0x27 | 0x37 | 0x2F | 0x3F | 0x3B | 0x23 | 0x33 => {
                let m = rmw_mode(opcode);
                self.rmw(m, |c, v| {
                    let r = c.rol_v(v);
                    c.a &= r;
                    c.set_zn(c.a);
                    r
                });
            }
            // SRE = LSR + EOR
            0x47 | 0x57 | 0x4F | 0x5F | 0x5B | 0x43 | 0x53 => {
                let m = rmw_mode(opcode);
                self.rmw(m, |c, v| {
                    let r = c.lsr_v(v);
                    c.a ^= r;
                    c.set_zn(c.a);
                    r
                });
            }
            // RRA = ROR + ADC
            0x67 | 0x77 | 0x6F | 0x7F | 0x7B | 0x63 | 0x73 => {
                let m = rmw_mode(opcode);
                self.rmw(m, |c, v| {
                    let r = c.ror_v(v);
                    c.adc_value(r);
                    r
                });
            }
            // DCP = DEC + CMP
            0xC7 | 0xD7 | 0xCF | 0xDF | 0xDB | 0xC3 | 0xD3 => {
                let m = rmw_mode(opcode);
                self.rmw(m, |c, v| {
                    let r = v.wrapping_sub(1);
                    c.compare(c.a, r);
                    r
                });
            }
            // ISC = INC + SBC
            0xE7 | 0xF7 | 0xEF | 0xFF | 0xFB | 0xE3 | 0xF3 => {
                let m = rmw_mode(opcode);
                self.rmw(m, |c, v| {
                    let r = v.wrapping_add(1);
                    c.adc_value(!r);
                    r
                });
            }
            // ANC
            0x0B | 0x2B => {
                let v = self.load(Imm);
                self.a &= v;
                self.set_zn(self.a);
                self.set_flag(FLAG_C, self.a & 0x80 != 0);
            }
            // ALR (ASR)
            0x4B => {
                let v = self.load(Imm);
                let t = self.a & v;
                self.a = self.lsr_v(t);
            }
            // ARR
            0x6B => {
                let v = self.load(Imm);
                let t = self.a & v;
                let r = (t >> 1) | ((self.p & FLAG_C) << 7);
                self.a = r;
                self.set_zn(r);
                self.set_flag(FLAG_C, r & 0x40 != 0);
                self.set_flag(FLAG_V, ((r >> 6) ^ (r >> 5)) & 1 != 0);
            }
            // AXS (SBX)
            0xCB => {
                let v = self.load(Imm);
                let t = self.a & self.x;
                self.set_flag(FLAG_C, t >= v);
                self.x = t.wrapping_sub(v);
                self.set_zn(self.x);
            }
            // LXA (ATX): A = X = (A | magic) & imm, magic = $FF on the tested hardware
            0xAB => {
                let v = self.load(Imm);
                self.a = v;
                self.x = v;
                self.set_zn(v);
            }
            // XAA (ANE): A = (A | magic) & X & imm, magic commonly $EE
            0x8B => {
                let v = self.load(Imm);
                self.a = (self.a | 0xEE) & self.x & v;
                self.set_zn(self.a);
            }
            // LAS
            0xBB => {
                let v = self.load(AbsY) & self.sp;
                self.a = v;
                self.x = v;
                self.sp = v;
                self.set_zn(v);
            }
            // SHA / AHX
            0x93 => self.unstable_store(IndYW, self.a & self.x),
            0x9F => self.unstable_store(AbsYW, self.a & self.x),
            // SHX
            0x9E => self.unstable_store(AbsYW, self.x),
            // SHY
            0x9C => self.unstable_store(AbsXW, self.y),
            // TAS
            0x9B => {
                self.sp = self.a & self.x;
                self.unstable_store(AbsYW, self.sp);
            }
        }
    }
}

/// Addressing mode of the unofficial read-modify-write opcode groups (SLO, RLA, SRE, RRA,
/// DCP, ISC), which share the same column layout.
fn rmw_mode(opcode: u8) -> Mode {
    match opcode & 0x1F {
        0x07 => Zp,
        0x17 => ZpX,
        0x0F => Abs,
        0x1F => AbsXW,
        0x1B => AbsYW,
        0x03 => IndX,
        0x13 => IndYW,
        _ => unreachable!(),
    }
}
