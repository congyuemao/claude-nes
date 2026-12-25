//! Single-threaded C ABI. All exported buffers are borrowed until the next mutating
//! call. JavaScript must also refresh typed views whenever WebAssembly memory grows.
//!
//! A panic stops the module in the middle of a call. After that every export
//! traps except `sram_ptr` and `sram_len`, which can still rescue what the
//! game has saved.

use nes_core::{keyboard, ntsc, palette, BatteryFit, InputDevice, LoadError, Nes, WIDTH};
use std::{cell::RefCell, ptr, slice};

struct Player {
    game: Option<Nes>,
    palette: Vec<u32>,
    ntsc: Option<ntsc::NtscFilter>,
    pixels: Vec<u8>,
    samples: Vec<f32>,
    state: Vec<u8>,
    sample_rate: u32,
    error: String,
    fds_bios: Vec<u8>,
    /// The CPU cycle at which each port last got its input.
    input_at: [u64; 2],
}

impl Player {
    fn draw(&mut self) {
        if let Some(nes) = &self.game {
            if let Some(filter) = &self.ntsc {
                filter.render_merged(
                    nes.frame_buffer(),
                    nes.ppu.ntsc_line_phases(),
                    nes.ppu.ntsc_previous_line_phases(),
                    &mut self.pixels,
                );
            } else {
                palette::frame_to_rgba(nes.frame_buffer(), &self.palette, &mut self.pixels);
            }
        }
    }
}

thread_local! {
    static PLAYER: RefCell<Player> = RefCell::new(Player {
        game: None,
        palette: palette::ntsc_palette(),
        ntsc: None,
        pixels: Vec::new(),
        samples: Vec::new(),
        state: Vec::new(),
        sample_rate: 0,
        error: String::new(),
        fds_bios: Vec::new(),
        input_at: [0; 2],
    });
}

#[no_mangle]
pub extern "C" fn alloc(len: usize) -> *mut u8 {
    let mut bytes = Vec::<u8>::new();
    if len == 0 || bytes.try_reserve_exact(len).is_err() {
        return ptr::null_mut();
    }
    bytes.resize(len, 0);
    Box::into_raw(bytes.into_boxed_slice()) as *mut u8
}

/// # Safety
/// Pass the original pointer and length from `alloc`, exactly once.
#[no_mangle]
pub unsafe extern "C" fn dealloc(data: *mut u8, len: usize) {
    if !data.is_null() {
        drop(unsafe { Box::from_raw(ptr::slice_from_raw_parts_mut(data, len)) });
    }
}

/// The bytes a host passed in.
///
/// # Safety
/// `data` must be null or address `len` readable bytes that stay alive and
/// unchanged while the slice is used.
unsafe fn host_bytes<'a>(data: *const u8, len: usize) -> &'a [u8] {
    if data.is_null() {
        &[]
    } else {
        unsafe { slice::from_raw_parts(data, len) }
    }
}

/// Run `f` on the loaded game, if there is one.
fn with_game<R>(f: impl FnOnce(&mut Nes) -> R) -> Option<R> {
    PLAYER.with_borrow_mut(|p| p.game.as_mut().map(f))
}

/// Load a cartridge or disk image. `name` is its file name, which can mark a
/// European game (see `nes_core::load_game`). Returns 0, or 1 with
/// `last_error`, or 2 for a disk image while no FDS BIOS is set. On failure
/// the previous game remains available.
///
/// # Safety
/// `data` and `name` must address `len` and `name_len` readable bytes.
#[no_mangle]
pub unsafe extern "C" fn load_rom(data: *const u8, len: usize, name: *const u8, name_len: usize) -> i32 {
    let bytes = unsafe { host_bytes(data, len) };
    let name = String::from_utf8_lossy(unsafe { host_bytes(name, name_len) });
    PLAYER.with_borrow_mut(|p| {
        let bios = (!p.fds_bios.is_empty()).then_some(p.fds_bios.as_slice());
        match nes_core::load_game(bytes, &name, bios) {
            Ok(mut nes) => {
                if p.sample_rate > 0 {
                    nes.enable_audio(p.sample_rate);
                }
                p.game = Some(nes);
                p.draw();
                p.state.clear();
                p.samples.clear();
                p.error.clear();
                0
            }
            Err(LoadError::NeedsFdsBios) => {
                p.error = LoadError::NeedsFdsBios.to_string();
                2
            }
            Err(LoadError::Invalid(error)) => {
                p.error = error;
                1
            }
        }
    })
}

/// Keep the Famicom Disk System BIOS for `load_rom`. Returns 0, or 1 if this
/// is not 8 KiB, or 2 if it can't be a BIOS; then the last one stays.
///
/// # Safety
/// `data` must address `len` readable bytes from a live host allocation.
#[no_mangle]
pub unsafe extern "C" fn set_fds_bios(data: *const u8, len: usize) -> i32 {
    if data.is_null() || len != 0x2000 {
        return 1;
    }
    let bytes = unsafe { host_bytes(data, len) };
    if !nes_core::can_be_bios(bytes) {
        return 2;
    }
    PLAYER.with_borrow_mut(|p| p.fds_bios = bytes.to_vec());
    0
}

/// Do without a Famicom Disk System BIOS again. A game that runs has its own copy.
#[no_mangle]
pub extern "C" fn forget_fds_bios() {
    PLAYER.with_borrow_mut(|p| p.fds_bios.clear());
}

/// FDS sides of the loaded disk (0 for a cartridge).
#[no_mangle]
pub extern "C" fn disk_sides() -> u32 {
    PLAYER.with_borrow(|p| p.game.as_ref().map_or(0, |nes| nes.disk_sides() as u32))
}

/// The side in the drive (or on its way in), or -1.
#[no_mangle]
pub extern "C" fn disk_inserted() -> i32 {
    PLAYER.with_borrow(|p| p.game.as_ref().and_then(Nes::disk_inserted).map_or(-1, |s| s as i32))
}

/// Turn the disk to its next side; returns that side, or -1 for a cartridge.
#[no_mangle]
pub extern "C" fn flip_disk() -> i32 {
    with_game(Nes::flip_disk).flatten().map_or(-1, |side| side as i32)
}

#[no_mangle]
pub extern "C" fn last_error_ptr() -> *const u8 {
    PLAYER.with_borrow(|p| p.error.as_ptr())
}

#[no_mangle]
pub extern "C" fn last_error_len() -> usize {
    PLAYER.with_borrow(|p| p.error.len())
}

#[no_mangle]
pub extern "C" fn run_frame() {
    PLAYER.with_borrow_mut(|p| {
        if let Some(nes) = &mut p.game {
            nes.run_frame();
            p.draw();
        }
    });
}

/// Apply the display setting immediately, including while paused.
#[no_mangle]
pub extern "C" fn set_ntsc(enabled: bool) {
    PLAYER.with_borrow_mut(|p| {
        if enabled != p.ntsc.is_some() {
            p.ntsc = enabled.then(ntsc::NtscFilter::new);
            p.draw();
        }
    });
}

#[no_mangle]
pub extern "C" fn frame_width() -> usize {
    PLAYER.with_borrow(|p| {
        if p.ntsc.is_some() {
            ntsc::OUTPUT_WIDTH
        } else {
            WIDTH
        }
    })
}

#[no_mangle]
pub extern "C" fn frame_ptr() -> *const u8 {
    PLAYER.with_borrow(|p| {
        if p.pixels.is_empty() {
            ptr::null()
        } else {
            p.pixels.as_ptr()
        }
    })
}

fn update_port(port: usize, update: impl FnOnce(&mut Nes)) {
    if port < 2 {
        PLAYER.with_borrow_mut(|p| {
            if let Some(nes) = &mut p.game {
                update(nes);
                p.input_at[port] = nes.cycle_count;
            }
        });
    }
}

/// Whether the game has looked at this port since it last got its input. A
/// busy game leaves out a frame now and then.
#[no_mangle]
pub extern "C" fn port_read(port: usize) -> bool {
    PLAYER.with_borrow(|p| match (&p.game, p.input_at.get(port)) {
        (Some(nes), Some(&cycle)) => nes.port_read_after(port, cycle),
        _ => false,
    })
}

#[no_mangle]
pub extern "C" fn set_buttons(port: usize, bits: u8) {
    update_port(port, |nes| nes.set_buttons(port, bits));
}

/// `get_device` and `set_device` for the Family BASIC keyboard, which is
/// connected beside the controller of port 1.
const KEYBOARD: u8 = 3;

#[no_mangle]
pub extern "C" fn set_device(port: usize, kind: u8) {
    let device = match kind {
        0 => InputDevice::Joypad,
        1 => InputDevice::Zapper,
        2 => InputDevice::Vaus,
        KEYBOARD if port == 1 => {
            with_game(|nes| nes.connect_keyboard(true));
            return;
        }
        _ => return,
    };
    update_port(port, |nes| {
        if port == 1 {
            nes.connect_keyboard(false);
        }
        nes.set_device(port, device);
    });
}

#[no_mangle]
pub extern "C" fn get_device(port: usize) -> u8 {
    PLAYER.with_borrow(|p| match &p.game {
        Some(nes) if port == 1 && nes.keyboard_connected() => KEYBOARD,
        Some(nes) if port < 2 => nes.device(port) as u8,
        _ => 0,
    })
}

/// Press or release a key of the Family BASIC keyboard. `code` is what the
/// browser calls the PC key (`KeyboardEvent.code`). Returns false if there is
/// no keyboard, or none of its keys is at that place.
///
/// # Safety
/// Pass a live allocation containing at least `len` readable bytes.
#[no_mangle]
pub unsafe extern "C" fn keyboard_key(code: *const u8, len: usize, pressed: bool) -> bool {
    let code = str::from_utf8(unsafe { host_bytes(code, len) }).unwrap_or("");
    let Some(key) = keyboard::key_for_code(code) else { return false };
    let typed = with_game(|nes| {
        nes.set_key(key, pressed);
        nes.keyboard_connected()
    });
    typed == Some(true)
}

#[no_mangle]
pub extern "C" fn keyboard_release() {
    with_game(Nes::release_keys);
}

/// The game is from an arcade cabinet: Select drops a coin.
#[no_mangle]
pub extern "C" fn is_vs_system() -> bool {
    PLAYER.with_borrow(|p| p.game.as_ref().is_some_and(|nes| nes.vs_system().is_some()))
}

/// Coordinates outside the 256x240 screen point the gun off-screen.
#[no_mangle]
pub extern "C" fn set_zapper(port: usize, x: i32, y: i32, trigger: bool) {
    let aim = ((0..256).contains(&x) && (0..240).contains(&y)).then_some((x as u8, y as u8));
    update_port(port, |nes| nes.set_zapper(port, aim, trigger));
}

/// Turn the paddle's knob to where the pointer is, `x` pixels into the screen.
#[no_mangle]
pub extern "C" fn set_vaus(port: usize, x: u8, fire: bool) {
    update_port(port, |nes| nes.set_vaus(port, nes_core::paddle_position(x), fire));
}

#[no_mangle]
pub extern "C" fn audio_init(rate: u32) {
    PLAYER.with_borrow_mut(|p| {
        if (8_000..=768_000).contains(&rate) && p.sample_rate != rate {
            p.sample_rate = rate;
            if let Some(nes) = &mut p.game {
                nes.enable_audio(rate);
            }
        }
    });
}

#[no_mangle]
pub extern "C" fn audio_take() -> u32 {
    PLAYER.with_borrow_mut(|p| {
        p.samples.clear();
        if let Some(nes) = &mut p.game {
            nes.take_audio(&mut p.samples);
        }
        p.samples.len() as u32
    })
}

#[no_mangle]
pub extern "C" fn audio_ptr() -> *const f32 {
    PLAYER.with_borrow(|p| p.samples.as_ptr())
}

#[no_mangle]
pub extern "C" fn reset() {
    PLAYER.with_borrow_mut(|p| {
        if let Some(nes) = &mut p.game {
            nes.reset();
            nes.take_audio(&mut p.samples);
            p.samples.clear();
            p.draw();
        }
    });
}

#[no_mangle]
pub extern "C" fn state_save() -> u32 {
    PLAYER.with_borrow_mut(|p| {
        let Some(nes) = &p.game else {
            p.error = "No cartridge loaded".into();
            return 0;
        };
        p.state = nes.save_state();
        p.error.clear();
        p.state.len() as u32
    })
}

#[no_mangle]
pub extern "C" fn state_ptr() -> *const u8 {
    PLAYER.with_borrow(|p| p.state.as_ptr())
}

/// # Safety
/// Pass a live allocation containing at least `len` readable bytes.
#[no_mangle]
pub unsafe extern "C" fn state_load(data: *const u8, len: usize) -> i32 {
    let bytes = unsafe { host_bytes(data, len) };
    PLAYER.with_borrow_mut(|p| {
        let Some(nes) = &mut p.game else {
            p.error = "No cartridge loaded".into();
            return 1;
        };
        if let Err(error) = nes.load_state(bytes) {
            p.error = error;
            return 1;
        }
        p.samples.clear();
        p.draw();
        p.error.clear();
        0
    })
}

/// Start and length of the game's battery RAM, also after a panic.
fn battery() -> Option<(*const u8, usize)> {
    PLAYER.with(|p| {
        // SAFETY: there is one thread, and no export calls back into
        // JavaScript, so no other call is running. If the player is still
        // marked as borrowed, that call has trapped and will never go on.
        let p = unsafe { &*p.as_ptr() };
        p.game.as_ref().and_then(Nes::battery_ram).map(|ram| (ram.as_ptr(), ram.len()))
    })
}

#[no_mangle]
pub extern "C" fn sram_len() -> usize {
    battery().map_or(0, |(_, len)| len)
}

#[no_mangle]
pub extern "C" fn sram_ptr() -> *const u8 {
    battery().map_or(ptr::null(), |(start, _)| start)
}

/// Returns 0 for an exact fit, 1 if refused, or 2 if only the common part was copied.
///
/// # Safety
/// The source must contain `len` readable bytes and must not alias emulator memory.
#[no_mangle]
pub unsafe extern "C" fn sram_load(data: *const u8, len: usize) -> i32 {
    let bytes = unsafe { host_bytes(data, len) };
    match with_game(|nes| nes.load_battery_ram(bytes)) {
        Some(BatteryFit::Exact) => 0,
        Some(BatteryFit::Refused) | None => 1,
        Some(BatteryFit::Partial) => 2,
    }
}

/// Whether this battery file is certainly another game's (see `nes_core`).
///
/// # Safety
/// `data` must address `len` readable bytes.
#[no_mangle]
pub unsafe extern "C" fn sram_of_another_game(data: *const u8, len: usize) -> bool {
    let bytes = unsafe { host_bytes(data, len) };
    with_game(|nes| nes.is_battery_of_another_game(bytes)).unwrap_or(false)
}

/// What is missing from the game's file, in words for the player.
#[no_mangle]
pub extern "C" fn damage_ptr() -> *const u8 {
    PLAYER.with_borrow(|p| p.game.as_ref().and_then(Nes::damage).map_or(ptr::null(), str::as_ptr))
}

#[no_mangle]
pub extern "C" fn damage_len() -> usize {
    PLAYER.with_borrow(|p| p.game.as_ref().and_then(Nes::damage).map_or(0, str::len))
}

/// The `rom_crc32` that the same disk has in another kind of file, or 0.
#[no_mangle]
pub extern "C" fn twin_crc32() -> u32 {
    PLAYER.with_borrow(|p| p.game.as_ref().and_then(Nes::twin_crc32).unwrap_or(0))
}

#[no_mangle]
pub extern "C" fn rom_crc32() -> u32 {
    PLAYER.with_borrow(|p| p.game.as_ref().map_or(0, Nes::rom_crc32))
}

#[no_mangle]
pub extern "C" fn mapper_id() -> u32 {
    PLAYER.with_borrow(|p| p.game.as_ref().map_or(0, |nes| nes.mapper_id.into()))
}

#[no_mangle]
pub extern "C" fn frame_rate_milli() -> u32 {
    PLAYER.with_borrow(|p| {
        p.game
            .as_ref()
            .map_or(0, |nes| (nes.region.frame_rate() * 1000.0).round() as u32)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A looping program with a battery.
    fn cartridge(tag: u8) -> Vec<u8> {
        let mut rom = vec![0; 16 + 0x4000];
        rom[..8].copy_from_slice(b"NES\x1a\x01\0\x02\0");
        rom[16..19].copy_from_slice(&[0x4c, 0x00, 0x80]); // JMP $8000
        rom[19] = tag;
        rom[16 + 0x3ffd] = 0x80;
        rom
    }

    fn load(rom: &[u8]) -> i32 {
        unsafe { load_rom(rom.as_ptr(), rom.len(), ptr::null(), 0) }
    }

    fn bytes(start: *const u8, len: usize) -> Vec<u8> {
        if len == 0 { Vec::new() } else { unsafe { slice::from_raw_parts(start, len) }.to_vec() }
    }

    fn state() -> Vec<u8> {
        let len = state_save() as usize;
        bytes(state_ptr(), len)
    }

    fn message() -> String {
        String::from_utf8(bytes(last_error_ptr(), last_error_len())).unwrap()
    }

    /// Everything JavaScript can call, in an order that makes no sense.
    fn call_everything() {
        run_frame();
        reset();
        for port in [0, 1, 2, usize::MAX] {
            set_buttons(port, 0xff);
            for kind in [0, 1, 2, 3, 255] {
                set_device(port, kind);
                set_zapper(port, 5, 5, true);
                set_zapper(port, -1, i32::MAX, false);
                set_vaus(port, 200, true);
                get_device(port);
            }
            port_read(port);
        }
        for rate in [0, 1, 48_000, u32::MAX] {
            audio_init(rate);
        }
        audio_take();
        audio_ptr();
        set_ntsc(true);
        assert!(frame_width() > WIDTH);
        run_frame();
        set_ntsc(false);
        frame_ptr();
        flip_disk();
        keyboard_release();
        is_vs_system();
        let _ = (disk_sides(), disk_inserted(), mapper_id(), rom_crc32(), frame_rate_milli());
        assert!(damage_ptr().is_null());
        assert_eq!((damage_len(), twin_crc32()), (0, 0));
        forget_fds_bios();
        unsafe {
            assert!(!sram_of_another_game(ptr::null(), 0));
            assert_eq!(set_fds_bios(ptr::null(), 0x2000), 1);
            assert_eq!(state_load(ptr::null(), 0), 1);
            assert_eq!(sram_load(ptr::null(), 0), 1);
            assert!(!keyboard_key(ptr::null(), 0, true));
            dealloc(alloc(0), 0);
            dealloc(alloc(5), 5);
        }
        assert!(alloc(usize::MAX).is_null());
        last_error_ptr();
    }

    #[test]
    fn any_order_of_calls_is_safe() {
        call_everything();
        assert!(frame_ptr().is_null() && sram_ptr().is_null());
        assert_eq!((sram_len(), state_save(), rom_crc32()), (0, 0, 0));
        assert_eq!(load(&cartridge(1)), 0);
        call_everything();
        assert!(!frame_ptr().is_null());
        assert_eq!(sram_len(), 0x2000);
    }

    #[test]
    fn a_file_that_does_not_load_changes_nothing() {
        audio_init(48_000);
        assert_eq!(load(&cartridge(1)), 0);
        assert_eq!(unsafe { sram_load([7; 0x2000].as_ptr(), 0x2000) }, 0);
        run_frame();
        audio_take();
        let before = (state(), rom_crc32(), sram_len(), bytes(sram_ptr(), sram_len()), frame_rate_milli());
        let mut unknown_board = cartridge(2);
        unknown_board[6] |= 0x30;
        unknown_board[7] |= 0xa0; // mapper 163
        let mut disk = b"\x01*NINTENDO-HVC*".to_vec();
        disk.resize(65500, 0);
        for (file, result) in [(&[][..], 1), (b"NES\x1a", 1), (&unknown_board, 1), (&disk, 2)] {
            assert_eq!(load(file), result);
            assert!(!message().is_empty());
            let after = (state(), rom_crc32(), sram_len(), bytes(sram_ptr(), sram_len()), frame_rate_milli());
            assert!(before == after);
        }
        // States of another game, or cut short, neither.
        let own = state();
        assert_eq!(load(&cartridge(2)), 0);
        let other = state();
        for bad in [&own[..], &other[..100], &[]] {
            assert_eq!(unsafe { state_load(bad.as_ptr(), bad.len()) }, 1);
            assert!(!message().is_empty() && state() == other);
        }
    }

    #[test]
    fn a_disk_brings_what_the_page_has_to_know_about_it() {
        let set_bios = |bios: &[u8]| unsafe { set_fds_bios(bios.as_ptr(), bios.len()) };
        let side = |name: &[u8; 3]| {
            let mut side = b"\x01*NINTENDO-HVC*\x01".to_vec();
            side.extend_from_slice(name);
            side.resize(65500, 0);
            side
        };
        let (one, other) = (side(b"ONE"), side(b"TWO"));
        assert_eq!((set_bios(&[0; 0x2000]), set_bios(&[0xea; 100])), (2, 1));
        assert_eq!(load(&one), 2, "neither will do");
        assert_eq!(set_bios(&[0xea; 0x2000]), 0);
        assert_eq!(set_bios(&[0; 0x2000]), 2);
        assert_eq!(load(&other), 0, "the good one stays");
        let foreign = bytes(sram_ptr(), sram_len());
        assert_eq!(load(&one), 0);
        assert_eq!(damage_len(), 0);
        let own = bytes(sram_ptr(), sram_len());
        assert!(unsafe { sram_of_another_game(foreign.as_ptr(), foreign.len()) });
        assert!(!unsafe { sram_of_another_game(own.as_ptr(), own.len()) });
        let crc = rom_crc32();
        let file = [&b"FDS\x1a\x02\0\0\0\0\0\0\0\0\0\0\0"[..], &one].concat();
        assert_eq!(load(&file), 0);
        assert_eq!(twin_crc32(), crc);
        let damage = bytes(damage_ptr(), damage_len());
        assert!(std::str::from_utf8(&damage).unwrap().contains("side 2"));
        forget_fds_bios();
        run_frame();
        assert_eq!(load(&one), 2);
    }

    #[test]
    fn the_family_basic_keyboard_is_a_device_of_port_two() {
        let key = |code: &str, pressed| unsafe { keyboard_key(code.as_ptr(), code.len(), pressed) };
        assert!(!key("KeyA", true), "no game");
        assert_eq!(load(&cartridge(1)), 0);
        assert!(!key("KeyA", true), "no keyboard");
        for (kind, now) in [(3, 3), (1, 1), (3, 3), (0, 0), (2, 2), (3, 3), (7, 3)] {
            set_device(1, kind);
            assert_eq!(get_device(1), now);
            assert_eq!(key("KeyA", true), now == 3);
        }
        assert!(key("KeyA", false) && !key("Tab", true) && !key("F9", true) && !key("\u{e9}", true));
        set_device(0, 3);
        assert_eq!((get_device(0), get_device(1)), (0, 3));
        assert!(!is_vs_system());
        // The same board in a cabinet (iNES 1.0 flag 7, bit 0): its controls are fixed.
        let mut arcade = cartridge(1);
        arcade[7] |= 1;
        assert_eq!(load(&arcade), 0);
        assert!(is_vs_system());
        for kind in [1, 2, 3] {
            set_device(1, kind);
            assert_eq!(get_device(1), 0);
        }
    }

    #[test]
    fn the_page_hears_whether_the_game_has_looked_at_a_port() {
        assert!(!port_read(0), "no game");
        // Waits for the picture to end four times, then reads controller 1.
        let mut rom = cartridge(1);
        let code = [
            0xa2, 4, 0x2c, 0x02, 0x20, 0x10, 0xfb, 0xca, 0xd0, 0xf8, // LDX #4; wait: BIT $2002; BPL wait; DEX; BNE wait
            0xad, 0x16, 0x40, 0x4c, 0x00, 0x80, // LDA $4016; JMP $8000
        ];
        let end = rom.len();
        for bank in [16, end - 0x4000] {
            rom[bank..bank + code.len()].copy_from_slice(&code);
            rom[bank + 13 + 1..bank + 13 + 3].copy_from_slice(&[0x00, 0x80]);
        }
        rom[end - 4..end - 2].copy_from_slice(&[0x00, 0x80]);
        assert_eq!(load(&rom), 0);
        let mut looks = Vec::new();
        for _ in 0..24 {
            set_buttons(0, 1);
            set_buttons(1, 1);
            assert!(!port_read(0), "not before the frame");
            run_frame();
            looks.push(port_read(0));
            assert!(!port_read(1) && !port_read(2));
        }
        let looks: Vec<usize> = (0..24).filter(|&i| looks[i]).collect();
        assert!((5..=6).contains(&looks.len()) && looks.windows(2).all(|two| two[1] - two[0] >= 4), "{looks:?}");
        // One look counts until there is new input.
        set_buttons(0, 0);
        for _ in 0..6 {
            run_frame();
        }
        assert!(port_read(0));
        set_zapper(1, 0, 0, true);
        assert!(port_read(0) && !port_read(1));
    }

    #[test]
    fn the_battery_can_be_read_after_a_crash() {
        assert_eq!(load(&cartridge(1)), 0);
        assert_eq!(unsafe { sram_load([0x5a; 0x2000].as_ptr(), 0x2000) }, 0);
        // What a panic in `run_frame` leaves behind.
        PLAYER.with(|p| std::mem::forget(p.borrow_mut()));
        assert!(PLAYER.with(|p| p.try_borrow().is_err()));
        assert_eq!(bytes(sram_ptr(), sram_len()), [0x5a; 0x2000]);
    }
}
