//! SDL's logical presentation centers the NES image and fills the letterbox.

use crate::session::Message;
use nes_core::{ntsc, palette, Nes, HEIGHT, WIDTH};
use sdl3::messagebox::{
    show_message_box, show_simple_message_box, ButtonData, ClickedButton, MessageBoxButtonFlag, MessageBoxFlag,
};
use sdl3::pixels::{Color, PixelFormat};
use sdl3::render::{create_renderer, FRect, ScaleMode, Texture, TextureCreator, WindowCanvas};
use sdl3::video::{FullscreenType, WindowContext};
use sdl3::Sdl;

pub fn canvas(sdl: &Sdl) -> Result<WindowCanvas, String> {
    let video = sdl.video().map_err(|e| e.to_string())?;
    let mut window = video
        .window("claude-nes", WIDTH as u32 * 3, HEIGHT as u32 * 3)
        .resizable()
        .position_centered()
        .build()
        .map_err(|e| e.to_string())?;
    window
        .set_minimum_size(WIDTH as u32, HEIGHT as u32)
        .map_err(|e| e.to_string())?;
    let mut canvas = create_renderer(window, None).map_err(|e| e.to_string())?;
    canvas
        .set_logical_size(
            WIDTH as u32,
            HEIGHT as u32,
            sdl3::sys::render::SDL_LOGICAL_PRESENTATION_INTEGER_SCALE,
        )
        .map_err(|e| e.to_string())?;
    // SAFETY: the canvas owns this live renderer. Its safe wrapper has no vsync setter.
    if !unsafe { sdl3::sys::render::SDL_SetRenderVSync(canvas.raw(), 1) } {
        return Err(format!("Could not enable vsync: {}", sdl3::get_error()));
    }
    log!("SDL video: {} (vsync on)", video.current_video_driver());
    Ok(canvas)
}

pub struct Screen<'a> {
    pub canvas: WindowCanvas,
    texture: Texture<'a>,
    textures: &'a TextureCreator<WindowContext>,
    ntsc: Option<ntsc::NtscFilter>,
    palette: Vec<u32>,
    rgba: Vec<u8>,
    /// Nobody is watching: print messages instead of waiting for a click.
    pub unattended: bool,
}

impl<'a> Screen<'a> {
    pub fn new(
        canvas: WindowCanvas,
        textures: &'a TextureCreator<WindowContext>,
    ) -> Result<Self, String> {
        let mut texture = textures
            .create_texture_streaming(PixelFormat::RGBA32, WIDTH as u32, HEIGHT as u32)
            .map_err(|e| e.to_string())?;
        texture.set_scale_mode(ScaleMode::Nearest);
        Ok(Self {
            canvas,
            texture,
            textures,
            ntsc: None,
            palette: palette::ntsc_palette(),
            rgba: Vec::with_capacity(WIDTH * HEIGHT * 4),
            unattended: false,
        })
    }

    pub fn toggle_ntsc(&mut self) -> Result<(), String> {
        let enabled = self.ntsc.is_none();
        let width = if enabled { ntsc::OUTPUT_WIDTH } else { WIDTH };
        let mut texture = self
            .textures
            .create_texture_streaming(PixelFormat::RGBA32, width as u32, HEIGHT as u32)
            .map_err(|e| e.to_string())?;
        texture.set_scale_mode(if enabled {
            ScaleMode::Linear
        } else {
            ScaleMode::Nearest
        });
        self.canvas
            .set_logical_size(
                Self::display_width(enabled) as u32,
                HEIGHT as u32,
                if enabled {
                    sdl3::sys::render::SDL_LOGICAL_PRESENTATION_LETTERBOX
                } else {
                    sdl3::sys::render::SDL_LOGICAL_PRESENTATION_INTEGER_SCALE
                },
            )
            .map_err(|e| e.to_string())?;
        self.texture = texture;
        self.ntsc = enabled.then(ntsc::NtscFilter::new);
        Ok(())
    }

    fn display_width(ntsc: bool) -> usize {
        if ntsc {
            (WIDTH * 8 + 3) / 7
        } else {
            WIDTH
        }
    }

    pub fn draw(&mut self, nes: Option<&Nes>, paused: bool) -> Result<(), String> {
        self.canvas.set_draw_color(Color::BLACK);
        self.canvas.clear();
        if let Some(nes) = nes {
            let width = if let Some(filter) = &self.ntsc {
                filter.render_merged(
                    nes.frame_buffer(),
                    nes.ppu.ntsc_line_phases(),
                    nes.ppu.ntsc_previous_line_phases(),
                    &mut self.rgba,
                );
                ntsc::OUTPUT_WIDTH
            } else {
                palette::frame_to_rgba(nes.frame_buffer(), &self.palette, &mut self.rgba);
                WIDTH
            };
            self.texture
                .update(None, &self.rgba, width * 4)
                .map_err(|e| e.to_string())?;
            self.canvas
                .copy(&self.texture, None, None)
                .map_err(|e| e.to_string())?;
            if paused {
                self.canvas.set_draw_color(Color::BLACK);
                self.canvas
                    .fill_rect(FRect::new(4.0, 4.0, 56.0, 16.0))
                    .map_err(|e| e.to_string())?;
                self.canvas.set_draw_color(Color::WHITE);
                self.canvas
                    .draw_debug_text("Paused", (8.0, 8.0))
                    .map_err(|e| e.to_string())?;
            }
        } else {
            self.center_text("Drop a .nes or .fds file here", 108.0, Color::WHITE)?;
            self.center_text("F1 for controls", 128.0, Color::RGB(152, 168, 184))?;
        }
        if !self.canvas.present() {
            return Err(sdl3::get_error().to_string());
        }
        Ok(())
    }

    fn center_text(&mut self, text: &str, y: f32, color: Color) -> Result<(), String> {
        let x = ((Self::display_width(self.ntsc.is_some()) - text.len() * 8) / 2) as f32;
        self.canvas.set_draw_color(color);
        self.canvas
            .draw_debug_text(text, (x, y))
            .map_err(|e| e.to_string())
    }

    pub fn set_title(&mut self, title: &str) -> Result<(), String> {
        self.canvas.window_mut().set_title(title).map_err(|e| e.to_string())
    }

    pub fn toggle_fullscreen(&mut self) -> Result<(), String> {
        let window = self.canvas.window_mut();
        window
            .set_fullscreen(window.fullscreen_state() == FullscreenType::Off)
            .map_err(|e| e.to_string())
    }

    pub fn pointer(&self, mouse: &sdl3::mouse::MouseState) -> Option<(u8, u8)> {
        if !self.canvas.window().has_mouse_focus() {
            return None;
        }
        let (mut x, mut y) = (0.0, 0.0);
        // SDL accounts for display density, integer scaling and the letterbox.
        // SAFETY: the canvas owns the renderer and both outputs are local floats.
        let ok = unsafe {
            sdl3::sys::render::SDL_RenderCoordinatesFromWindow(
                self.canvas.raw(),
                mouse.x(),
                mouse.y(),
                &mut x,
                &mut y,
            )
        };
        let x = x * WIDTH as f32 / Self::display_width(self.ntsc.is_some()) as f32;
        (ok && (0.0..WIDTH as f32).contains(&x) && (0.0..HEIGHT as f32).contains(&y))
            .then_some((x as u8, y as u8))
    }

    pub fn error(&self, title: &str, message: &str) {
        self.message_box(MessageBoxFlag::ERROR, title, message);
    }

    pub fn show(&self, message: &Message) {
        self.message_box(MessageBoxFlag::WARNING, message.title, &message.text);
    }

    pub fn message_box(&self, flag: MessageBoxFlag, title: &str, text: &str) {
        log!("{title}: {text}");
        if self.unattended {
            return;
        }
        if let Err(e) = show_simple_message_box(flag, title, text, self.canvas.window()) {
            log!("SDL message box: {e}");
        }
    }

    /// The progress could not be saved for `reason`. True if the player gives
    /// it up to do what they asked for.
    pub fn may_lose_progress(&self, reason: &str) -> bool {
        let title = "Not saved (没能存档)";
        log!("{title}: {reason}");
        let keep = MessageBoxButtonFlag::RETURNKEY_DEFAULT | MessageBoxButtonFlag::ESCAPEKEY_DEFAULT;
        let buttons = [
            ButtonData { flags: MessageBoxButtonFlag::NOTHING, button_id: 1, text: "Lose it (丢掉)" },
            ButtonData { flags: keep, button_id: 0, text: "Keep playing (继续玩)" },
        ];
        let text = format!(
            "The progress of this game could not be written anywhere:\n{reason}\n\
             Leave the game anyway and lose it?\n\n\
             这个游戏的进度没能写入任何地方，原因见上。仍要离开、丢掉这些进度吗？"
        );
        let window = self.canvas.window();
        match show_message_box(MessageBoxFlag::WARNING, &buttons, title, &text, window, None) {
            Ok(ClickedButton::CustomButton(button)) => button.button_id == 1,
            Ok(ClickedButton::CloseButton) => false,
            Err(e) => {
                // Without a way to ask, the window must still close.
                log!("SDL message box: {e}");
                true
            }
        }
    }
}
