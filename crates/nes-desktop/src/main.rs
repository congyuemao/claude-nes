//! Native SDL3 frontend. The benchmark path returns before any SDL initialization.

// Release builds on Windows are GUI programs, so double-clicking the player
// opens no console window. `console::attach` still prints to a terminal it
// was started from, and errors without a console go to a message box.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod audio;
mod game;
mod input;
mod session;
mod video;

use audio::Playback;
use input::Input;
use nes_core::{InputDevice, Nes};
use sdl3::event::{Event, WindowEvent};
use sdl3::keyboard::Scancode;
use session::Session;
use std::ffi::OsStr;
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
    let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut nes = Nes::from_rom(&bytes)?;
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
            if has_console {
                eprintln!("{e}");
            } else {
                let flags = sdl3::messagebox::MessageBoxFlag::ERROR;
                let _ = sdl3::messagebox::show_simple_message_box(flags, "claude-nes", &e, None);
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
    let sdl = sdl3::init().map_err(|e| e.to_string())?;
    let canvas = video::canvas(&sdl)?;
    let textures = canvas.texture_creator();
    let mut screen = Screen::new(canvas, &textures)?;
    let playback = Playback::open(&sdl)
        .map_err(|e| eprintln!("SDL audio unavailable: {e}. Using the ROM frame timer."))
        .ok();
    let mut session = Session::new(playback);
    let mut input = Input::new(&sdl);
    let mut events = sdl.event_pump().map_err(|e| e.to_string())?;

    if let Some(path) = path {
        if let Err(e) = session.load(path) {
            screen.error("Could not open ROM", &e);
        }
    }
    let result = event_loop(&mut screen, &mut session, &mut input, &mut events, limit);
    // Also flush if a rendering error terminates the loop.
    if let Err(e) = session.save() {
        screen.error("Could not save battery RAM", &e);
        return Err(e);
    }
    result
}

fn event_loop(
    screen: &mut Screen,
    session: &mut Session,
    input: &mut Input,
    events: &mut sdl3::EventPump,
    limit: Option<u64>,
) -> Result<(), String> {
    let start = Instant::now();
    let mut fps_start = start;
    let mut last_save = start;
    let mut slot = 1;
    let mut paddle = 128;
    let mut notice_until = start;
    let mut fps_frames = 0;
    let mut total = 0;
    let mut redraw = true;
    let mut wait_ms = 0;
    screen
        .canvas
        .window_mut()
        .set_title(&session.title(0.0))
        .map_err(|e| e.to_string())?;

    loop {
        // Waiting wakes on input as well as timeout, including on the drop screen.
        let first = if wait_ms > 0 {
            events.wait_event_timeout_ms(wait_ms)
        } else {
            None
        };
        for event in first.into_iter().chain(events.poll_iter()) {
            match event {
                Event::Quit { .. }
                | Event::Window {
                    win_event: WindowEvent::CloseRequested,
                    ..
                } => return Ok(()),
                Event::DropFile { filename, .. } => {
                    match session.load(Path::new(&filename)) {
                        Ok(()) => {
                            fps_frames = 0;
                            fps_start = Instant::now();
                            screen
                                .canvas
                                .window_mut()
                                .set_title(&session.title(0.0))
                                .map_err(|e| e.to_string())?;
                        }
                        Err(e) => screen.error("Could not open ROM", &e),
                    }
                    redraw = true;
                }
                Event::KeyDown {
                    scancode: Some(key),
                    keymod,
                    repeat: false,
                    ..
                } => match key {
                    Scancode::Escape => return Ok(()),
                    Scancode::_1
                    | Scancode::_2
                    | Scancode::_3
                    | Scancode::_4
                    | Scancode::F5
                    | Scancode::F6
                    | Scancode::F7
                    | Scancode::F8 => {
                        let Some(game) = &mut session.game else {
                            continue;
                        };
                        let message = match key {
                            Scancode::F5 => {
                                game.save_state(slot).map(|()| format!("Saved slot {slot}"))
                            }
                            Scancode::F6 => {
                                let (device, name) = match game.nes.device(1) {
                                    InputDevice::Joypad => (InputDevice::Zapper, "Zapper"),
                                    InputDevice::Zapper => (InputDevice::Vaus, "Arkanoid paddle"),
                                    InputDevice::Vaus => (InputDevice::Joypad, "Controller"),
                                };
                                game.nes.set_device(1, device);
                                Ok(format!("Port 2: {name}"))
                            }
                            Scancode::F7 => match game.nes.disk_sides() {
                                0 => Err("not a Famicom Disk System game".to_owned()),
                                sides => {
                                    let next = game.nes.disk_inserted().map_or(0, |s| (s + 1) % sides);
                                    game.nes.insert_disk(Some(next));
                                    Ok(format!("Inserting {}", nes_core::disk_side_name(next)))
                                }
                            },
                            Scancode::F8 => game.load_state(slot).map(|()| {
                                session.restart_clock();
                                redraw = true;
                                format!("Loaded slot {slot}")
                            }),
                            _ => {
                                slot = match key {
                                    Scancode::_1 => 1,
                                    Scancode::_2 => 2,
                                    Scancode::_3 => 3,
                                    _ => 4,
                                };
                                Ok(format!("Selected slot {slot}"))
                            }
                        }
                        .unwrap_or_else(|e| format!("Slot {slot}: {e}"));
                        screen
                            .canvas
                            .window_mut()
                            .set_title(&message)
                            .map_err(|e| e.to_string())?;
                        notice_until = Instant::now() + Duration::from_secs(2);
                    }
                    Scancode::F1 => println!("{}", input::HELP),
                    Scancode::F9 => {
                        screen.toggle_ntsc()?;
                        redraw = true;
                    }
                    Scancode::O if input::ctrl(keymod) => {
                        println!("Drop a .nes or .fds file onto the window to open it.")
                    }
                    Scancode::F11 => screen.toggle_fullscreen()?,
                    Scancode::Return if input::alt(keymod) => screen.toggle_fullscreen()?,
                    Scancode::P if session.game.is_some() => {
                        session.paused = !session.paused;
                        session.restart_clock();
                        redraw = true;
                    }
                    Scancode::R if input::ctrl(keymod) => {
                        if let Some(game) = &mut session.game {
                            game.nes.reset();
                            session.restart_clock();
                            redraw = true;
                        }
                    }
                    _ => {}
                },
                Event::GamepadAdded { .. } | Event::GamepadRemoved { .. } => input.refresh(),
                Event::Window { .. } => redraw = true,
                _ => {}
            }
        }

        let keyboard = events.keyboard_state();
        let fast = keyboard.is_scancode_pressed(Scancode::Tab);
        if fast != session.fast {
            session.fast = fast;
            session.restart_clock();
        }
        let remaining = limit.unwrap_or(u64::MAX) - total;
        if let Some(game) = &mut session.game {
            let device = game.nes.device(1);
            if device != InputDevice::Joypad {
                let mouse = events.mouse_state();
                let aim = screen.pointer(&mouse);
                let fire = mouse.left() && screen.canvas.window().has_mouse_focus();
                if device == InputDevice::Zapper {
                    game.nes.set_zapper(1, aim, fire);
                } else {
                    if let Some((x, _)) = aim {
                        paddle = x;
                    }
                    game.nes.set_vaus(1, paddle, fire);
                }
            }
        }
        let count = session.run_due(input.buttons(&keyboard), remaining);
        total += u64::from(count);
        fps_frames += count;
        if redraw || count > 0 {
            screen.draw(
                session.game.as_ref().map(|g| &g.nes),
                session.paused,
            )?;
            redraw = false;
        }
        if limit == Some(total) {
            println!(
                "Completed {total} frames in {:.3} s",
                start.elapsed().as_secs_f64()
            );
            return Ok(());
        }

        let now = Instant::now();
        if now - last_save >= Duration::from_secs(10) {
            if let Err(e) = session.save() {
                eprintln!("Could not save battery RAM: {e}");
            }
            last_save = now;
        }
        if now >= notice_until && now - fps_start >= Duration::from_secs(1) {
            let fps = f64::from(fps_frames) / (now - fps_start).as_secs_f64();
            screen
                .canvas
                .window_mut()
                .set_title(&session.title(fps))
                .map_err(|e| e.to_string())?;
            fps_frames = 0;
            fps_start = now;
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
