//! Single-threaded C ABI. All exported buffers are borrowed until the next mutating
//! call. JavaScript must also refresh typed views whenever WebAssembly memory grows.

use nes_core::{ntsc, palette, BatteryFit, InputDevice, LoadError, Nes, WIDTH};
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
/// European game (see `Nes::apply_name_region`). Returns 0, or 1 with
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

/// Keep the Famicom Disk System BIOS for `load_rom` (returns 0, or 1 if it
/// is not 8 KiB).
///
/// # Safety
/// `data` must address `len` readable bytes from a live host allocation.
#[no_mangle]
pub unsafe extern "C" fn set_fds_bios(data: *const u8, len: usize) -> i32 {
    if data.is_null() || len != 0x2000 {
        return 1;
    }
    let bytes = unsafe { host_bytes(data, len) };
    PLAYER.with_borrow_mut(|p| p.fds_bios = bytes.to_vec());
    0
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
        with_game(update);
    }
}

#[no_mangle]
pub extern "C" fn set_buttons(port: usize, bits: u8) {
    update_port(port, |nes| nes.set_buttons(port, bits));
}

#[no_mangle]
pub extern "C" fn set_device(port: usize, kind: u8) {
    let device = match kind {
        0 => InputDevice::Joypad,
        1 => InputDevice::Zapper,
        2 => InputDevice::Vaus,
        _ => return,
    };
    update_port(port, |nes| nes.set_device(port, device));
}

#[no_mangle]
pub extern "C" fn get_device(port: usize) -> u8 {
    PLAYER.with_borrow(|p| {
        p.game
            .as_ref()
            .filter(|_| port < 2)
            .map_or(0, |nes| nes.device(port) as u8)
    })
}

/// Coordinates outside the 256x240 screen point the gun off-screen.
#[no_mangle]
pub extern "C" fn set_zapper(port: usize, x: i32, y: i32, trigger: bool) {
    let aim = ((0..256).contains(&x) && (0..240).contains(&y)).then_some((x as u8, y as u8));
    update_port(port, |nes| nes.set_zapper(port, aim, trigger));
}

#[no_mangle]
pub extern "C" fn set_vaus(port: usize, position: u8, fire: bool) {
    update_port(port, |nes| nes.set_vaus(port, position, fire));
}

#[no_mangle]
pub extern "C" fn audio_init(rate: u32) {
    PLAYER.with_borrow_mut(|p| {
        if (8_000..=192_000).contains(&rate) && p.sample_rate != rate {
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

#[no_mangle]
pub extern "C" fn sram_len() -> usize {
    PLAYER.with_borrow(|p| {
        p.game
            .as_ref()
            .and_then(Nes::battery_ram)
            .map_or(0, <[u8]>::len)
    })
}

#[no_mangle]
pub extern "C" fn sram_ptr() -> *const u8 {
    PLAYER.with_borrow(|p| {
        p.game
            .as_ref()
            .and_then(Nes::battery_ram)
            .map_or(ptr::null(), <[u8]>::as_ptr)
    })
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
