//! Kurzweil K2000 binary formats: `krz-bundle-v1` manifests, `.krz` headers,
//! PCM ROM slices, and embedded Hobbes owner command lookup tables.

pub mod bundle;

use thiserror::Error;

/// Embedded 212 KB K2000 Hobbes owner command table binary.
pub const ORIGINAL_OWNER_COMMAND_TABLES: &[u8] =
    include_bytes!("../resources/OriginalOwnerCommandTables.bin");

/// Embedded big-endian `u16` K2000 LFO increment table (13,202 entries, indices -14401..=-1200).
pub const LFO_INCREMENTS_BIN: &[u8] =
    include_bytes!("../resources/LfoIncrements.bin");

/// Expected uncompressed size of `k2000_pcm.bin` (8 MiB = 4,194,304 16-bit words).
pub const K2000_PCM_ROM_BYTES: usize = 8 * 1024 * 1024;

/// Four-byte `.krz` file magic ("PRAM").
pub const KRZ_MAGIC: &[u8; 4] = b"PRAM";

#[derive(Debug, Error)]
pub enum KrzError {
    #[error("truncated KRZ archive (expected at least {expected} bytes, got {actual})")]
    Truncated { expected: usize, actual: usize },
    #[error("invalid KRZ magic header")]
    InvalidMagic,
    #[error("PCM ROM size mismatch (expected {expected} bytes, got {actual})")]
    InvalidPcmRomSize { expected: usize, actual: usize },
}

/// Minimal parsed header of a Kurzweil `.krz` bank file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KrzHeader {
    pub data_offset: u32,
    pub os_version: u32,
}

impl KrzHeader {
    pub fn parse(bytes: &[u8]) -> Result<Self, KrzError> {
        if bytes.len() < 32 {
            return Err(KrzError::Truncated {
                expected: 32,
                actual: bytes.len(),
            });
        }
        if &bytes[0..4] != KRZ_MAGIC {
            return Err(KrzError::InvalidMagic);
        }
        let data_offset = u32::from_be_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]);
        let os_version = u32::from_be_bytes([bytes[12], bytes[13], bytes[14], bytes[15]]);
        Ok(Self {
            data_offset,
            os_version,
        })
    }
}

/// Unified asset provider implemented by both native filesystem host and browser WASM cache.
pub trait AssetStore {
    fn pcm_rom(&self) -> Option<&[i16]>;
    fn bank_bytes(&self, bank_name: &str) -> Option<&[u8]>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embeds_owner_command_tables() {
        assert_eq!(ORIGINAL_OWNER_COMMAND_TABLES.len(), 217_321);
        assert_eq!(&ORIGINAL_OWNER_COMMAND_TABLES[0..8], b"K2OCMD01");
    }

    #[test]
    fn parses_valid_krz_magic() {
        let mut buf = vec![0u8; 32];
        buf[0..4].copy_from_slice(b"PRAM");
        buf[4..8].copy_from_slice(&0x0000_0020u32.to_be_bytes());
        buf[12..16].copy_from_slice(&354u32.to_be_bytes());
        let hdr = KrzHeader::parse(&buf).unwrap();
        assert_eq!(hdr.data_offset, 32);
        assert_eq!(hdr.os_version, 354);
    }
}
