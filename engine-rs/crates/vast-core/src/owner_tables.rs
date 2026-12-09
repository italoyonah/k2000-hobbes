//! Residual numeric tables (`OriginalOwnerCommandTables.bin`, magic `K2OCMD01` v1)
//! and pre-built inverse lookup tables (`HobbesFourPoleProjection`).

use std::sync::OnceLock;
use thiserror::Error;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u16)]
pub enum OwnerTable {
    PrimaryCommand = 1,
    PrimaryState = 2,
    ResonanceCorrection = 3,
    ResonanceCommand = 4,
    SharedFilter = 5,
    Lp2Res = 6,
    Shape2 = 7,
    Oscillator = 8,
    WidthBase = 9,
    OscillatorSpecial = 10,
    WidthOffset = 11,
    OscillatorCorrection = 12,
    GetterNormal = 13,
    GetterNegativeOverflow = 14,
    GetterPositiveOverflow = 15,
    Xfade = 16,
}

impl OwnerTable {
    pub const ALL: [Self; 16] = [
        Self::PrimaryCommand,
        Self::PrimaryState,
        Self::ResonanceCorrection,
        Self::ResonanceCommand,
        Self::SharedFilter,
        Self::Lp2Res,
        Self::Shape2,
        Self::Oscillator,
        Self::WidthBase,
        Self::OscillatorSpecial,
        Self::WidthOffset,
        Self::OscillatorCorrection,
        Self::GetterNormal,
        Self::GetterNegativeOverflow,
        Self::GetterPositiveOverflow,
        Self::Xfade,
    ];

    fn from_u16(raw: u16) -> Option<Self> {
        Self::ALL.iter().copied().find(|t| *t as u16 == raw)
    }

    const fn spec(self) -> (ElementKind, i32, i32) {
        match self {
            Self::PrimaryCommand => (ElementKind::Signed16, -3137, 7370),
            Self::PrimaryState => (ElementKind::Signed16, -3137, 7370),
            Self::ResonanceCorrection => (ElementKind::Signed16, -2400, 4800),
            Self::ResonanceCommand => (ElementKind::Signed16, -3375, 13779),
            Self::SharedFilter => (ElementKind::Signed16, -4177, 7660),
            Self::Lp2Res => (ElementKind::Signed16, -4177, 7093),
            Self::Shape2 => (ElementKind::Signed16, 1, 4000),
            Self::Oscillator => (ElementKind::Signed16, -10177, 12307),
            Self::WidthBase => (ElementKind::Signed16, 0, 255),
            Self::OscillatorSpecial => (ElementKind::Signed16, -128, 127),
            Self::WidthOffset => (ElementKind::Signed16, 0, 6000),
            Self::OscillatorCorrection => (ElementKind::Unsigned8, -14768, -4800),
            Self::GetterNormal => (ElementKind::Signed32, -8, 7),
            Self::GetterNegativeOverflow => (ElementKind::Signed32, 0, 0),
            Self::GetterPositiveOverflow => (ElementKind::Signed32, 0, 0),
            Self::Xfade => (ElementKind::Signed16, -1000, 994),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
enum ElementKind {
    Signed16 = 1,
    Signed32 = 2,
    Unsigned8 = 3,
}

impl ElementKind {
    fn from_u8(raw: u8) -> Option<Self> {
        match raw {
            1 => Some(Self::Signed16),
            2 => Some(Self::Signed32),
            3 => Some(Self::Unsigned8),
            _ => None,
        }
    }

    const fn size(self) -> usize {
        match self {
            Self::Signed16 => 2,
            Self::Signed32 => 4,
            Self::Unsigned8 => 1,
        }
    }
}

#[derive(Debug, Error)]
pub enum TableLoadError {
    #[error("owner-command table resource is truncated")]
    Truncated,
    #[error("owner-command table resource has invalid magic")]
    BadMagic,
    #[error("unsupported owner-command table version {0}")]
    BadVersion(u16),
    #[error("duplicate owner-command table section {0}")]
    DuplicateSection(u16),
    #[error("unknown owner-command table section {0}")]
    UnknownSection(u16),
    #[error("invalid owner-command table section {0}")]
    InvalidSection(u16),
    #[error("missing owner-command table section {0:?}")]
    MissingSection(OwnerTable),
    #[error("trailing bytes in owner-command table resource")]
    TrailingBytes,
}

struct Section {
    kind: ElementKind,
    lower: i32,
    upper: i32,
    bytes: Box<[u8]>,
}

pub struct OriginalOwnerCommandTables {
    sections: [Option<Section>; 17],
}

impl OriginalOwnerCommandTables {
    pub fn shared() -> &'static Self {
        static SHARED: OnceLock<OriginalOwnerCommandTables> = OnceLock::new();
        SHARED.get_or_init(|| {
            Self::parse(krz_format::ORIGINAL_OWNER_COMMAND_TABLES)
                .expect("embedded OriginalOwnerCommandTables.bin must be valid")
        })
    }

    pub fn parse(data: &[u8]) -> Result<Self, TableLoadError> {
        let mut cursor = 0usize;
        let take = |cursor: &mut usize, count: usize| -> Result<&[u8], TableLoadError> {
            if *cursor + count > data.len() {
                return Err(TableLoadError::Truncated);
            }
            let slice = &data[*cursor..*cursor + count];
            *cursor += count;
            Ok(slice)
        };
        let u16_be = |cursor: &mut usize| -> Result<u16, TableLoadError> {
            let b = take(cursor, 2)?;
            Ok(u16::from_be_bytes([b[0], b[1]]))
        };
        let u32_be = |cursor: &mut usize| -> Result<u32, TableLoadError> {
            let b = take(cursor, 4)?;
            Ok(u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
        };

        if take(&mut cursor, 8)? != b"K2OCMD01" {
            return Err(TableLoadError::BadMagic);
        }
        let version = u16_be(&mut cursor)?;
        if version != 1 {
            return Err(TableLoadError::BadVersion(version));
        }
        let count = u16_be(&mut cursor)? as usize;
        if count != OwnerTable::ALL.len() {
            return Err(TableLoadError::Truncated);
        }

        let mut directory = Vec::with_capacity(count);
        let mut seen = [false; 17];
        for _ in 0..count {
            let raw_id = u16_be(&mut cursor)?;
            let table = OwnerTable::from_u16(raw_id).ok_or(TableLoadError::UnknownSection(raw_id))?;
            if seen[table as usize] {
                return Err(TableLoadError::DuplicateSection(raw_id));
            }
            seen[table as usize] = true;
            let kind_byte = take(&mut cursor, 1)?[0];
            let kind = ElementKind::from_u8(kind_byte).ok_or(TableLoadError::InvalidSection(raw_id))?;
            if take(&mut cursor, 1)?[0] != 0 {
                return Err(TableLoadError::InvalidSection(raw_id));
            }
            let lower = u32_be(&mut cursor)? as i32;
            let upper = u32_be(&mut cursor)? as i32;
            let elem_count = u32_be(&mut cursor)? as usize;
            let length = u32_be(&mut cursor)? as usize;
            directory.push((table, kind, lower, upper, elem_count, length));
        }

        let mut sections: [Option<Section>; 17] = std::array::from_fn(|_| None);
        for (table, kind, lower, upper, elem_count, length) in directory {
            let (exp_kind, exp_lower, exp_upper) = table.spec();
            let exp_count = (exp_upper - exp_lower + 1) as usize;
            if kind != exp_kind
                || lower != exp_lower
                || upper != exp_upper
                || elem_count != exp_count
                || length != exp_count * kind.size()
            {
                return Err(TableLoadError::InvalidSection(table as u16));
            }
            let bytes = take(&mut cursor, length)?.to_vec().into_boxed_slice();
            sections[table as usize] = Some(Section {
                kind,
                lower,
                upper,
                bytes,
            });
        }
        if cursor != data.len() {
            return Err(TableLoadError::TrailingBytes);
        }
        for table in OwnerTable::ALL {
            if sections[table as usize].is_none() {
                return Err(TableLoadError::MissingSection(table));
            }
        }
        Ok(Self { sections })
    }

    #[inline(always)]
    pub fn signed16(&self, table: OwnerTable, index: i32) -> i16 {
        let s = self.sections[table as usize].as_ref().unwrap();
        debug_assert!(s.kind == ElementKind::Signed16 && index >= s.lower && index <= s.upper);
        let offset = ((index - s.lower) as usize) * 2;
        i16::from_be_bytes([s.bytes[offset], s.bytes[offset + 1]])
    }

    #[inline(always)]
    pub fn signed32(&self, table: OwnerTable, index: i32) -> i32 {
        let s = self.sections[table as usize].as_ref().unwrap();
        debug_assert!(s.kind == ElementKind::Signed32 && index >= s.lower && index <= s.upper);
        let offset = ((index - s.lower) as usize) * 4;
        i32::from_be_bytes([
            s.bytes[offset],
            s.bytes[offset + 1],
            s.bytes[offset + 2],
            s.bytes[offset + 3],
        ])
    }

    #[inline(always)]
    pub fn unsigned8(&self, table: OwnerTable, index: i32) -> u8 {
        let s = self.sections[table as usize].as_ref().unwrap();
        debug_assert!(s.kind == ElementKind::Unsigned8 && index >= s.lower && index <= s.upper);
        s.bytes[(index - s.lower) as usize]
    }
}

/// Pre-built 7 × 65,536-entry inverse lookup tables (896 KB total, built once at init).
pub struct HobbesFourPoleProjection {
    primary: Box<[i16]>,
    resonance: Box<[i16]>,
    correction: Box<[i16]>,
    secondary: Box<[i16]>,
    width_frequency: Box<[i16]>,
    width_offset: Box<[i16]>,
    lp2res: Box<[i16]>,
}

impl HobbesFourPoleProjection {
    pub fn shared() -> &'static Self {
        static SHARED: OnceLock<HobbesFourPoleProjection> = OnceLock::new();
        SHARED.get_or_init(Self::build)
    }

    pub fn build() -> Self {
        let tables = OriginalOwnerCommandTables::shared();
        Self {
            primary: Self::inverse(tables, OwnerTable::PrimaryCommand, -3137..=7370),
            resonance: Self::inverse(tables, OwnerTable::ResonanceCommand, -3375..=13779),
            correction: Self::inverse(tables, OwnerTable::ResonanceCorrection, -2400..=4800),
            secondary: Self::inverse(tables, OwnerTable::SharedFilter, -4177..=7660),
            width_frequency: Self::inverse(tables, OwnerTable::SharedFilter, -4177..=7368),
            width_offset: Self::inverse(tables, OwnerTable::WidthOffset, 0..=6000),
            lp2res: Self::inverse(tables, OwnerTable::Lp2Res, -4177..=7093),
        }
    }

    fn inverse(
        tables: &OriginalOwnerCommandTables,
        table: OwnerTable,
        domain: std::ops::RangeInclusive<i32>,
    ) -> Box<[i16]> {
        let mut indices = vec![i32::MAX; 65536];
        for index in domain {
            let word = (tables.signed16(table, index) as i32 + 32768) as usize;
            if index < indices[word] {
                indices[word] = index;
            }
        }
        let mut left = vec![-1i32; 65536];
        let mut previous = -1i32;
        for word in 0..65536 {
            if indices[word] != i32::MAX {
                previous = word as i32;
            }
            left[word] = previous;
        }
        let mut result = vec![0i16; 65536];
        let mut next = 65536i32;
        for word in (0..65536).rev() {
            if indices[word] != i32::MAX {
                next = word as i32;
            }
            let l = left[word];
            let w = word as i32;
            let best = if l < 0 {
                indices[next as usize]
            } else if next == 65536 || w - l < next - w {
                indices[l as usize]
            } else if w - l > next - w {
                indices[next as usize]
            } else {
                indices[l as usize].min(indices[next as usize])
            };
            result[word] = best as i16;
        }
        result.into_boxed_slice()
    }

    #[inline(always)]
    pub fn primary_index(&self, word: i16) -> i32 {
        self.primary[(word as i32 + 32768) as usize] as i32
    }

    #[inline(always)]
    pub fn lp2res_index(&self, word: i16) -> i32 {
        self.lp2res[(word as i32 + 32768) as usize] as i32
    }

    #[inline(always)]
    pub fn secondary_index(&self, word: i16) -> i32 {
        self.secondary[(word as i32 + 32768) as usize] as i32
    }

    #[inline(always)]
    pub fn width_index(&self, word: i16, primary_index: i32) -> i32 {
        let q = self.width_frequency[(word as i32 + 32768) as usize] as i32;
        self.width_offset[(q - primary_index + 32768) as usize] as i32
    }

    #[inline(always)]
    pub fn resonance_index(&self, word: i16, primary_index: i32) -> i32 {
        let j = self.resonance[(word as i32 + 32768) as usize] as i32;
        let p = OriginalOwnerCommandTables::shared().signed16(OwnerTable::PrimaryState, primary_index) as i32;
        self.correction[(j - p + 32768).clamp(0, 65535) as usize] as i32
    }
}
