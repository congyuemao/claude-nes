//! Frame scheduling and transitions between normal play, pause and fast-forward.

use crate::audio::{Playback, SAMPLE_RATE};
use crate::game::Game;
use std::path::Path;
use std::time::{Duration, Instant};

pub struct Session {
    pub game: Option<Game>,
    pub paused: bool,
    pub fast: bool,
    playback: Option<Playback>,
    samples: Vec<f32>,
    next_frame: Instant,
}

impl Session {
    pub fn new(playback: Option<Playback>) -> Self {
        Self {
            game: None,
            paused: false,
            fast: false,
            playback,
            samples: Vec::new(),
            next_frame: Instant::now(),
        }
    }

    pub fn save(&mut self) -> Result<(), String> {
        if let Some(game) = &mut self.game {
            game.save()?;
        }
        Ok(())
    }

    pub fn load(&mut self, path: &Path) -> Result<(), String> {
        // Flush first, including when the player drops the currently running ROM.
        self.save()?;
        let mut game = Game::load(path)?;
        if self.playback.is_some() {
            game.nes.enable_audio(SAMPLE_RATE);
        }
        self.game = Some(game);
        self.paused = false;
        self.restart_clock();
        Ok(())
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
        eprintln!("SDL audio failed: {error}. Using the ROM frame timer.");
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
