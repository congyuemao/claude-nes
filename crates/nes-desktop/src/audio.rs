//! SDL pulls from this stream at the device clock rate. Its queue is our clock.

use sdl3::audio::{AudioFormat, AudioSpec, AudioStreamOwner};
use sdl3::{Error, Sdl};

pub const SAMPLE_RATE: u32 = 48_000;

pub struct Playback {
    stream: AudioStreamOwner,
    priming: bool,
}

impl Playback {
    pub fn open(sdl: &Sdl) -> Result<Self, Error> {
        let audio = sdl.audio()?;
        let spec = AudioSpec {
            freq: Some(SAMPLE_RATE as i32),
            channels: Some(1),
            format: Some(AudioFormat::f32_sys()),
        };
        // SDL opens a device stream paused, so the first buffer can be primed.
        let stream = audio
            .default_playback_device()
            .open_device_stream(Some(&spec))?;
        eprintln!(
            "SDL audio: {} (48000 Hz mono f32 stream)",
            audio.current_audio_driver()
        );
        Ok(Self {
            stream,
            priming: true,
        })
    }

    pub fn clear(&mut self) -> Result<(), Error> {
        self.stream.pause()?;
        self.stream.clear()?;
        self.priming = true;
        Ok(())
    }

    pub fn frames_due(&self, fps: f64) -> Result<u32, Error> {
        let frame_samples = f64::from(SAMPLE_RATE) / fps;
        // SDL reports bytes in the input format, independent of the hardware format.
        let queued = f64::from(self.stream.queued_bytes()?) / size_of::<f32>() as f64;
        let depth = queued / frame_samples;
        // Center the correction between refills. A fast device gets slightly
        // longer playback per sample; a deep queue plays back slightly faster.
        let ratio = (1.0 + (depth - 2.5) * 0.002).clamp(0.995, 1.005) as f32;
        // SAFETY: the owned SDL stream remains live for this call. sdl3 0.23
        // exposes frequency-ratio control only through its sys bindings.
        if !unsafe { sdl3::sys::audio::SDL_SetAudioStreamFrequencyRatio(self.stream.raw(), ratio) }
        {
            return Err(sdl3::get_error());
        }
        Ok((3.0 - depth).ceil().clamp(0.0, 3.0) as u32)
    }

    pub fn queue(&self, samples: &[f32]) -> Result<(), Error> {
        self.stream.put_data_f32(samples)
    }

    pub fn start(&mut self) -> Result<(), Error> {
        if self.priming {
            self.stream.resume()?;
            self.priming = false;
        }
        Ok(())
    }
}
