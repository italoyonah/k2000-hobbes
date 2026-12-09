//! Pure, cross-platform Kurzweil K2000 VAST / Hobbes / DigiTech DSP core.
//! Zero-allocation real-time audio callbacks on native hosts and browser WASM AudioWorklets.

pub mod algorithm;
pub mod asr;
pub mod dsp;
pub mod effect;
pub mod effect_editor;
pub mod envelope;
pub mod envelope_control;
pub mod control_schedule;
pub mod control_sources;
pub mod patch;
pub mod program_editor;
pub mod firmware_control;
pub mod fixed_point;
pub mod fun;
pub mod global_clock;
pub mod hobbes_frame;
pub mod intonation;
pub mod lfo;
pub mod natural_envelope;
pub mod owner_command;
pub mod owner_tables;
pub mod plan;
pub mod receive_maps;
pub mod sample_player;
pub mod terminal_output;
pub mod voice;
pub mod voice_pool;

pub const SAMPLE_RATE: u32 = 44_100;
pub const NUM_CHANNELS: usize = 16;

pub struct VastEngine {
    rendered_frames: u64,
    pcm_rom: Option<Box<[i16]>>,
}

impl VastEngine {
    pub fn new() -> Self {
        Self {
            rendered_frames: 0,
            pcm_rom: None,
        }
    }

    /// Load the 8 MiB little-endian 16-bit K2000 PCM ROM directly as `Box<[i16]>` (8 MiB, zero f32 expansion).
    pub fn load_pcm_rom(&mut self, bytes: &[u8]) -> Result<(), krz_format::KrzError> {
        if bytes.len() != krz_format::K2000_PCM_ROM_BYTES {
            return Err(krz_format::KrzError::InvalidPcmRomSize {
                expected: krz_format::K2000_PCM_ROM_BYTES,
                actual: bytes.len(),
            });
        }
        let words: Vec<i16> = bytes
            .chunks_exact(2)
            .map(|c| i16::from_le_bytes([c[0], c[1]]))
            .collect();
        self.pcm_rom = Some(words.into_boxed_slice());
        Ok(())
    }

    pub fn is_pcm_loaded(&self) -> bool {
        self.pcm_rom.is_some()
    }

    pub fn pcm_rom(&self) -> Option<&[i16]> {
        self.pcm_rom.as_deref()
    }

    pub fn rendered_frames(&self) -> u64 {
        self.rendered_frames
    }

    /// Render a stereo audio block into caller-owned slices with zero heap allocations.
    pub fn render_block(&mut self, left: &mut [f32], right: &mut [f32]) {
        let frames = left.len().min(right.len());
        for i in 0..frames {
            left[i] = 0.0;
            right[i] = 0.0;
        }
        self.rendered_frames += frames as u64;
    }
}

impl Default for VastEngine {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_silent_block_and_advances_clock() {
        let mut engine = VastEngine::new();
        let mut l = [1.0f32; 128];
        let mut r = [1.0f32; 128];
        engine.render_block(&mut l, &mut r);
        assert_eq!(engine.rendered_frames(), 128);
        assert!(l.iter().all(|&s| s == 0.0));
        assert!(r.iter().all(|&s| s == 0.0));
    }
}
