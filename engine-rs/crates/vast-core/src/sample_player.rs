//! Handle-based compact `i16` sample arena and per-voice K2000 sample player
//! (`SamplePlayer.swift`, `OriginalSamplePlaybackSelection.swift`).
//! Zero unsafe pointers, zero f32 expansion of the 8 MiB PCM ROM.

use crate::fixed_point::VastSample;
use crate::fun::FunFunctions;
use crate::natural_envelope::NaturalEnvelopeSegment;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlaybackMode {
    Normal,
    Reverse,
    Bidirect,
    Noise,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OriginalSamplePlaybackSelection {
    pub mode: PlaybackMode,
    pub lower: i32,
    pub upper: i32,
    pub initial: i32,
    pub release_tail: Option<i32>,
}

impl OriginalSamplePlaybackSelection {
    pub const fn select(
        incoming: PlaybackMode,
        flags: u8,
        start: i32,
        alternate: i32,
        loop_pt: i32,
        end: i32,
        use_alternate: bool,
    ) -> Self {
        let selected_start = if use_alternate { alternate } else { start };
        match incoming {
            PlaybackMode::Reverse => Self {
                mode: PlaybackMode::Reverse,
                lower: selected_start,
                upper: end,
                initial: end,
                release_tail: None,
            },
            PlaybackMode::Bidirect => Self {
                mode: PlaybackMode::Bidirect,
                lower: selected_start,
                upper: end,
                initial: selected_start,
                release_tail: None,
            },
            PlaybackMode::Noise => Self {
                mode: PlaybackMode::Noise,
                lower: 0,
                upper: 0,
                initial: 0,
                release_tail: None,
            },
            PlaybackMode::Normal => {
                let header_mode = flags & 3;
                if header_mode == 1 {
                    return Self {
                        mode: PlaybackMode::Reverse,
                        lower: selected_start,
                        upper: if (flags & 128) != 0 {
                            selected_start
                        } else {
                            loop_pt
                        },
                        initial: end,
                        release_tail: None,
                    };
                }
                let bidirect = header_mode != 0 && (flags & 128) == 0;
                let lower = if (flags & 128) != 0 {
                    end
                } else if bidirect && loop_pt == end {
                    loop_pt - 1
                } else {
                    loop_pt
                };
                let initial = if selected_start <= end {
                    selected_start
                } else {
                    start
                };
                let release_tail = if use_alternate && alternate > end {
                    Some(alternate)
                } else {
                    None
                };
                Self {
                    mode: if bidirect {
                        PlaybackMode::Bidirect
                    } else {
                        PlaybackMode::Normal
                    },
                    lower,
                    upper: end,
                    initial,
                    release_tail,
                }
            }
        }
    }
}

/// Compact handle into a `SampleArena` (either a zero-copy ROM slice or a RAM `i16` buffer).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct SampleHandle(pub u32);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SampleEntry {
    RomSlice { start_word: usize, len: usize },
    RamBuffer(usize),
}

/// Owns the 8 MiB PCM ROM (as compact `Box<[i16]>`) and lazily loaded RAM sample buffers (`Box<[i16]>`).
/// Zero raw pointers; zero f32 expansion.
#[derive(Debug, Default)]
pub struct SampleArena {
    rom: Option<Box<[i16]>>,
    ram_buffers: Vec<Box<[i16]>>,
    entries: Vec<SampleEntry>,
}

impl SampleArena {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn clear_ram_and_entries(&mut self) {
        self.ram_buffers.clear();
        self.entries.clear();
    }

    pub fn load_rom_bytes(&mut self, bytes: &[u8]) -> Result<(), krz_format::KrzError> {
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
        self.rom = Some(words.into_boxed_slice());
        Ok(())
    }

    pub fn set_rom_words(&mut self, rom: Box<[i16]>) {
        self.rom = Some(rom);
    }

    pub fn rom_words(&self) -> Option<&[i16]> {
        self.rom.as_deref()
    }

    /// Register a zero-copy slice into the loaded 8 MiB PCM ROM.
    pub fn register_rom_range(&mut self, start_word: usize, end_word_inclusive: usize) -> Option<SampleHandle> {
        let rom = self.rom.as_deref()?;
        if start_word > end_word_inclusive || end_word_inclusive >= rom.len() {
            return None;
        }
        let len = end_word_inclusive - start_word + 1;
        let handle = SampleHandle(self.entries.len() as u32);
        self.entries.push(SampleEntry::RomSlice { start_word, len });
        Some(handle)
    }

    /// Register a RAM `i16` sample buffer (e.g., decoded from a 16-bit mono WAV).
    pub fn register_ram_i16(&mut self, samples: Vec<i16>) -> SampleHandle {
        let buf_idx = self.ram_buffers.len();
        self.ram_buffers.push(samples.into_boxed_slice());
        let handle = SampleHandle(self.entries.len() as u32);
        self.entries.push(SampleEntry::RamBuffer(buf_idx));
        handle
    }

    /// Decode and register a 16-bit mono little-endian RIFF WAV file directly into `i16` PCM.
    pub fn register_wav_bytes(&mut self, data: &[u8]) -> Option<SampleHandle> {
        if data.len() <= 44 || &data[0..4] != b"RIFF" || &data[8..12] != b"WAVE" {
            return None;
        }
        let mut offset = 12usize;
        let mut data_offset = 0usize;
        let mut data_size = 0usize;
        while offset + 8 <= data.len() {
            let chunk_id = &data[offset..offset + 4];
            let chunk_size = u32::from_le_bytes([
                data[offset + 4],
                data[offset + 5],
                data[offset + 6],
                data[offset + 7],
            ]) as usize;
            if chunk_id == b"data" {
                data_offset = offset + 8;
                data_size = chunk_size;
                break;
            }
            offset = offset.saturating_add(8).saturating_add(chunk_size);
            if (offset & 1) != 0 {
                offset = offset.saturating_add(1);
            }
        }
        if data_offset == 0 || data_size < 2 || data_offset.saturating_add(data_size) > data.len() {
            return None;
        }
        let sample_count = data_size / 2;
        let mut pcm = Vec::with_capacity(sample_count);
        for i in 0..sample_count {
            let b = data_offset + i * 2;
            pcm.push(i16::from_le_bytes([data[b], data[b + 1]]));
        }
        Some(self.register_ram_i16(pcm))
    }

    #[inline]
    pub fn slice(&self, handle: SampleHandle) -> Option<&[i16]> {
        match *self.entries.get(handle.0 as usize)? {
            SampleEntry::RomSlice { start_word, len } => {
                let rom = self.rom.as_deref()?;
                rom.get(start_word..start_word + len)
            }
            SampleEntry::RamBuffer(idx) => self.ram_buffers.get(idx).map(|b| b.as_ref()),
        }
    }

    #[inline]
    pub fn len_of(&self, handle: SampleHandle) -> usize {
        self.slice(handle).map(|s| s.len()).unwrap_or(0)
    }
}

/// White noise xorshift32 generator matching `Oscillator.swift` for `SampleZone::USER_NOISE_SOURCE`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ZoneNoiseOscillator {
    phase_increment: u32,
    noise_state: u32,
}

impl ZoneNoiseOscillator {
    pub fn new(frequency_hz: f32) -> Self {
        let clamped_hz = frequency_hz.clamp(0.1, 44_100.0 * 0.49);
        let inc = ((clamped_hz as f64 / 44_100.0) * (u32::MAX as f64)) as u32;
        Self {
            phase_increment: inc,
            noise_state: inc | 1,
        }
    }

    #[inline]
    pub fn reset(&mut self) {
        self.noise_state = self.phase_increment | 1;
    }

    #[inline]
    pub fn next_sample(&mut self) -> VastSample {
        self.noise_state ^= self.noise_state << 13;
        self.noise_state ^= self.noise_state >> 17;
        self.noise_state ^= self.noise_state << 5;
        let signed = ((self.noise_state >> 9) as i32) - (1 << 22);
        let scaled = signed << 1;
        VastSample::new(VastSample::clamp(scaled))
    }
}

#[derive(Debug, Clone)]
pub struct SampleZone {
    pub lo_key: i32,
    pub hi_key: i32,
    pub lo_vel: i32,
    pub hi_vel: i32,
    pub root_key: i32,
    pub tuning_cents: i32,
    pub soundfile_root_key: Option<i32>,
    pub soundfile_max_pitch: Option<i32>,
    pub soundfile_period: Option<i32>,
    pub soundfile_header_index: Option<i32>,
    pub soundfile_flags: Option<i32>,
    pub keymap_tuning_cents: Option<i32>,
    pub keymap_volume_raw: Option<i32>,
    pub soundfile_volume_raw: Option<i32>,
    pub soundfile_alt_volume_raw: Option<i32>,
    pub volume_db: f32,
    pub handle: Option<SampleHandle>,
    pub sample_count: usize,
    pub loop_start: i32,
    pub sample_start_offset: i32,
    pub sample_end_offset: Option<i32>,
    pub alternate_start_offset: Option<i32>,
    pub alternate_end_offset: Option<i32>,
    pub alternate_sense_reversed: bool,
    pub sample_rate: f32,
    pub natural_envelope: Option<Vec<NaturalEnvelopeSegment>>,
    pub alternate_natural_envelope: Option<Vec<NaturalEnvelopeSegment>>,
}

impl Default for SampleZone {
    fn default() -> Self {
        Self {
            lo_key: 0,
            hi_key: 127,
            lo_vel: 0,
            hi_vel: 7,
            root_key: 60,
            tuning_cents: 0,
            soundfile_root_key: None,
            soundfile_max_pitch: None,
            soundfile_period: None,
            soundfile_header_index: None,
            soundfile_flags: None,
            keymap_tuning_cents: None,
            keymap_volume_raw: None,
            soundfile_volume_raw: None,
            soundfile_alt_volume_raw: None,
            volume_db: 0.0,
            handle: None,
            sample_count: 0,
            loop_start: -1,
            sample_start_offset: 0,
            sample_end_offset: None,
            alternate_start_offset: None,
            alternate_end_offset: None,
            alternate_sense_reversed: false,
            sample_rate: 44_100.0,
            natural_envelope: None,
            alternate_natural_envelope: None,
        }
    }
}

impl SampleZone {
    pub const USER_NOISE_SOURCE: i32 = 0x100;
}

#[derive(Debug, Clone)]
pub struct SamplePlayer {
    position: f64,
    increment: f64,
    base_increment: f64,
    root_playback_increment: f64,
    rate_to_root_frequency: f64,
    target_frequency_hz: f64,
    fine_hz_correction_cents: i32,
    live_pitch_mod_cents: f64,
    pitch_index_without_fine_hz: Option<f64>,
    direction: f64,
    bidirect_initial_pass: bool,
    bidirect_phase: f64,
    bidirect_was_upward: bool,
    playback_mode: PlaybackMode,
    incoming_playback_mode: PlaybackMode,
    original_header_flags: Option<u8>,
    active_loop_start: i32,
    reverse_loop_target: i32,
    release_tail_offset: Option<i32>,
    tail_pending: bool,
    pub latched_use_alternate: bool,
    handle: Option<SampleHandle>,
    sample_count: usize,
    loop_start: i32,
    sample_start_offset: i32,
    sample_end_offset: i32,
    alternate_start_offset: Option<i32>,
    alternate_end_offset: Option<i32>,
    active_start_offset: i32,
    active_end_offset: i32,
    alternate_sense_reversed: bool,
    volume_gain: f32,
    zone_noise: Option<ZoneNoiseOscillator>,
    pub finished: bool,
}

impl Default for SamplePlayer {
    fn default() -> Self {
        Self::new()
    }
}

impl SamplePlayer {
    pub fn new() -> Self {
        Self {
            position: 0.0,
            increment: 1.0,
            base_increment: 1.0,
            root_playback_increment: 1.0,
            rate_to_root_frequency: 1.0,
            target_frequency_hz: 261.625_565,
            fine_hz_correction_cents: 0,
            live_pitch_mod_cents: 0.0,
            pitch_index_without_fine_hz: None,
            direction: 1.0,
            bidirect_initial_pass: true,
            bidirect_phase: 0.0,
            bidirect_was_upward: true,
            playback_mode: PlaybackMode::Normal,
            incoming_playback_mode: PlaybackMode::Normal,
            original_header_flags: None,
            active_loop_start: -1,
            reverse_loop_target: 0,
            release_tail_offset: None,
            tail_pending: false,
            latched_use_alternate: false,
            handle: None,
            sample_count: 0,
            loop_start: -1,
            sample_start_offset: 0,
            sample_end_offset: 0,
            alternate_start_offset: None,
            alternate_end_offset: None,
            active_start_offset: 0,
            active_end_offset: 0,
            alternate_sense_reversed: false,
            volume_gain: 1.0,
            zone_noise: None,
            finished: false,
        }
    }

    pub fn active(&self) -> bool {
        self.handle.is_some() && self.sample_count > 0
    }

    pub fn sample_handle(&self) -> Option<SampleHandle> {
        self.handle
    }

    pub fn playback_increment(&self) -> f64 {
        self.increment
    }

    pub fn playback_position(&self) -> f64 {
        self.position
    }

    pub fn selected_playback_mode(&self) -> PlaybackMode {
        self.playback_mode
    }

    pub fn selected_loop_start(&self) -> i32 {
        self.active_loop_start
    }

    pub fn selected_release_tail(&self) -> Option<i32> {
        self.release_tail_offset
    }

    pub fn is_release_tail_pending(&self) -> bool {
        self.tail_pending
    }

    pub fn fine_hz_correction_cents(&self) -> i32 {
        self.fine_hz_correction_cents
    }

    pub fn unclamped_pitch_index(&self) -> Option<f64> {
        self.pitch_index_without_fine_hz
            .map(|b| b + self.fine_hz_correction_cents as f64 + self.live_pitch_mod_cents)
    }

    pub fn clamped_pitch_index(&self) -> Option<f64> {
        self.unclamped_pitch_index()
            .map(|i| i.clamp(-14_400.0, -1.0))
    }

    pub fn playback_rate_control(&self) -> f32 {
        if !self.active() || self.root_playback_increment <= 0.0 || self.base_increment <= 0.0 {
            return 0.0;
        }
        let octaves = (self.base_increment / self.root_playback_increment).log2();
        octaves.clamp(-1.0, 1.0) as f32
    }

    pub fn configure(
        &mut self,
        zone: &SampleZone,
        played_note: f32,
        fine_hz_cents: i32,
        playback_mode: PlaybackMode,
        pitch_index_without_fine_hz: Option<f64>,
    ) {
        self.zone_noise = None;
        if zone.soundfile_flags == Some(SampleZone::USER_NOISE_SOURCE)
            && playback_mode == PlaybackMode::Normal
        {
            let hz = 440.0 * 2.0f32.powf((played_note - 69.0) / 12.0);
            self.zone_noise = Some(ZoneNoiseOscillator::new(hz));
        }
        self.handle = zone.handle;
        self.sample_count = zone.sample_count;
        self.loop_start = zone.loop_start;
        let max_idx = (zone.sample_count as i32 - 1).max(0);
        self.sample_start_offset = zone.sample_start_offset.clamp(0, max_idx);
        self.sample_end_offset = zone
            .sample_end_offset
            .unwrap_or(max_idx)
            .min(max_idx)
            .max(self.sample_start_offset);
        self.alternate_start_offset = zone
            .alternate_start_offset
            .map(|v| v.clamp(0, self.sample_end_offset));
        self.alternate_end_offset = zone
            .alternate_end_offset
            .map(|v| v.min(max_idx).max(self.sample_start_offset));
        self.active_start_offset = self.sample_start_offset;
        self.active_end_offset = self.sample_end_offset;
        self.alternate_sense_reversed = zone.alternate_sense_reversed;
        self.playback_mode = playback_mode;
        self.incoming_playback_mode = playback_mode;
        self.original_header_flags = zone.soundfile_flags.and_then(|f| u8::try_from(f).ok());
        self.active_loop_start = self.loop_start;
        self.reverse_loop_target = self.sample_end_offset;
        self.release_tail_offset = None;
        self.tail_pending = false;
        self.latched_use_alternate = self
            .original_header_flags
            .map(|f| (f & 8) != 0)
            .unwrap_or(false);
        self.apply_original_playback_selection(self.latched_use_alternate);
        self.direction = if self.playback_mode == PlaybackMode::Reverse {
            -1.0
        } else {
            1.0
        };
        self.bidirect_initial_pass = true;
        self.bidirect_phase = 0.0;
        self.bidirect_was_upward = true;
        self.position = if self.playback_mode == PlaybackMode::Reverse {
            self.active_end_offset as f64
        } else {
            self.active_start_offset as f64
        };
        self.finished = false;

        let rate_ratio = (zone.sample_rate as f64) / 44_100.0;
        let tuned_note = (played_note as f64) + (zone.tuning_cents as f64) / 100.0;
        let target_hz = 440.0 * 2.0f64.powf((tuned_note - 69.0) / 12.0);
        let root_hz = 440.0 * 2.0f64.powf(((zone.root_key as f64) - 69.0) / 12.0);
        self.rate_to_root_frequency = rate_ratio / root_hz;
        self.root_playback_increment = rate_ratio * 2.0f64.powf((zone.tuning_cents as f64) / 1200.0);
        self.fine_hz_correction_cents = fine_hz_cents;
        self.target_frequency_hz = if fine_hz_cents == 0 {
            target_hz
        } else {
            target_hz * 2.0f64.powf((fine_hz_cents as f64) / 1200.0)
        };
        self.base_increment = self.rate_to_root_frequency * self.target_frequency_hz.max(0.0);
        self.live_pitch_mod_cents = 0.0;
        if let Some(max_pitch) = zone.soundfile_max_pitch {
            self.pitch_index_without_fine_hz = Some(pitch_index_without_fine_hz.unwrap_or_else(
                || {
                    (played_note as f64) * 100.0
                        + (zone.keymap_tuning_cents.unwrap_or(0) as f64)
                        - 1200.0
                        - (max_pitch as f64)
                },
            ));
        } else {
            self.pitch_index_without_fine_hz = None;
        }
        self.update_increment();

        self.volume_gain = 10.0f32.powf(zone.volume_db / 20.0);
    }

    pub fn latch_alternate_start(&mut self, control_value: f32) {
        if self.alternate_start_offset.is_none() && self.alternate_end_offset.is_none() {
            return;
        }
        let high = FunFunctions::encode(control_value) >= 0x4000;
        let reversed = self
            .original_header_flags
            .map(|f| (f & 8) != 0)
            .unwrap_or(self.alternate_sense_reversed);
        let use_alternate = if reversed { !high } else { high };
        self.active_start_offset = if use_alternate {
            self.alternate_start_offset
                .unwrap_or(self.sample_start_offset)
        } else {
            self.sample_start_offset
        };
        self.active_end_offset = if use_alternate {
            self.alternate_end_offset.unwrap_or(self.sample_end_offset)
        } else {
            self.sample_end_offset
        };
        self.latched_use_alternate = use_alternate;
        self.tail_pending = false;
        self.apply_original_playback_selection(use_alternate);
        self.direction = if self.playback_mode == PlaybackMode::Reverse {
            -1.0
        } else {
            1.0
        };
        self.bidirect_initial_pass = true;
        self.bidirect_phase = 0.0;
        self.bidirect_was_upward = true;
        self.position = if self.playback_mode == PlaybackMode::Reverse {
            self.active_end_offset as f64
        } else {
            self.active_start_offset as f64
        };
    }

    pub fn latch_continuous_alternate_start(&mut self, control_value: f32) {
        let clamped = control_value.clamp(0.0, 1.0);
        let reversed = self
            .original_header_flags
            .map(|f| (f & 8) != 0)
            .unwrap_or(self.alternate_sense_reversed);
        let t = (if reversed { 1.0 - clamped } else { clamped }) as f64;
        let target = if let Some(alt_start) = self.alternate_start_offset {
            if alt_start != self.sample_start_offset {
                let lo = self.sample_start_offset.min(alt_start);
                let hi = self.sample_start_offset.max(alt_start);
                let interp = self.sample_start_offset
                    + (((alt_start - self.sample_start_offset) as f64) * t).round() as i32;
                interp.clamp(lo, hi)
            } else if self.sample_end_offset > self.sample_start_offset {
                let span = (self.sample_end_offset - self.sample_start_offset - 1).max(0);
                self.sample_start_offset + ((span as f64) * t).round() as i32
            } else {
                return;
            }
        } else if self.sample_end_offset > self.sample_start_offset {
            let span = (self.sample_end_offset - self.sample_start_offset - 1).max(0);
            self.sample_start_offset + ((span as f64) * t).round() as i32
        } else {
            return;
        };
        self.latched_use_alternate = t >= 0.5;
        self.tail_pending = false;
        self.direction = if self.playback_mode == PlaybackMode::Reverse {
            -1.0
        } else {
            1.0
        };
        self.bidirect_initial_pass = true;
        self.bidirect_phase = 0.0;
        self.bidirect_was_upward = true;
        if self.playback_mode == PlaybackMode::Reverse {
            self.active_start_offset = self.sample_start_offset;
            let rev_start = (self.sample_end_offset - (target - self.sample_start_offset))
                .clamp(self.sample_start_offset, self.sample_end_offset);
            self.active_end_offset = rev_start;
            self.position = rev_start as f64;
        } else {
            self.active_start_offset = target;
            self.active_end_offset = self.sample_end_offset;
            self.position = target as f64;
        }
    }

    pub fn note_off(&mut self) {
        if self.release_tail_offset.is_some() {
            self.tail_pending = true;
        }
    }

    fn apply_original_playback_selection(&mut self, use_alternate: bool) {
        if self.original_header_flags.is_none()
            && self.incoming_playback_mode != PlaybackMode::Reverse
            && self.incoming_playback_mode != PlaybackMode::Bidirect
        {
            return;
        }
        let flags = self.original_header_flags.unwrap_or(0);
        let alternate = self
            .alternate_end_offset
            .or(self.alternate_start_offset)
            .unwrap_or(self.sample_start_offset);
        let selection = OriginalSamplePlaybackSelection::select(
            self.incoming_playback_mode,
            flags,
            self.sample_start_offset,
            alternate,
            if self.loop_start >= 0 {
                self.loop_start
            } else {
                self.sample_end_offset
            },
            self.sample_end_offset,
            use_alternate,
        );
        let max_idx = (self.sample_count as i32 - 1).max(0);
        self.release_tail_offset = selection
            .release_tail
            .map(|r| r.min(max_idx).max(self.sample_end_offset));
        self.tail_pending = false;
        self.playback_mode = selection.mode;
        self.active_end_offset = if self.playback_mode == PlaybackMode::Reverse {
            self.sample_end_offset
        } else {
            selection.upper
        };
        if self.playback_mode == PlaybackMode::Reverse {
            self.active_start_offset = selection.lower.clamp(0, self.sample_end_offset);
            self.active_loop_start = self.active_start_offset;
            self.reverse_loop_target = selection.upper.clamp(0, self.sample_end_offset);
        } else if self.playback_mode == PlaybackMode::Normal {
            self.active_start_offset = selection.initial;
            self.active_loop_start = if (flags & 128) != 0 {
                -1
            } else {
                selection.lower
            };
        } else {
            self.active_start_offset = selection.initial.clamp(0, selection.upper);
            self.active_loop_start = selection.lower.clamp(0, selection.upper);
        }
    }

    fn update_increment(&mut self) {
        let raw_step = self.rate_to_root_frequency
            * (self.target_frequency_hz * 2.0f64.powf(self.live_pitch_mod_cents / 1200.0))
                .max(0.0);
        let Some(index_without_fine_hz) = self.pitch_index_without_fine_hz else {
            self.increment = raw_step;
            return;
        };
        let index = index_without_fine_hz
            + (self.fine_hz_correction_cents as f64)
            + self.live_pitch_mod_cents;
        let clamped = index.clamp(-14_400.0, -1.0);
        self.increment = if clamped == index {
            raw_step
        } else {
            raw_step * 2.0f64.powf((clamped - index) / 1200.0)
        };
    }

    pub fn set_pitch_modulation(&mut self, cents: f32) {
        self.live_pitch_mod_cents = cents as f64;
        self.update_increment();
    }

    pub fn retune_relative(&mut self, cents: f32) {
        let delta = cents as f64;
        self.target_frequency_hz *= 2.0f64.powf(delta / 1200.0);
        self.base_increment = self.rate_to_root_frequency * self.target_frequency_hz.max(0.0);
        if let Some(base) = self.pitch_index_without_fine_hz.as_mut() {
            *base += delta;
        }
        self.update_increment();
    }

    pub fn set_fine_hz_correction(&mut self, cents: i32) {
        if cents == self.fine_hz_correction_cents {
            return;
        }
        self.target_frequency_hz *=
            2.0f64.powf(((cents - self.fine_hz_correction_cents) as f64) / 1200.0);
        self.fine_hz_correction_cents = cents;
        self.base_increment = self.rate_to_root_frequency * self.target_frequency_hz.max(0.0);
        self.update_increment();
    }

    #[inline(always)]
    fn read_pcm_f32(buf: &[i16], idx: i32) -> f32 {
        (buf[idx as usize] as f32) / 32768.0
    }

    /// Generate one sample using the arena to resolve this player's `SampleHandle`.
    #[inline]
    pub fn next_sample_arena(&mut self, arena: &SampleArena, apply_zone_volume: bool) -> VastSample {
        if let Some(noise) = self.zone_noise.as_mut() {
            let s = noise.next_sample();
            return if apply_zone_volume {
                VastSample::from_f32(s.to_f32() * self.volume_gain)
            } else {
                s
            };
        }
        if self.finished {
            return VastSample::ZERO;
        }
        let Some(handle) = self.handle else {
            return VastSample::ZERO;
        };
        let Some(buf) = arena.slice(handle) else {
            return VastSample::ZERO;
        };
        self.next_sample_slice(buf, apply_zone_volume)
    }

    /// Generate one sample directly from an `i16` PCM slice (matches `SamplePlayer.swift` bit-for-bit).
    #[inline]
    pub fn next_sample_slice(&mut self, buf: &[i16], apply_zone_volume: bool) -> VastSample {
        if let Some(noise) = self.zone_noise.as_mut() {
            let s = noise.next_sample();
            return if apply_zone_volume {
                VastSample::from_f32(s.to_f32() * self.volume_gain)
            } else {
                s
            };
        }
        if buf.is_empty() || self.finished {
            return VastSample::ZERO;
        }

        if self.playback_mode == PlaybackMode::Bidirect {
            let lower_int = if self.active_loop_start >= 0
                && self.active_loop_start <= self.active_end_offset
            {
                self.active_loop_start
            } else {
                self.active_start_offset
            };
            let end_int = self.active_end_offset;
            let span_int = (end_int - lower_int + 1).max(1);
            let period_int = 2 * span_int;
            let period = period_int as f64;
            let upper_upward = (span_int - 1) as f64;

            if self.bidirect_initial_pass && self.position > end_int as f64 {
                if self.tail_pending {
                    if let Some(tail) = self.release_tail_offset {
                        self.playback_mode = PlaybackMode::Normal;
                        self.active_end_offset = tail;
                        self.active_loop_start = tail;
                        self.release_tail_offset = None;
                        self.tail_pending = false;
                        self.bidirect_initial_pass = false;
                        self.direction = 1.0;
                    }
                }
                if self.playback_mode == PlaybackMode::Bidirect {
                    self.bidirect_initial_pass = false;
                    let mut u = (self.position - lower_int as f64) % period;
                    if u < 0.0 {
                        u += period;
                    }
                    if u >= period {
                        u = 0.0;
                    }
                    self.bidirect_phase = u;
                    self.bidirect_was_upward = u <= upper_upward;
                }
            }

            if self.playback_mode == PlaybackMode::Bidirect && !self.bidirect_initial_pass {
                if self.tail_pending {
                    if let Some(tail) = self.release_tail_offset {
                        if self.bidirect_was_upward && self.bidirect_phase > upper_upward {
                            self.position = lower_int as f64 + self.bidirect_phase;
                            self.playback_mode = PlaybackMode::Normal;
                            self.active_end_offset = tail;
                            self.active_loop_start = tail;
                            self.release_tail_offset = None;
                            self.tail_pending = false;
                            self.direction = 1.0;
                        } else if !self.bidirect_was_upward && self.bidirect_phase >= period {
                            let upward_phase = self.bidirect_phase - period;
                            if upward_phase > upper_upward {
                                self.position = lower_int as f64 + upward_phase;
                                self.playback_mode = PlaybackMode::Normal;
                                self.active_end_offset = tail;
                                self.active_loop_start = tail;
                                self.release_tail_offset = None;
                                self.tail_pending = false;
                                self.direction = 1.0;
                            } else {
                                self.bidirect_phase = upward_phase;
                                self.bidirect_was_upward = true;
                            }
                        }
                    }
                }

                if self.playback_mode == PlaybackMode::Bidirect {
                    let mut u = self.bidirect_phase % period;
                    if u < 0.0 {
                        u += period;
                    }
                    if u >= period {
                        u = 0.0;
                    }
                    self.bidirect_phase = u;
                    self.bidirect_was_upward = u <= upper_upward;

                    let k0 = u as i32;
                    let k1 = (k0 + 1) % period_int;
                    let frac = (u - k0 as f64) as f32;
                    let idx0 = if k0 < span_int {
                        lower_int + k0
                    } else {
                        lower_int + (period_int - 1 - k0)
                    };
                    let idx1 = if k1 < span_int {
                        lower_int + k1
                    } else {
                        lower_int + (period_int - 1 - k1)
                    };
                    self.position = (idx0 as f64) + ((idx1 - idx0) as f64) * (frac as f64);
                    let s0 = Self::read_pcm_f32(buf, idx0);
                    let s1 = Self::read_pcm_f32(buf, idx1);
                    let gain = if apply_zone_volume {
                        self.volume_gain
                    } else {
                        1.0
                    };
                    let value = (s0 + (s1 - s0) * frac) * gain;
                    self.bidirect_phase += self.increment;
                    return VastSample::from_f32(value);
                }
            }
        }

        if self.playback_mode == PlaybackMode::Reverse {
            let lower_int = if self.active_loop_start >= 0
                && self.active_loop_start <= self.active_end_offset
            {
                self.active_loop_start
            } else {
                self.active_start_offset
            };
            let target_int = lower_int.max(self.reverse_loop_target);
            let period = (target_int - lower_int + 1) as f64;
            if self.position < lower_int as f64 {
                let mut delta = (target_int as f64 - self.position) % period;
                if delta < 0.0 {
                    delta += period;
                }
                if delta >= period {
                    delta = 0.0;
                }
                self.position = target_int as f64 - delta;
            }
            if self.position < lower_int as f64 {
                let frac = (self.position - (lower_int - 1) as f64) as f32;
                let s_t = Self::read_pcm_f32(buf, target_int);
                let s_s = Self::read_pcm_f32(buf, lower_int);
                let gain = if apply_zone_volume {
                    self.volume_gain
                } else {
                    1.0
                };
                let value = (s_t + (s_s - s_t) * frac) * gain;
                self.position += self.increment * self.direction;
                return VastSample::from_f32(value);
            }
        }

        let mut has_forward_loop = self.playback_mode == PlaybackMode::Normal
            && self.active_loop_start >= 0
            && self.active_loop_start <= self.active_end_offset;
        if self.playback_mode == PlaybackMode::Normal {
            if has_forward_loop {
                if self.tail_pending && self.position > self.active_end_offset as f64 {
                    if let Some(tail) = self.release_tail_offset {
                        self.active_end_offset = tail;
                        self.active_loop_start = tail;
                        self.release_tail_offset = None;
                        self.tail_pending = false;
                    }
                }
                let loop_end_exclusive = (self.active_end_offset as f64) + 1.0;
                if self.position >= loop_end_exclusive {
                    let loop_length = loop_end_exclusive - (self.active_loop_start as f64);
                    self.position = (self.active_loop_start as f64)
                        + ((self.position - (self.active_loop_start as f64)) % loop_length);
                }
            } else if self.position >= (self.active_end_offset as f64) + 1.0 {
                self.finished = true;
                return VastSample::ZERO;
            }
            has_forward_loop = self.active_loop_start >= 0
                && self.active_loop_start <= self.active_end_offset;
        }

        let pos2 = (self.position as i32).clamp(0, self.active_end_offset);
        let frac = (self.position - pos2 as f64) as f32;
        let s0 = Self::read_pcm_f32(buf, pos2);
        let next_index = if has_forward_loop && pos2 == self.active_end_offset {
            self.active_loop_start
        } else {
            (pos2 + 1).min(self.active_end_offset)
        };
        let s1 = Self::read_pcm_f32(buf, next_index);
        let gain = if apply_zone_volume {
            self.volume_gain
        } else {
            1.0
        };
        let value = (s0 + (s1 - s0) * frac) * gain;
        self.position += self.increment * self.direction;
        VastSample::from_f32(value)
    }

    pub fn reset(&mut self) {
        self.tail_pending = false;
        self.active_start_offset = if self.latched_use_alternate {
            self.alternate_start_offset
                .unwrap_or(self.sample_start_offset)
        } else {
            self.sample_start_offset
        };
        self.active_end_offset = if self.latched_use_alternate {
            self.alternate_end_offset.unwrap_or(self.sample_end_offset)
        } else {
            self.sample_end_offset
        };
        self.active_loop_start = self.loop_start;
        self.reverse_loop_target = self.sample_end_offset;
        self.playback_mode = self.incoming_playback_mode;
        self.apply_original_playback_selection(self.latched_use_alternate);
        self.direction = if self.playback_mode == PlaybackMode::Reverse {
            -1.0
        } else {
            1.0
        };
        self.bidirect_initial_pass = true;
        self.bidirect_phase = 0.0;
        self.bidirect_was_upward = true;
        self.position = if self.playback_mode == PlaybackMode::Reverse {
            self.active_end_offset as f64
        } else {
            self.active_start_offset as f64
        };
        self.finished = false;
    }
}
