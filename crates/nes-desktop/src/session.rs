//! Frame scheduling and transitions between normal play, pause and fast-forward,
//! and between games: no game goes away before its progress is safe.

use crate::audio::{Playback, SAMPLE_RATE};
use crate::battery::SaveError;
use crate::files;
use crate::game::{Game, SaveKind};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// Something the player should read, in English and Chinese.
#[derive(Debug, PartialEq)]
pub struct Message {
    pub title: &'static str,
    pub text: String,
}

impl Message {
    fn moved(text: String) -> Self {
        Self { title: "Saved to another file (已存到另一个文件)", text }
    }
}

#[derive(Debug)]
pub enum OpenError {
    /// The game that is running could not be saved, and keeps running.
    Unsaved(String),
    /// The new game does not open. The old one is saved and keeps running.
    Game(String),
}

pub struct Session {
    pub game: Option<Game>,
    pub paused: bool,
    pub fast: bool,
    playback: Option<Playback>,
    samples: Vec<f32>,
    next_frame: Instant,
    /// Messages for the player that nobody has shown yet.
    pub messages: Vec<Message>,
    /// The last autosave failed, and the player knows.
    save_failing: bool,
    /// Where progress goes if the game's folder cannot be written.
    spare_folder: Option<PathBuf>,
}

impl Session {
    pub fn new(playback: Option<Playback>, spare_folder: Option<PathBuf>) -> Self {
        Self {
            game: None,
            paused: false,
            fast: false,
            playback,
            samples: Vec::new(),
            next_frame: Instant::now(),
            messages: Vec::new(),
            save_failing: false,
            spare_folder,
        }
    }

    /// Save while the game goes on. Failing is reported once, not every time.
    pub fn autosave(&mut self) {
        let Some(game) = &mut self.game else { return };
        let result = game.save_within(files::QUICK);
        let failing = matches!(result, Err(SaveError::Failed(_)));
        match result {
            Ok(()) => {}
            Err(e @ SaveError::Moved { .. }) => self.messages.push(Message::moved(e.to_string())),
            Err(SaveError::Failed(_)) if self.save_failing => {}
            Err(SaveError::Failed(e)) => self.messages.push(Message {
                title: "Not saved yet (还没能存档)",
                text: format!(
                    "The progress of this game could not be written:\n{e}\n\
                     You can keep playing. The player tries again every 10 seconds.\n\n\
                     这个游戏的进度没能写入文件，原因见上。可以继续玩，每 10 秒会再试一次。"
                ),
            }),
        }
        self.save_failing = failing;
    }

    /// Save before the game goes away. If its usual file cannot be written,
    /// the progress goes to a new one. An error means that it is nowhere but
    /// in this window.
    pub fn put_away(&mut self) -> Result<(), String> {
        let Some(game) = &mut self.game else { return Ok(()) };
        let reason = match game.save() {
            Ok(()) => return Ok(()),
            Err(e @ SaveError::Moved { .. }) => {
                self.messages.push(Message::moved(e.to_string()));
                return Ok(());
            }
            Err(SaveError::Failed(e)) => e,
        };
        let copy = game.save_copy().map_err(|_| reason.clone())?.display().to_string();
        self.messages.push(Message::moved(format!(
            "The usual save file could not be written:\n{reason}\nThe progress is in\n{copy}\n\
             To go on from it, open the game and drop that file onto the window.\n\n\
             原来的存档文件写不进去，进度已存到上面最后一个文件。以后想接着玩，打开游戏后把那个文件拖进窗口即可。"
        )));
        Ok(())
    }

    /// Open the game at `path` in place of the running one, which is saved
    /// first, also if it is the same game. `discard`: even if that fails.
    pub fn load(&mut self, path: &Path, discard: bool) -> Result<(), OpenError> {
        match self.put_away() {
            Err(e) if !discard => return Err(OpenError::Unsaved(e)),
            _ => {}
        }
        let mut game = match Game::load(path) {
            Ok(game) => game,
            Err(e) => {
                if let Some(game) = &mut self.game {
                    game.stay();
                }
                return Err(OpenError::Game(e));
            }
        };
        game.set_spare_folder(self.spare_folder.clone());
        if self.playback.is_some() {
            game.nes.enable_audio(SAMPLE_RATE);
        }
        if let Some(damage) = game.nes.damage() {
            self.messages.push(Message { title: "Damaged game file (游戏文件不完整)", text: damage.to_owned() });
        }
        if game.save_refused {
            self.messages.push(Message {
                title: "Save not loaded (存档没有载入)",
                text: "The .sav file next to this game does not fit it, so the game starts without it. \
                       The file will be kept as .sav.bak before the game saves.\n\n\
                       游戏旁边的 .sav 存档与它不匹配，这次不带存档开始。游戏存档之前会先把那个文件留成 .sav.bak。"
                    .into(),
            });
        }
        self.game = Some(game);
        self.save_failing = false;
        self.paused = false;
        self.restart_clock();
        Ok(())
    }

    /// Load a dropped state or battery save into the running game. Returns a
    /// short notice.
    pub fn import(&mut self, path: &Path, kind: SaveKind) -> Result<&'static str, String> {
        let game = self.game.as_mut().ok_or("Open the game first, then drop the save file. (请先打开游戏，再拖入存档。)")?;
        let (notice, moved) = game.import(path, kind)?;
        self.messages.extend(moved.map(|e| Message::moved(e.to_string())));
        self.restart_clock();
        Ok(notice)
    }

    pub fn restart_clock(&mut self) {
        self.next_frame = Instant::now();
        if let Some(audio) = &mut self.playback {
            if let Err(e) = audio.clear() {
                self.audio_failed(e);
            }
        }
    }

    fn audio_failed(&mut self, error: sdl3::Error) {
        log!("SDL audio failed: {error}. Using the ROM frame timer.");
        self.playback = None;
        self.next_frame = Instant::now();
    }

    fn frames_due(&mut self, fps: f64) -> u32 {
        if !self.fast {
            if let Some(audio) = &self.playback {
                match audio.frames_due(fps) {
                    Ok(count) => return count,
                    Err(e) => self.audio_failed(e),
                }
            }
        }
        // Advance from the previous deadline so render time doesn't accumulate.
        // Discard old debt after a window drag, debugger stop or modal dialog.
        let now = Instant::now();
        if now < self.next_frame {
            return 0;
        }
        let period = Duration::from_secs_f64(1.0 / (fps * if self.fast { 4.0 } else { 1.0 }));
        let late = now - self.next_frame;
        if late > Duration::from_millis(100) {
            self.next_frame = now + period;
            return 1;
        }
        let due = 1 + (late.as_nanos() / period.as_nanos()) as u32;
        self.next_frame += period * due;
        due
    }

    pub fn run_due(&mut self, buttons: [u8; 2], limit: u64) -> u32 {
        let Some(game) = &self.game else { return 0 };
        if self.paused {
            return 0;
        }
        let fps = game.nes.region.frame_rate();
        let due = u64::from(self.frames_due(fps)).min(limit) as u32;
        if due == 0 {
            return 0;
        }

        let game = self.game.as_mut().unwrap();
        for (port, bits) in buttons.into_iter().enumerate() {
            game.nes.set_buttons(port, bits);
        }
        for _ in 0..due {
            game.nes.run_frame();
        }
        self.samples.clear();
        game.nes.take_audio(&mut self.samples);
        if !self.fast {
            if let Some(audio) = &mut self.playback {
                if let Err(e) = audio.queue(&self.samples).and_then(|()| audio.start()) {
                    self.audio_failed(e);
                }
            }
        }
        due
    }

    pub fn title(&self, fps: f64) -> String {
        match &self.game {
            Some(game) if game.nes.disk_sides() > 0 => format!(
                "claude-nes — {} — {} — {:.1} fps",
                game.name,
                game.nes.disk_inserted().map_or("no disk".to_owned(), nes_core::disk_side_name),
                fps
            ),
            Some(game) => format!(
                "claude-nes — {} — mapper {} — {:.1} fps",
                game.name, game.nes.mapper_id, fps
            ),
            None => "claude-nes — Drop a .nes or .fds file here".to_owned(),
        }
    }
}
