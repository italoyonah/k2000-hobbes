//! Differential parity harness comparing Rust `vast-core` against Swift `VASTEngine`.
//!
//! Two distinct verification gates:
//! - Tier A (Fixed-point / integer CPU & ASIC laws): 0-LSB bit-exact equality.
//! - Tier B & C (Full mixed audio renders): SNR (dB), max abs sample error,
//!   RMS delta (dB), and zero NaN/Inf invariants.

use sha2::{Digest, Sha256};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum ParityError {
    #[error("WAV parse error: {0}")]
    InvalidWav(String),
    #[error("length mismatch: reference={reference}, candidate={candidate}")]
    LengthMismatch { reference: usize, candidate: usize },
    #[error("non-finite samples detected: nan={nan_count}, inf={inf_count}")]
    NonFinite { nan_count: usize, inf_count: usize },
    #[error("bit-exact mismatch at index {index}: expected {expected}, got {actual}")]
    BitExactMismatch {
        index: usize,
        expected: i64,
        actual: i64,
    },
    #[error("audio parity gate failed ({gate}): snr={snr_db:.2} dB, max_abs={max_abs_err:.6e}, rms_delta={rms_delta_db:.4} dB")]
    AudioGateFailed {
        gate: &'static str,
        snr_db: f64,
        max_abs_err: f64,
        rms_delta_db: f64,
    },
}

#[derive(Debug, Clone, Copy)]
pub enum ParityGate {
    /// Dry voice renders (no float DigiTech feedback loops): SNR >= 100 dB, max_abs <= 1e-4.
    DryVoice,
    /// Wet DigiTech effect renders: SNR >= 85 dB, |RMS delta| <= 0.05 dB.
    WetDigiTech,
    /// Corpus sweep across all 2,377 canonical patches: dry SNR >= 95 dB.
    CorpusSweep,
}

#[derive(Debug, Clone, Copy)]
pub struct AudioDiff {
    pub frame_count: usize,
    pub snr_db: f64,
    pub max_abs_err: f64,
    pub rms_ref_db: f64,
    pub rms_cand_db: f64,
    pub rms_delta_db: f64,
    pub nan_count: usize,
    pub inf_count: usize,
}

pub fn assert_exact_i16(reference: &[i16], candidate: &[i16]) -> Result<(), ParityError> {
    if reference.len() != candidate.len() {
        return Err(ParityError::LengthMismatch {
            reference: reference.len(),
            candidate: candidate.len(),
        });
    }
    for (i, (&r, &c)) in reference.iter().zip(candidate.iter()).enumerate() {
        if r != c {
            return Err(ParityError::BitExactMismatch {
                index: i,
                expected: r as i64,
                actual: c as i64,
            });
        }
    }
    Ok(())
}

pub fn assert_exact_i32(reference: &[i32], candidate: &[i32]) -> Result<(), ParityError> {
    if reference.len() != candidate.len() {
        return Err(ParityError::LengthMismatch {
            reference: reference.len(),
            candidate: candidate.len(),
        });
    }
    for (i, (&r, &c)) in reference.iter().zip(candidate.iter()).enumerate() {
        if r != c {
            return Err(ParityError::BitExactMismatch {
                index: i,
                expected: r as i64,
                actual: c as i64,
            });
        }
    }
    Ok(())
}

pub fn compare_audio(reference: &[f32], candidate: &[f32]) -> Result<AudioDiff, ParityError> {
    if reference.len() != candidate.len() {
        return Err(ParityError::LengthMismatch {
            reference: reference.len(),
            candidate: candidate.len(),
        });
    }
    let mut nan_count = 0usize;
    let mut inf_count = 0usize;
    let mut sig_energy = 0.0f64;
    let mut cand_energy = 0.0f64;
    let mut err_energy = 0.0f64;
    let mut max_abs_err = 0.0f64;

    for (&r, &c) in reference.iter().zip(candidate.iter()) {
        if c.is_nan() {
            nan_count += 1;
            continue;
        }
        if c.is_infinite() {
            inf_count += 1;
            continue;
        }
        let rf = r as f64;
        let cf = c as f64;
        let diff = (rf - cf).abs();
        if diff > max_abs_err {
            max_abs_err = diff;
        }
        sig_energy += rf * rf;
        cand_energy += cf * cf;
        err_energy += diff * diff;
    }

    let n = reference.len().max(1) as f64;
    let rms_ref = (sig_energy / n).sqrt();
    let rms_cand = (cand_energy / n).sqrt();
    let floor = 1e-12f64;
    let rms_ref_db = 20.0 * rms_ref.max(floor).log10();
    let rms_cand_db = 20.0 * rms_cand.max(floor).log10();
    let snr_db = if err_energy == 0.0 {
        f64::INFINITY
    } else if sig_energy == 0.0 {
        -20.0 * (err_energy / n).sqrt().max(floor).log10()
    } else {
        10.0 * (sig_energy / err_energy).log10()
    };

    Ok(AudioDiff {
        frame_count: reference.len(),
        snr_db,
        max_abs_err,
        rms_ref_db,
        rms_cand_db,
        rms_delta_db: rms_cand_db - rms_ref_db,
        nan_count,
        inf_count,
    })
}

pub fn check_audio_gate(
    reference: &[f32],
    candidate: &[f32],
    gate: ParityGate,
) -> Result<AudioDiff, ParityError> {
    let diff = compare_audio(reference, candidate)?;
    if diff.nan_count > 0 || diff.inf_count > 0 {
        return Err(ParityError::NonFinite {
            nan_count: diff.nan_count,
            inf_count: diff.inf_count,
        });
    }
    let (label, ok) = match gate {
        ParityGate::DryVoice => ("DryVoice", diff.snr_db >= 100.0 && diff.max_abs_err <= 1e-4),
        ParityGate::WetDigiTech => (
            "WetDigiTech",
            diff.snr_db >= 85.0 && diff.rms_delta_db.abs() <= 0.05,
        ),
        ParityGate::CorpusSweep => ("CorpusSweep", diff.snr_db >= 95.0),
    };
    if !ok {
        return Err(ParityError::AudioGateFailed {
            gate: label,
            snr_db: diff.snr_db,
            max_abs_err: diff.max_abs_err,
            rms_delta_db: diff.rms_delta_db,
        });
    }
    Ok(diff)
}

/// Minimal RIFF WAV decoder supporting 16-bit PCM, 24-bit PCM, and 32-bit IEEE float.
/// Returns `(sample_rate, num_channels, interleaved_f32_samples)`.
pub fn read_wav_f32(bytes: &[u8]) -> Result<(u32, u16, Vec<f32>), ParityError> {
    if bytes.len() < 44 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return Err(ParityError::InvalidWav("missing RIFF/WAVE header".into()));
    }
    let mut offset = 12usize;
    let mut audio_format = 0u16;
    let mut channels = 0u16;
    let mut sample_rate = 0u32;
    let mut bits_per_sample = 0u16;
    let mut data_slice: Option<&[u8]> = None;

    while offset + 8 <= bytes.len() {
        let id = &bytes[offset..offset + 4];
        let size = u32::from_le_bytes([
            bytes[offset + 4],
            bytes[offset + 5],
            bytes[offset + 6],
            bytes[offset + 7],
        ]) as usize;
        offset += 8;
        if offset + size > bytes.len() {
            return Err(ParityError::InvalidWav("truncated chunk".into()));
        }
        let chunk = &bytes[offset..offset + size];
        if id == b"fmt " && size >= 16 {
            audio_format = u16::from_le_bytes([chunk[0], chunk[1]]);
            channels = u16::from_le_bytes([chunk[2], chunk[3]]);
            sample_rate = u32::from_le_bytes([chunk[4], chunk[5], chunk[6], chunk[7]]);
            bits_per_sample = u16::from_le_bytes([chunk[14], chunk[15]]);
        } else if id == b"data" {
            data_slice = Some(chunk);
        }
        offset += size + (size & 1);
    }

    let raw = data_slice.ok_or_else(|| ParityError::InvalidWav("missing data chunk".into()))?;
    let samples = match (audio_format, bits_per_sample) {
        (1, 16) => raw
            .chunks_exact(2)
            .map(|c| i16::from_le_bytes([c[0], c[1]]) as f32 / 32768.0)
            .collect(),
        (1, 24) => raw
            .chunks_exact(3)
            .map(|c| {
                let v = ((c[0] as i32) | ((c[1] as i32) << 8) | ((c[2] as i8 as i32) << 16)) as f32;
                v / 8388608.0
            })
            .collect(),
        (3, 32) => raw
            .chunks_exact(4)
            .map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]]))
            .collect(),
        _ => {
            return Err(ParityError::InvalidWav(format!(
                "unsupported format={audio_format} bits={bits_per_sample}"
            )))
        }
    };
    Ok((sample_rate, channels, samples))
}

pub fn bytes_sha256(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

pub fn pcm_sha256(samples: &[f32]) -> String {
    let mut hasher = Sha256::new();
    for s in samples {
        hasher.update(s.to_le_bytes());
    }
    let digest = hasher.finalize();
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use vast_core::VastEngine;

    #[test]
    fn bit_exact_and_audio_gates_behave_as_specified() {
        assert_exact_i16(&[0, 1024, -32768], &[0, 1024, -32768]).unwrap();
        assert!(assert_exact_i16(&[0, 1024], &[0, 1025]).is_err());

        let ref_sig: Vec<f32> = (0..1000).map(|i| (i as f32 * 0.05).sin() * 0.5).collect();
        let near_sig: Vec<f32> = ref_sig.iter().map(|&s| s + 1e-6).collect();
        let diff = check_audio_gate(&ref_sig, &near_sig, ParityGate::DryVoice).unwrap();
        assert!(diff.snr_db > 105.0);

        let noisy_sig: Vec<f32> = ref_sig.iter().map(|&s| s + 1e-2).collect();
        assert!(check_audio_gate(&ref_sig, &noisy_sig, ParityGate::DryVoice).is_err());

        let mut engine = VastEngine::new();
        let mut l = vec![0.0f32; 64];
        let mut r = vec![0.0f32; 64];
        engine.render_block(&mut l, &mut r);
        assert_eq!(pcm_sha256(&l).len(), 64);
    }
}
