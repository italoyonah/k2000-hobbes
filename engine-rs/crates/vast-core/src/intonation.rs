//! All 17 factory Kurzweil K2000 intonation tables (`Intonation.swift`).

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IntonationTable {
    pub id: i32,
    pub name: &'static str,
    pub cents: [i16; 12],
}

impl IntonationTable {
    #[inline(always)]
    pub fn offset(&self, note: i32, tonic: i32) -> f32 {
        let index = (note - tonic).rem_euclid(12) as usize;
        self.cents[index] as f32
    }

    /// Original 68000 `DIVS` signed remainder behavior (`IntonationTable.originalOffset`).
    #[inline]
    pub fn original_offset(
        &self,
        note: i32,
        tonic: i32,
        switching: bool,
        selected_id_word: Option<u16>,
    ) -> Option<i16> {
        if !(0..=127).contains(&note) || !(0..=11).contains(&tonic) {
            return None;
        }
        let remainder = (note - tonic) % 12; // signed remainder matches Swift `%` and 68000 DIVS
        if remainder >= 0 {
            return Some(self.cents[remainder as usize]);
        }
        if remainder == -1 {
            return Some((((tonic as u16) << 8) | u16::from(switching)) as i16);
        }
        if remainder == -2 {
            return selected_id_word.map(|w| w as i16);
        }
        None
    }

    pub fn by_id(id: i32) -> Option<&'static Self> {
        Self::FACTORY.iter().find(|t| t.id == id)
    }

    pub const EQUAL: Self = Self { id: 1, name: "Equal", cents: [0; 12] };

    pub const FACTORY: [Self; 17] = [
        Self::EQUAL,
        Self { id: 2, name: "ClassicJust", cents: [0, -29, 4, 16, -14, -2, -10, 2, 14, -16, 18, -12] },
        Self { id: 3, name: "Just/b7th", cents: [0, -29, 4, 16, -14, -2, -10, 2, 14, -16, -31, -12] },
        Self { id: 4, name: "Harmonic", cents: [0, 5, 4, -2, -14, -29, -49, 2, 41, 6, -31, -12] },
        Self { id: 5, name: "JustHarmonic", cents: [0, 5, 4, 16, -14, -2, -49, 2, 41, -16, -31, -12] },
        Self { id: 6, name: "Werkmeister", cents: [0, -8, -3, -3, -7, 0, -9, -1, -6, -6, -1, -9] },
        Self { id: 7, name: "1/5th Comma", cents: [0, -16, -5, 7, -9, 2, -14, -2, 9, -7, 5, -12] },
        Self { id: 8, name: "1/4th Comma", cents: [0, -24, -7, 10, -14, 3, -21, -3, 14, -10, 7, -17] },
        Self { id: 9, name: "IndianRaga", cents: [0, -10, 4, -6, -16, -2, -12, 2, -8, -18, -4, -14] },
        Self { id: 10, name: "Arabic", cents: [0, 30, -20, -50, -45, 2, 23, 6, -14, -43, -70, 10] },
        Self { id: 11, name: "1Bali/Java", cents: [0, 27, -58, -42, -123, -130, -126, -211, 24, -61, -57, -142] },
        Self { id: 12, name: "2Bali/Java", cents: [0, 51, -36, -26, -113, -125, -117, -204, 51, -36, -27, -114] },
        Self { id: 13, name: "3Bali/Java", cents: [0, -65, -28, -25, -57, 15, -85, -13, -46, -43, -5, -71] },
        Self { id: 14, name: "Tibetian", cents: [0, -42, 32, 10, -22, 22, 18, 25, -27, -4, 19, -14] },
        Self { id: 15, name: "CarlosAlpha", cents: [0, -12, -44, -66, -88, -110, -132, -164, -176, -198, -220, -242] },
        Self { id: 16, name: "Pyth/aug4", cents: [0, -10, 4, -6, 8, -2, 12, 2, -8, 6, -4, 10] },
        Self { id: 17, name: "Pyth/dim5", cents: [0, -10, 4, -6, 8, -2, -12, 2, -8, 6, -4, 10] },
    ];
}
