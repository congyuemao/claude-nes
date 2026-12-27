//! Native SDL3 frontend. The benchmark path returns before any SDL initialization.

// Release builds on Windows are GUI programs, so double-clicking the player
// opens no console window. `console::attach` still prints to a terminal it
// was started from, and errors without a console go to a message box.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

/// Print to the terminal, if there still is one. `eprintln!` would end the
/// player when the terminal it was started from is gone.
macro_rules! log {
    ($($arg:tt)*) => {{
        use std::io::Write;
        let _ = writeln!(std::io::stderr(), $($arg)*);
    }};
}

mod audio;
mod battery;
mod files;
mod game;
mod input;
mod session;
mod shutdown;
mod video;
#[cfg(test)]
mod window_tests;

use audio::Playback;
use game::SaveKind;
use input::Input;
use nes_core::{InputDevice, Nes};
use sdl3::event::{Event, WindowEvent};
use sdl3::filesystem::{get_user_folder, Folder};
use sdl3::keyboard::Scancode;
use sdl3::messagebox::MessageBoxFlag;
use session::{OpenError, Session};
use std::ffi::OsStr;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::{Duration, Instant};
use video::Screen;

const USAGE: &str =
    "Usage: claude-nes [path/to/game.nes]\n       claude-nes --headless-smoke <rom> <frames>";

fn positive_count(arg: Option<&OsStr>) -> Result<u64, String> {
    arg.and_then(OsStr::to_str)
        .and_then(|s| s.parse().ok())
        .filter(|n| *n > 0)
        .ok_or_else(|| format!("Expected a positive frame count.\n{USAGE}"))
}

fn smoke(path: &Path, frames: u64) -> Result<(), String> {
    let mut nes = game::open_rom(path)?;
    let start = Instant::now();
    for _ in 0..frames {
        nes.run_frame();
    }
    let seconds = start.elapsed().as_secs_f64();
    println!(
        "{frames} frames in {seconds:.3} s ({:.1} frames/s)",
        frames as f64 / seconds
    );
    Ok(())
}

fn main() -> ExitCode {
    let has_console = console::attach();
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            if has_console || std::env::args_os().any(|arg| arg == "--exit-after-frames") {
                log!("{e}");
            } else {
                let _ = sdl3::messagebox::show_simple_message_box(MessageBoxFlag::ERROR, "claude-nes", &e, None);
            }
            ExitCode::FAILURE
        }
    }
}

#[cfg(all(windows, not(debug_assertions)))]
mod console {
    use std::ffi::c_void;

    extern "system" {
        fn AttachConsole(process: u32) -> i32;
        fn GetStdHandle(which: u32) -> *mut c_void;
    }
    const ATTACH_PARENT_PROCESS: u32 = u32::MAX;
    const STD_ERROR_HANDLE: u32 = -12i32 as u32;

    /// Use inherited handles (pipes, redirection) or the parent's console.
    /// Returns false when started from Explorer, with nowhere to print.
    pub fn attach() -> bool {
        // SAFETY: plain Win32 calls without pointers passed in.
        unsafe {
            let inherited = GetStdHandle(STD_ERROR_HANDLE);
            !(inherited.is_null() || inherited as isize == -1) || AttachConsole(ATTACH_PARENT_PROCESS) != 0
        }
    }
}

#[cfg(not(all(windows, not(debug_assertions))))]
mod console {
    pub fn attach() -> bool {
        true
    }
}

fn run() -> Result<(), String> {
    let mut args = std::env::args_os().skip(1).peekable();
    if args.peek().is_some_and(|a| a == "--headless-smoke") {
        args.next();
        let path = args.next().ok_or(USAGE)?;
        let frames = positive_count(args.next().as_deref())?;
        if args.next().is_some() {
            return Err(USAGE.into());
        }
        return smoke(Path::new(&path), frames);
    }

    let mut path = None;
    let mut limit = None;
    while let Some(arg) = args.next() {
        match arg.to_str() {
            Some("--help" | "-h") => {
                println!("{USAGE}\n\n{}", input::HELP);
                return Ok(());
            }
            Some("--exit-after-frames") if limit.is_none() => {
                limit = Some(positive_count(args.next().as_deref())?)
            }
            Some(s) if s.starts_with('-') => return Err(USAGE.into()),
            _ if path.is_none() => path = Some(PathBuf::from(arg)),
            _ => return Err(USAGE.into()),
        }
    }
    if limit.is_some() && path.is_none() {
        return Err("--exit-after-frames requires a ROM".into());
    }
    desktop(path.as_deref(), limit)
}

fn desktop(path: Option<&Path>, limit: Option<u64>) -> Result<(), String> {
    // Closing the window asks once, not a second time by quitting.
    sdl3::hint::set("SDL_QUIT_ON_LAST_WINDOW_CLOSE", "0");
    let sdl = sdl3::init().map_err(|e| e.to_string())?;
    let canvas = video::canvas(&sdl)?;
    let textures = canvas.texture_creator();
    let mut screen = Screen::new(canvas, &textures)?;
    screen.unattended = limit.is_some();
    let playback = Playback::open(&sdl)
        .map_err(|e| log!("SDL audio unavailable: {e}. Using the ROM frame timer."))
        .ok();
    // Easy to find for the player, and it exists already.
    let documents = get_user_folder(Folder::DOCUMENTS).ok().map(Path::to_owned);
    let mut session = Session::new(playback, documents);
    let mut input = Input::new(&sdl);
    let mut events = sdl.event_pump().map_err(|e| e.to_string())?;

    shutdown::listen();
    if let Some(path) = path {
        open_game(path, &screen, &mut session)?;
    }
    // Save as well if the loop ends with an error, or panics: the progress up
    // to then is still in the console's memory.
    let looping = || event_loop(&mut screen, &mut session, &mut input, &mut events, limit);
    let result = catch_unwind(AssertUnwindSafe(looping))
        .unwrap_or_else(|_| Err("The player stopped because of an error of its own. (播放器内部出错，已停止运行。)".into()));
    let unsaved = session.put_away();
    shutdown::saved();
    if shutdown::requested() {
        // Nobody is there to read messages, and Windows is waiting.
        screen.unattended = true;
    }
    show_messages(&screen, &mut session);
    unsaved.map_err(|e| format!("Not saved (没能存档): {e}"))?;
    result
}

fn show_messages(screen: &Screen, session: &mut Session) {
    let messages = std::mem::take(&mut session.messages);
    if !messages.is_empty() {
        messages.iter().for_each(|message| screen.show(message));
        session.restart_clock();
    }
}

/// Open a game in place of the running one, unless the player would rather
/// keep progress that cannot be saved.
fn open_game(path: &Path, screen: &Screen, session: &mut Session) -> Result<(), String> {
    let mut result = session.load(path, false);
    if let (Err(OpenError::Unsaved(e)), false) = (&result, screen.unattended) {
        // No answer is no permission: the game goes on.
        let leave = screen.may_lose_progress(e) == Some(true);
        session.restart_clock();
        if !leave {
            return Ok(());
        }
        result = session.load(path, true);
    }
    if let Err(OpenError::Unsaved(e) | OpenError::Game(e)) = result {
        if screen.unattended {
            return Err(e);
        }
        screen.error("Could not open ROM (无法打开游戏)", &e);
        session.restart_clock();
    }
    Ok(())
}

/// What the window loop keeps between iterations, apart from the game.
struct Loop {
    started: Instant,
    /// Frames run so far, for `--exit-after-frames`.
    total: u64,
    limit: Option<u64>,
    fps_start: Instant,
    fps_frames: u32,
    /// The title shows a notice (saved, loaded, ...) instead of the fps until then.
    notice_until: Instant,
    last_battery_save: Instant,
    slot: u8,
    /// Closing the window again before this gives up progress that cannot be
    /// saved. For systems on which the player cannot be asked.
    close_again_until: Instant,
    /// The keys go to the game's own keyboard (Family BASIC).
    typing: bool,
    /// Last position of the Arkanoid paddle's knob (kept while the mouse is outside).
    paddle: u8,
    redraw: bool,
}

fn event_loop(
    screen: &mut Screen,
    session: &mut Session,
    input: &mut Input,
    events: &mut sdl3::EventPump,
    limit: Option<u64>,
) -> Result<(), String> {
    let now = Instant::now();
    let mut state = Loop {
        started: now,
        total: 0,
        limit,
        fps_start: now,
        fps_frames: 0,
        notice_until: now,
        last_battery_save: now,
        slot: 1,
        close_again_until: now,
        typing: false,
        paddle: 128,
        redraw: true,
    };
    let mut wait_ms = 0;
    greet(screen, session, &mut state)?;

    loop {
        if shutdown::requested() {
            return Ok(());
        }
        // Waiting wakes on input as well as timeout, including on the drop screen.
        let first = if wait_ms > 0 {
            events.wait_event_timeout_ms(wait_ms)
        } else {
            None
        };
        for event in first.into_iter().chain(events.poll_iter()) {
            if handle_event(event, screen, session, input, &mut state)? == Flow::Quit {
                if let (Err(e), false) = (session.put_away(), screen.unattended || shutdown::requested()) {
                    let leave = screen.may_lose_progress(&e).unwrap_or_else(|| {
                        let again = Instant::now() < state.close_again_until;
                        state.close_again_until = Instant::now() + Duration::from_secs(10);
                        again
                    });
                    if !leave {
                        if Instant::now() < state.close_again_until {
                            screen.set_title("NOT SAVED! Close again to lose it (没能存档！再关一次就丢掉)")?;
                            state.notice_until = state.close_again_until;
                        }
                        session.restart_clock();
                        continue;
                    }
                    session.game = None;
                }
                return Ok(());
            }
        }

        let keyboard = events.keyboard_state();
        let fast = keyboard.is_scancode_pressed(Scancode::Tab);
        if fast != session.fast {
            session.fast = fast;
            session.restart_clock();
        }
        if let Some(game) = &mut session.game {
            aim_port_2(&mut game.nes, screen, &events.mouse_state(), &mut state.paddle);
            // A loaded state can bring another device.
            state.typing &= game.nes.keyboard_connected();
            let keys = input::family_keys(|key| state.typing && keyboard.is_scancode_pressed(key));
            for (key, held) in keys.into_iter().enumerate() {
                game.nes.set_key(key as u8, held);
            }
        }
        let remaining = state.limit.unwrap_or(u64::MAX) - state.total;
        let count = session.run_due(input.buttons(&keyboard, state.typing), remaining);
        state.total += u64::from(count);
        state.fps_frames += count;
        if state.redraw || count > 0 {
            screen.draw(session.game.as_ref().map(|g| &g.nes), session.paused)?;
            state.redraw = false;
        }
        if state.limit == Some(state.total) {
            println!(
                "Completed {} frames in {:.3} s",
                state.total,
                state.started.elapsed().as_secs_f64()
            );
            return Ok(());
        }

        let now = Instant::now();
        if now - state.last_battery_save >= Duration::from_secs(10) {
            session.autosave();
            state.last_battery_save = now;
        }
        show_messages(screen, session);
        if now >= state.notice_until && now - state.fps_start >= Duration::from_secs(1) {
            let fps = f64::from(state.fps_frames) / (now - state.fps_start).as_secs_f64();
            screen.set_title(&session.title(fps))?;
            state.fps_frames = 0;
            state.fps_start = now;
        }
        wait_ms = if session.game.is_none() || session.paused {
            100
        } else if count == 0 {
            2
        } else {
            0
        };
    }
}

#[derive(PartialEq)]
enum Flow {
    Continue,
    Quit,
}

fn handle_event(
    event: Event,
    screen: &mut Screen,
    session: &mut Session,
    input: &mut Input,
    state: &mut Loop,
) -> Result<Flow, String> {
    match event {
        Event::Quit { .. }
        | Event::AppTerminating { .. }
        | Event::Window {
            win_event: WindowEvent::CloseRequested,
            ..
        } => return Ok(Flow::Quit),
        Event::DropFile { filename, .. } => {
            let path = Path::new(&filename);
            if let Some(kind) = SaveKind::from_path(path) {
                match session.import(path, kind) {
                    Ok(notice) => {
                        screen.set_title(notice)?;
                        state.notice_until = Instant::now() + Duration::from_secs(2);
                    }
                    Err(e) => screen.error("Could not import save (无法导入存档)", &e),
                }
                session.restart_clock();
                state.redraw = true;
                return Ok(Flow::Continue);
            }
            open_game(path, screen, session)?;
            greet(screen, session, state)?;
        }
        Event::KeyDown {
            scancode: Some(key),
            keymod,
            repeat: false,
            ..
        } => {
            if key == Scancode::F12 {
                screen.set_title(switch_typing(session, state))?;
                state.notice_until = Instant::now() + Duration::from_secs(4);
                return Ok(Flow::Continue);
            }
            if state.typing && !matches!(key, Scancode::F9 | Scancode::F11) {
                return Ok(Flow::Continue);
            }
            if let Some(notice) = game_key(key, session, state) {
                screen.set_title(&notice)?;
                state.notice_until = Instant::now() + Duration::from_secs(2);
                return Ok(Flow::Continue);
            }
            match key {
                Scancode::Escape => return Ok(Flow::Quit),
                Scancode::F1 => {
                    // The computer can be shut down while the box is open.
                    session.autosave();
                    screen.message_box(MessageBoxFlag::INFORMATION, "Controls (按键说明)", input::HELP);
                    session.restart_clock();
                }
                Scancode::F9 => {
                    screen.toggle_ntsc()?;
                    state.redraw = true;
                }
                Scancode::O if input::ctrl(keymod) => {
                    screen.set_title("Drop a .nes or .fds file onto the window to open it.")?;
                    state.notice_until = Instant::now() + Duration::from_secs(2);
                }
                Scancode::F11 => screen.toggle_fullscreen()?,
                Scancode::Return if input::alt(keymod) => screen.toggle_fullscreen()?,
                Scancode::P if session.game.is_some() => {
                    session.paused = !session.paused;
                    session.restart_clock();
                    state.redraw = true;
                }
                Scancode::R if input::ctrl(keymod) => {
                    if let Some(game) = &mut session.game {
                        game.nes.reset();
                        session.restart_clock();
                        state.redraw = true;
                    }
                }
                _ => {}
            }
        }
        Event::GamepadAdded { .. } | Event::GamepadRemoved { .. } => input.refresh(),
        Event::Window { .. } => state.redraw = true,
        _ => {}
    }
    Ok(Flow::Continue)
}

/// A game was opened: show its name, and what a player could not guess.
fn greet(screen: &mut Screen, session: &Session, state: &mut Loop) -> Result<(), String> {
    let now = Instant::now();
    state.fps_frames = 0;
    state.fps_start = now;
    state.redraw = true;
    let nes = session.game.as_ref().map(|game| &game.nes);
    state.typing = nes.is_some_and(Nes::keyboard_connected);
    let hint = if state.typing {
        "The keyboard types into the game. F12: normal keys (键盘直接输入游戏，按 F12 换回普通按键)"
    } else if nes.is_some_and(|nes| nes.vs_system().is_some()) {
        "Arcade game: Select = coin, Start = play (街机游戏：Select 投币，Start 开始)"
    } else {
        return screen.set_title(&session.title(0.0));
    };
    state.notice_until = now + Duration::from_secs(8);
    screen.set_title(hint)
}

fn switch_typing(session: &Session, state: &mut Loop) -> &'static str {
    match &session.game {
        Some(game) if game.nes.keyboard_connected() => {}
        Some(game) if game.nes.vs_system().is_some() => return "An arcade cabinet has no keyboard (街机没有键盘)",
        _ => return "This game has no keyboard. F6 connects one (这个游戏没有接键盘，按 F6 可以接上)",
    }
    state.typing = !state.typing;
    if state.typing {
        "The keyboard types into the game (键盘直接输入游戏)"
    } else {
        "Normal keys. F12: type into the game (普通按键，按 F12 输入游戏)"
    }
}

/// Keys that act on the running game: state slots, the port 2 device and the
/// disk side. Returns the notice for the title bar, or `None` for other keys.
fn game_key(key: Scancode, session: &mut Session, state: &mut Loop) -> Option<String> {
    let game = session.game.as_mut()?;
    let slot = state.slot;
    let notice = match key {
        Scancode::_1 | Scancode::_2 | Scancode::_3 | Scancode::_4 => {
            state.slot = match key {
                Scancode::_1 => 1,
                Scancode::_2 => 2,
                Scancode::_3 => 3,
                _ => 4,
            };
            format!("Selected slot {}", state.slot)
        }
        Scancode::F5 => match game.save_state(slot) {
            Ok(()) => format!("Saved slot {slot}"),
            Err(e) => {
                // The title is not visible in fullscreen, and a player who
                // believes in this state would load the old one later.
                session.messages.push(session::Message {
                    title: "State not saved (即时存档失败)",
                    text: format!("Slot {slot}: {e}"),
                });
                format!("Slot {slot}: not saved")
            }
        },
        Scancode::F6 if game.nes.vs_system().is_some() => "An arcade cabinet has fixed controls".to_owned(),
        Scancode::F6 => {
            let nes = &mut game.nes;
            let name = if nes.keyboard_connected() {
                nes.connect_keyboard(false);
                "Controller"
            } else {
                match nes.device(1) {
                    InputDevice::Joypad => nes.set_device(1, InputDevice::Zapper),
                    InputDevice::Zapper => nes.set_device(1, InputDevice::Vaus),
                    InputDevice::Vaus => nes.connect_keyboard(true),
                }
                match nes.device(1) {
                    InputDevice::Zapper => "Zapper",
                    InputDevice::Vaus => "Arkanoid paddle",
                    InputDevice::Joypad => "Family BASIC keyboard. F12: type into it",
                }
            };
            format!("Port 2: {name}")
        }
        Scancode::F7 => match game.nes.flip_disk() {
            Some(side) => format!("Inserting {}", nes_core::disk_side_name(side)),
            None => "Not a Famicom Disk System game".to_owned(),
        },
        Scancode::F8 => match game.load_state(slot) {
            Ok(()) => {
                session.restart_clock();
                state.redraw = true;
                format!("Loaded slot {slot}")
            }
            Err(e) => format!("Slot {slot}: {e}"),
        },
        _ => return None,
    };
    Some(notice)
}

/// The Zapper or Arkanoid paddle on port 2 follows the mouse.
fn aim_port_2(nes: &mut Nes, screen: &Screen, mouse: &sdl3::mouse::MouseState, paddle: &mut u8) {
    let device = nes.device(1);
    if device == InputDevice::Joypad {
        return;
    }
    let aim = screen.pointer(mouse);
    let fire = mouse.left() && screen.canvas.window().has_mouse_focus();
    if device == InputDevice::Zapper {
        nes.set_zapper(1, aim, fire);
    } else {
        if let Some((x, _)) = aim {
            *paddle = nes_core::paddle_position(x);
        }
        nes.set_vaus(1, *paddle, fire);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_headless_check_opens_games_like_the_window() {
        let rom = game::tests::battery_game("smoke");
        smoke(&rom, 2).unwrap();
        // A disk is a game too. This BIOS does nothing.
        let disk = rom.with_file_name("disk.fds");
        let mut image = b"\x01*NINTENDO-HVC*".to_vec();
        image.resize(65500, 0);
        std::fs::write(&disk, image).unwrap();
        std::fs::write(rom.with_file_name("disksys.rom"), [0; 0x2000]).unwrap();
        smoke(&disk, 1).unwrap();
        // The name says that this one is a European game.
        let european = rom.with_file_name("Game (E).nes");
        std::fs::copy(&rom, &european).unwrap();
        assert_eq!(game::open_rom(&european).unwrap().region, nes_core::Region::Pal);
        std::fs::remove_dir_all(rom.parent().unwrap()).unwrap();
    }
}
