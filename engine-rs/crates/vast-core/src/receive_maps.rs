//! Original FFA2/1038E/1047C velocity & pressure receive maps (`ReceiveMaps.swift`).

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReceiveMap {
    pub id: i32,
    pub name: &'static str,
    pub knots: [i32; 8],
    outputs: [i32; 128],
}

impl ReceiveMap {
    /// Literal original `0x57E0` MIDI-byte Q15 word table.
    #[inline(always)]
    pub const fn control_word(midi: i32) -> i32 {
        let input = if midi < 0 { 0 } else if midi > 127 { 127 } else { midi };
        input * 258 + (input >> 6)
    }

    #[inline(always)]
    pub fn control_value(midi: i32) -> f32 {
        (Self::control_word(midi) as f32) / 32_768.0
    }

    pub fn new(id: i32, name: &'static str, knots: [i32; 8]) -> Self {
        let mut points: Vec<(i32, i32)> = Vec::with_capacity(10);
        points.push((0, 0));
        for (index, &input) in knots.iter().enumerate() {
            assert!((0..=127).contains(&input));
            let point = (input, 4095 + 4096 * (index as i32));
            let insert = points
                .iter()
                .position(|&(px, _)| px > input)
                .unwrap_or(points.len());
            points.insert(insert, point);
        }
        points.push((128, 32767));

        let mut outputs = [0i32; 128];
        let mut x = points[0].0;
        let mut y: i32 = points[0].1 << 16;
        for &(px, py) in &points[1..] {
            if px <= x {
                continue;
            }
            let target: i32 = py << 16;
            let step: i32 = target.wrapping_sub(y) / (px - x);
            while x < px {
                let raw = y >> 24;
                outputs[x as usize] = if x == 0 { raw } else { raw.max(1) };
                x += 1;
                y = y.wrapping_add(step);
            }
        }
        Self { id, name, knots, outputs }
    }

    #[inline(always)]
    pub fn mapped(&self, midi: i32) -> i32 {
        self.outputs[midi.clamp(0, 127) as usize]
    }

    pub const VELOCITY_SPECS: [(i32, &'static str, [i32; 8]); 17] = [
        (1, "Linear", [15, 31, 47, 63, 79, 95, 111, 127]),
        (2, "Medium", [57, 80, 88, 96, 107, 113, 119, 123]),
        (3, "Hard", [60, 83, 91, 99, 110, 116, 122, 124]),
        (4, "Harder", [63, 86, 94, 102, 113, 119, 125, 127]),
        (5, "Hardest", [68, 91, 99, 107, 118, 124, 125, 127]),
        (6, "Easy", [53, 76, 85, 93, 104, 111, 116, 120]),
        (7, "Easier", [50, 73, 82, 90, 101, 108, 113, 117]),
        (8, "Easiest", [47, 70, 79, 87, 98, 105, 110, 114]),
        (9, "HardestCmprs", [70, 92, 99, 108, 116, 122, 126, 127]),
        (10, "MediumCmprs", [52, 75, 85, 94, 105, 113, 119, 123]),
        (11, "EasiestCmprs", [42, 66, 76, 84, 96, 104, 110, 114]),
        (12, "EasyLinear", [9, 25, 41, 57, 73, 89, 105, 121]),
        (13, "EasierLinear", [5, 18, 34, 50, 66, 82, 98, 114]),
        (14, "EasiestLinear", [1, 11, 27, 43, 59, 75, 91, 107]),
        (15, "HardLinear", [21, 37, 53, 69, 85, 101, 117, 127]),
        (16, "HarderLinear", [27, 43, 59, 75, 91, 107, 123, 127]),
        (17, "HardestLinear", [35, 51, 67, 83, 99, 115, 125, 127]),
    ];

    pub const PRESSURE_SPECS: [(i32, &'static str, [i32; 8]); 8] = [
        (1, "Linear", [15, 31, 47, 63, 79, 95, 111, 127]),
        (2, "Hard", [26, 42, 55, 70, 85, 101, 117, 127]),
        (3, "Harder", [51, 59, 73, 88, 102, 118, 126, 127]),
        (4, "Hardest", [60, 73, 83, 94, 107, 120, 125, 127]),
        (5, "Easy", [15, 27, 41, 58, 74, 87, 103, 122]),
        (6, "Easier", [11, 23, 36, 54, 70, 83, 99, 118]),
        (7, "Easiest", [6, 18, 30, 47, 62, 74, 89, 107]),
        (8, "Medium", [39, 53, 67, 81, 91, 103, 113, 127]),
    ];

    pub fn factory_velocity(id: i32) -> Option<Self> {
        Self::VELOCITY_SPECS
            .iter()
            .find(|(sid, _, _)| *sid == id)
            .map(|&(id, name, knots)| Self::new(id, name, knots))
    }

    pub fn factory_pressure(id: i32) -> Option<Self> {
        Self::PRESSURE_SPECS
            .iter()
            .find(|(sid, _, _)| *sid == id)
            .map(|&(id, name, knots)| Self::new(id, name, knots))
    }
}
