use super::vrc::mirroring;
use crate::{CartBase, Mapper, RomInfo};

#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, PartialEq)]
enum Phase {
    Idle,
    Device,
    Address,
    Write,
    Read,
    SlaveAck,
    MasterAck,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct Eeprom {
    small: bool,
    /// iNES 1.0 mapper 16 cannot say which chip the board has. Decide at
    /// the first transfer: a 24C02 is addressed as 1010xxxR (`$A0/$A1`),
    /// an X24C01 game starts with its 7-bit address and R/W instead.
    #[serde(skip)]
    detect: bool,
    phase: Phase,
    next: Phase,
    scl: bool,
    sda: bool,
    drive_low: bool,
    bit: u8,
    byte: u8,
    address: u8,
    ack_clock: bool,
    page: [Option<u8>; 8],
    page_base: u8,
}
impl Eeprom {
    fn new(small: bool) -> Self {
        Self {
            small,
            detect: false,
            phase: Phase::Idle,
            next: Phase::Idle,
            scl: true,
            sda: true,
            drive_low: false,
            bit: 0,
            byte: 0,
            address: 0,
            ack_clock: false,
            page: [None; 8],
            page_base: 0,
        }
    }
    /// The memory now holds another save. What waits to be written to it at the
    /// next stop condition belongs to the one before.
    fn drop_transfer(&mut self) {
        (self.phase, self.next) = (Phase::Idle, Phase::Idle);
        self.page = [None; 8];
        (self.bit, self.byte) = (0, 0);
        self.drive_low = false;
    }

    fn validate(&self) -> Result<(), String> {
        // A read holds bit 8 until SCL falls and the master takes over.
        let last_bit = self.phase == Phase::MasterAck || self.phase == Phase::Read && self.scl;
        let size = if self.small { 128 } else { 256 };
        let width = if self.small { 4 } else { 8 };
        if usize::from(self.address) >= size
            || usize::from(self.page_base) >= size
            || usize::from(self.page_base) % width != 0
            || self.page[width..].iter().any(Option::is_some)
            || self.small && (self.phase == Phase::Address || self.next == Phase::Address)
            || !matches!(self.next, Phase::Idle | Phase::Address | Phase::Write | Phase::Read)
            || self.bit > 8
            || self.bit == 8 && !last_bit
        {
            return Err("Invalid EEPROM transfer".into());
        }
        Ok(())
    }

    fn byte_received(&mut self) -> Phase {
        match self.phase {
            Phase::Device => {
                if std::mem::take(&mut self.detect) {
                    self.small = self.byte & 0xfe != 0xa0;
                }
                if self.small {
                    self.address = self.byte >> 1;
                } else if self.byte & 0xfe != 0xa0 {
                    return Phase::Idle;
                }
                if self.byte & 1 != 0 {
                    Phase::Read
                } else if self.small {
                    Phase::Write
                } else {
                    Phase::Address
                }
            }
            Phase::Address => {
                self.address = self.byte;
                Phase::Write
            }
            Phase::Write => {
                let mask = if self.small { 3 } else { 7 };
                self.page_base = self.address & !mask;
                self.page[(self.address & mask) as usize] = Some(self.byte);
                self.address = self.page_base | (self.address.wrapping_add(1) & mask);
                Phase::Write
            }
            _ => unreachable!(),
        }
    }
    fn lines(&mut self, scl: bool, sda: bool, mem: &mut [u8]) {
        // SDA is open drain: the line is low while either side pulls it.
        // A master that releases it during the slave's acknowledge does not
        // make a stop condition.
        let sda = sda && !self.drive_low;
        if self.scl && scl && sda != self.sda {
            if sda {
                for (i, byte) in self.page.iter_mut().enumerate() {
                    if let Some(value) = byte.take() {
                        mem[self.page_base as usize + i] = value;
                    }
                }
                self.phase = Phase::Idle;
            } else {
                self.phase = Phase::Device;
                self.page = [None; 8];
            }
            self.bit = 0;
            self.byte = 0;
            self.drive_low = false;
        } else if !self.scl && scl {
            match self.phase {
                Phase::Device | Phase::Address | Phase::Write => {
                    self.byte = (self.byte << 1) | u8::from(sda);
                    self.bit += 1;
                    if self.bit == 8 {
                        self.next = self.byte_received();
                        self.phase = Phase::SlaveAck;
                        self.ack_clock = false;
                        self.bit = 0;
                        self.byte = 0;
                    }
                }
                Phase::SlaveAck => self.ack_clock = true,
                Phase::Read => self.bit += 1,
                Phase::MasterAck => {
                    self.next = if sda { Phase::Idle } else { Phase::Read };
                    self.ack_clock = true;
                }
                _ => {}
            }
        } else if self.scl && !scl {
            match self.phase {
                Phase::SlaveAck if !self.ack_clock => self.drive_low = self.next != Phase::Idle,
                Phase::SlaveAck | Phase::MasterAck if self.ack_clock => {
                    self.phase = self.next;
                    self.drive_low = false;
                    self.bit = 0;
                }
                Phase::Read if self.bit == 8 => {
                    self.address =
                        self.address.wrapping_add(1) & if self.small { 127 } else { 255 };
                    self.phase = Phase::MasterAck;
                    self.ack_clock = false;
                    self.drive_low = false;
                }
                _ => {}
            }
            if self.phase == Phase::Read {
                self.drive_low = mem[self.address as usize] & (128 >> self.bit) == 0;
            }
        }
        self.scl = scl;
        self.sda = sda;
    }
}
/// The Bandai FCG/LZ93D50 family, by iNES mapper number (which is also how
/// save states store it).
#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, PartialEq, Eq)]
#[serde(into = "u16", from = "u16")]
enum Board {
    /// FCG-1/2 or LZ93D50, with or without a 24C02 EEPROM (mapper 16).
    Lz93d50,
    /// LZ93D50 with 8 KiB battery SRAM and 512 KiB PRG: Famicom Jump II (153).
    Sram,
    /// Datach Joint ROM System: barcode reader, EEPROMs in the base unit and
    /// the game's cartridge (157).
    Datach,
    /// LZ93D50 with a 128-byte X24C01 EEPROM (159).
    Eeprom24c01,
}

impl From<Board> for u16 {
    fn from(board: Board) -> u16 {
        match board {
            Board::Lz93d50 => 16,
            Board::Sram => 153,
            Board::Datach => 157,
            Board::Eeprom24c01 => 159,
        }
    }
}

impl From<u16> for Board {
    fn from(mapper: u16) -> Board {
        match mapper {
            153 => Board::Sram,
            157 => Board::Datach,
            159 => Board::Eeprom24c01,
            _ => Board::Lz93d50,
        }
    }
}

#[derive(serde::Serialize, serde::Deserialize)]
pub(super) struct Bandai {
    base: CartBase,
    board: Board,
    fcg: bool,
    both: bool,
    // Keep the header's detection policy even after the live chip has answered.
    #[serde(skip)]
    auto_detect: bool,
    prg: u8,
    chr_select: [u8; 4],
    ppu_slot: usize,
    latch: u16,
    count: u16,
    enabled: bool,
    pending: bool,
    eeprom: Option<Eeprom>,
    extra: Option<Eeprom>,
    pins: u8,
    barcode_high: bool,
}
impl Bandai {
    pub fn new(info: &RomInfo) -> Self {
        let board = match (info.mapper, info.submapper) {
            (16, 1) => Board::Eeprom24c01,
            (16, 2) => Board::Datach,
            (16, 3) => Board::Sram,
            // iNES 1.0 headers call every Bandai board 16. Only two have CHR
            // RAM: the 512 KiB board with SRAM (153, Famicom Jump II) and the
            // Datach Joint ROM System (157), whose CHR registers drive EEPROMs.
            (16, 0) if !info.nes2 && info.chr_rom.is_empty() => {
                if info.prg_rom.len() >= 0x80000 {
                    Board::Sram
                } else {
                    Board::Datach
                }
            }
            _ => Board::from(info.mapper),
        };
        let fcg = board == Board::Lz93d50 && info.submapper == 4;
        let both = board == Board::Lz93d50 && info.submapper == 0;
        let mut base = CartBase::new(info);
        let small = board == Board::Eeprom24c01 || (both && info.prg_nvram_size == 128);
        let auto_detect = both && !info.nes2 && !small;
        let chip = small
            || board == Board::Datach
            || (board == Board::Lz93d50 && !fcg && (info.prg_nvram_size == 256 || !info.nes2));
        let extra = board == Board::Datach && (!info.nes2 || info.prg_nvram_size == 128);
        base.prg_ram_enabled = false;
        if chip {
            base.prg_ram = vec![
                0xff;
                if small {
                    128
                } else if extra {
                    384
                } else {
                    256
                }
            ];
            // An EEPROM keeps its data without a battery, so many headers do
            // not mention one, and a Datach header may describe just the
            // cartridge's chip.
            base.battery = true;
            base.battery_offset = 0;
            base.battery_len = base.prg_ram.len();
        } else if board == Board::Sram {
            // Fresh battery SRAM holds arbitrary data, never all zeros, and Famicom
            // Jump II depends on that (NESdev wiki, INES Mapper 153: with zeroed WRAM
            // it freezes on a black screen). Its NMI calls the sound driver before the
            // game initialises the driver's work area at $6B00. $6BBC is the driver's
            // busy flag; at zero the driver plays zero page as music for more than a
            // frame. The next NMI then interrupts the driver, checks the interrupted
            // code in the main program's bank instead of the sound bank, takes it for
            // a BRK far call and jumps to $7E6A in SRAM (zeros: a BRK loop). A loaded
            // save replaces this fill.
            base.prg_ram.resize(8192, 0);
            base.prg_ram.fill(0xff);
        }
        base.set_prg_16k(1, if board == Board::Sram { 15 } else { -1 });
        Self {
            base,
            board,
            fcg,
            both,
            auto_detect,
            prg: 0,
            chr_select: if board == Board::Datach { [8; 4] } else { [0; 4] },
            ppu_slot: 0,
            latch: 0,
            count: 0,
            enabled: false,
            pending: false,
            eeprom: chip.then(|| Eeprom { detect: auto_detect, ..Eeprom::new(small) }),
            extra: extra.then(|| Eeprom::new(true)),
            pins: 0x60,
            barcode_high: false,
        }
    }
    fn restore(&mut self, live: &Self) -> Result<(), String> {
        if self.board != live.board || self.fcg != live.fcg || self.both != live.both
            || self.ppu_slot >= self.chr_select.len()
            || self.eeprom.is_some() != live.eeprom.is_some()
            || self.extra.is_some() != live.extra.is_some()
        {
            return Err("Invalid Bandai board configuration".into());
        }
        self.auto_detect = live.auto_detect;
        if let (Some(e), Some(chip)) = (&mut self.eeprom, &live.eeprom) {
            if !self.auto_detect && e.small != chip.small {
                return Err("EEPROM size differs".into());
            }
            e.validate()?;
            // Before the first complete device byte there is no ACK or next phase.
            e.detect = self.auto_detect && !e.small && !e.ack_clock && e.next == Phase::Idle
                && matches!(e.phase, Phase::Idle | Phase::Device)
                && e.address == 0 && e.page_base == 0;
        }
        if let Some(e) = &self.extra {
            if !e.small {
                return Err("Invalid Datach EEPROM size".into());
            }
            e.validate()?;
        }
        Ok(())
    }

    fn sync(&mut self) {
        let outer = if self.board == Board::Sram {
            isize::from(self.chr_select[self.ppu_slot] & 1) << 4
        } else {
            0
        };
        self.base.set_prg_16k(0, outer | isize::from(self.prg));
        if self.board == Board::Sram {
            self.base.set_prg_16k(1, outer | 15);
        }
    }
    fn serial(&mut self) {
        let sda = self.pins & 0xc0 != 0;
        if let Some(e) = &mut self.eeprom {
            e.lines(self.pins & 32 != 0, sda, &mut self.base.prg_ram);
        }
        if let Some(e) = &mut self.extra {
            e.lines(
                self.chr_select[self.ppu_slot] & 8 != 0,
                sda,
                &mut self.base.prg_ram[256..],
            );
        }
    }
    fn read(&self, addr: u16, bus: u8) -> u8 {
        if !(0x6000..0x8000).contains(&addr) || self.board == Board::Sram {
            return self.base.cpu_read(addr, bus);
        }
        let Some(e) = &self.eeprom else { return bus };
        let high = !e.drive_low
            && self.extra.as_ref().is_none_or(|e| !e.drive_low)
            && self.pins & 0xc0 != 0;
        let mask = if self.board == Board::Datach { 0x18 } else { 0x10 };
        (bus & !mask) | (u8::from(high) << 4) | (u8::from(self.barcode_high) << 3)
    }
}
impl Mapper for Bandai {
    crate::mapper::impl_mapper_state!(restore);

    fn base(&self) -> &CartBase {
        &self.base
    }
    fn base_mut(&mut self) -> &mut CartBase {
        &mut self.base
    }
    fn hooks(&self) -> crate::Hooks {
        // PPU addresses drive the SRAM bank or the EEPROM clock on these two.
        let steered = matches!(self.board, Board::Sram | Board::Datach);
        let ppu = if steered { crate::PpuSync::Strict } else { crate::PpuSync::Loose };
        crate::Hooks { audio: false, ppu_bus_address: steered, ppu, ..crate::Hooks::ALL }
    }
    fn name(&self) -> &'static str {
        if self.fcg {
            "Bandai FCG"
        } else {
            "Bandai LZ93D50"
        }
    }
    fn cpu_peek(&self, a: u16) -> u8 {
        self.read(a, 0)
    }
    fn cpu_read(&mut self, a: u16, b: u8) -> u8 {
        self.read(a, b)
    }
    fn cpu_write(&mut self, addr: u16, v: u8) {
        if addr < 0x6000 {
            return;
        }
        let low = addr < 0x8000;
        if low && self.board == Board::Sram {
            self.base.write_prg_ram(addr, v);
            return;
        }
        if !self.both && low != self.fcg {
            return;
        }
        let port = (addr & 15) as usize;
        match port {
            0..=3 if self.board == Board::Sram => {
                self.chr_select[port] = v;
                self.sync();
            }
            0..=3 if self.board == Board::Datach => {
                self.chr_select[port] = v;
                self.serial();
            }
            0..=7 if !matches!(self.board, Board::Sram | Board::Datach) => self.base.set_chr_1k(port, v as isize),
            8 => {
                self.prg = v & 15;
                self.sync();
            }
            9 => self.base.set_mirroring(mirroring(v)),
            10 => {
                self.enabled = v & 1 != 0;
                self.pending = false;
                if !low {
                    self.count = self.latch;
                }
            }
            11 | 12 => {
                let dst = if low {
                    &mut self.count
                } else {
                    &mut self.latch
                };
                let shift = (port - 11) * 8;
                *dst = (*dst & !(255 << shift)) | (u16::from(v) << shift);
            }
            13 if self.board == Board::Sram => self.base.prg_ram_enabled = v & 32 != 0,
            13 => {
                self.pins = v;
                self.serial();
            }
            _ => {}
        }
    }
    fn ppu_bus_address(&mut self, a: u16) {
        let slot = (a as usize >> 10) & 3;
        if matches!(self.board, Board::Sram | Board::Datach) && slot != self.ppu_slot {
            self.ppu_slot = slot;
            if self.board == Board::Sram {
                self.sync();
            } else {
                self.serial();
            }
        }
    }
    fn load_battery_ram(&mut self, data: &[u8]) -> crate::BatteryFit {
        let fit = crate::mapper::copy_battery_range(&mut self.base, data);
        if fit != crate::BatteryFit::Refused {
            self.eeprom.iter_mut().chain(&mut self.extra).for_each(Eeprom::drop_transfer);
        }
        fit
    }
    fn set_barcode_sensor(&mut self, high: bool) {
        self.barcode_high = self.board == Board::Datach && high;
    }
    fn cpu_clock(&mut self) {
        if self.enabled {
            if self.count == 0 {
                self.pending = true;
            }
            self.count = self.count.wrapping_sub(1);
        }
    }
    fn irq(&self) -> bool {
        self.pending
    }
    fn reset(&mut self, _: bool) {
        self.pending = false;
        self.enabled = false;
    }
}

#[test]
fn restore_rejects_invalid_eeprom_pages_and_bit_counts() {
    use crate::mapper::rejects;
    let mut i = super::tests::info(157, 0, 2, 0);
    i.prg_nvram_size = 128;
    let mut m = Bandai::new(&i);
    rejects(&mut m, |s| s.ppu_slot = 4);
    rejects(&mut m, |s| s.extra.as_mut().unwrap().address = 128);
    rejects(&mut m, |s| s.extra.as_mut().unwrap().page_base = 128);
    rejects(&mut m, |s| s.extra.as_mut().unwrap().page[4] = Some(0));
    rejects(&mut m, |s| s.eeprom.as_mut().unwrap().bit = 8);
    rejects(&mut m, |s| s.extra.as_mut().unwrap().next = Phase::Address);
}
