//! K2000 7-segment User AMPENV, ENV2/ENV3 auxiliary envelopes, and host fallback (`Envelope.swift`,
//! `OriginalUserAmplitudeTrajectory.swift`, `OriginalAuxiliaryEnvelope.swift`).

use crate::envelope_control::EnvelopeRateControl;
use crate::fixed_point::VastSample;
use crate::natural_envelope::NaturalAmplitudeProjection;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UserMotion {
    Hold,
    Upward,
    Downward,
    LogarithmicRise,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OriginalUserAmplitudeTrajectory {
    pub level: i32,
    pub target: i32,
    pub delta: i32,
    pub remaining: i32,
    pub motion: UserMotion,
    pub increment: u32,
    pub finished_segment: bool,
}

impl Default for OriginalUserAmplitudeTrajectory {
    fn default() -> Self {
        Self::new()
    }
}

impl OriginalUserAmplitudeTrajectory {
    pub const fn new() -> Self {
        Self {
            level: -19200 << 16,
            target: 0,
            delta: 0,
            remaining: 0,
            motion: UserMotion::Hold,
            increment: 0,
            finished_segment: false,
        }
    }

    #[inline]
    pub const fn source120_low_word(&self) -> u16 {
        let word = match self.motion {
            UserMotion::Hold | UserMotion::LogarithmicRise => self.remaining,
            UserMotion::Upward | UserMotion::Downward => self.target,
        };
        (word >> 16) as u16
    }

    #[inline]
    pub const fn output_word(&self) -> i16 {
        let biased = ((self.level >> 16) as i16 as i32) + 16383;
        if biased < 0 {
            0
        } else {
            (biased * 2) as i16
        }
    }

    pub fn enter(
        &mut self,
        target_word: i16,
        time_index: usize,
        control_cents: i32,
        distance_word: Option<i32>,
    ) {
        self.target = (target_word as i32) << 16;
        let distance = distance_word
            .map(|d| (d as i64) << 16)
            .unwrap_or_else(|| (self.target as i64) - (self.level as i64));
        self.finished_segment = false;
        if distance == 0 {
            self.motion = UserMotion::Hold;
            self.delta = 65535;
            self.remaining = 0xffff_0000u32 as i32;
        } else if distance < 0 {
            self.motion = UserMotion::Downward;
            self.delta = ((-distance) >> 16).min(65535) as i32;
        } else if distance <= (1200i64 << 16) {
            self.motion = UserMotion::Upward;
            self.delta = (distance >> 16) as i32;
        } else {
            self.motion = UserMotion::LogarithmicRise;
            self.level = (((self.level as u32) & 0xffff_0000) | ((target_word as u16) as u32)) as i32;
            let idx = ((distance >> 16) / 100).min(145) as usize;
            self.delta = Self::RISE_DELTAS[idx] as i32;
            self.remaining = self.delta << 16;
        }
        self.update_rate(time_index, control_cents);
    }

    pub fn update_rate(&mut self, time_index: usize, control_cents: i32) {
        let clamped_idx = time_index.min(255);
        let coefficient = EnvelopeRateControl::stage_coefficient(
            control_cents - EnvelopeRateControl::TIME_RATE_CENTS[clamped_idx],
        );
        self.increment = (self.delta as u32) * (coefficient as u32);
    }

    pub fn tick(&mut self) {
        match self.motion {
            UserMotion::Hold => {
                let before = self.remaining as u32;
                self.remaining = before.wrapping_sub(self.increment) as i32;
                self.finished_segment = before < self.increment;
            }
            UserMotion::Upward => {
                let next = (self.level as i64) + (self.increment as i64);
                self.finished_segment = next >= (self.target as i64) || next > (i32::MAX as i64);
                self.level = if self.finished_segment {
                    self.target
                } else {
                    next as i32
                };
            }
            UserMotion::Downward => {
                let next = (self.level as i64) - (self.increment as i64);
                self.finished_segment = next <= (self.target as i64) || next < (i32::MIN as i64);
                self.level = if self.finished_segment {
                    self.target
                } else {
                    next as i32
                };
            }
            UserMotion::LogarithmicRise => {
                self.remaining = self.remaining.wrapping_sub(self.increment as i32);
                let index = self.remaining >> 16;
                self.finished_segment = index <= 0;
                let target_hi_u16 = ((self.target >> 16) as u16) as i32;
                if self.finished_segment {
                    self.level = self.target | target_hi_u16;
                } else {
                    let t_hi = self.target >> 16;
                    let sum = t_hi + (Self::RISE_LOG[(index as usize).min(1023)] as i32);
                    let clamped = sum.min(32767).min(t_hi).max(-32767);
                    self.level = (clamped << 16) | target_hi_u16;
                }
            }
        }
    }

    pub const TARGETS: [i16; 101] = [
        -20000,-18000,-16000,-14000,-12000,-10000,-9600,-9200,-8800,-8400,-8000,-7800,-7600,-7400,-7200,-7000,-6800,-6600,-6400,-6200,-6000,-5920,-5840,-5760,
        -5680,-5600,-5520,-5440,-5360,-5280,-5200,-5120,-5040,-4960,-4880,-4800,-4720,-4640,-4560,-4480,-4400,-4320,-4240,-4160,-4080,-4000,-3920,-3840,
        -3760,-3680,-3600,-3520,-3440,-3360,-3280,-3200,-3120,-3040,-2960,-2880,-2800,-2720,-2640,-2560,-2480,-2400,-2320,-2240,-2160,-2080,-2000,-1933,
        -1866,-1800,-1734,-1667,-1600,-1533,-1466,-1400,-1334,-1267,-1200,-1133,-1066,-1000,-934,-867,-800,-733,-666,-600,-534,-467,-400,-333,
        -266,-200,-134,-67,0,
    ];

    pub const RISE_DELTAS: [i16; 146] = [
        57,111,162,210,255,298,339,377,413,447,480,510,539,566,592,616,639,660,680,700,718,735,751,766,
        781,794,807,819,831,841,852,861,870,879,887,895,902,909,915,921,927,932,937,942,947,951,955,959,
        962,966,969,972,975,978,980,983,985,987,989,991,993,995,996,998,999,1001,1002,1003,1004,1005,1006,1007,
        1008,1009,1010,1011,1012,1012,1013,1014,1014,1015,1015,1016,1016,1017,1017,1018,1018,1018,1019,1019,1019,1020,1020,1020,
        1020,1021,1021,1021,1021,1021,1021,1021,1021,1021,1021,1021,1021,1021,1021,1021,1021,1021,1021,1021,1021,1021,1021,1021,
        1021,1022,1022,1022,1022,1022,1022,1022,1022,1022,1022,1022,1022,1022,1022,1022,1022,1022,1022,1022,1022,1022,1022,1022,
        1022,1023,
    ];

    pub const RISE_LOG: [i16; 1024] = [
        0,-2,-3,-5,-7,-9,-10,-12,-14,-15,-17,-19,-20,-22,-24,-26,-27,-29,-31,-33,-34,-36,-38,-39,
        -41,-43,-45,-46,-48,-50,-52,-53,-55,-57,-59,-60,-62,-64,-66,-67,-69,-71,-73,-75,-76,-78,-80,-82,
        -83,-85,-87,-89,-91,-92,-94,-96,-98,-99,-101,-103,-105,-107,-108,-110,-112,-114,-116,-118,-119,-121,-123,-125,
        -127,-128,-130,-132,-134,-136,-138,-139,-141,-143,-145,-147,-149,-151,-152,-154,-156,-158,-160,-162,-164,-165,-167,-169,
        -171,-173,-175,-177,-179,-180,-182,-184,-186,-188,-190,-192,-194,-196,-197,-199,-201,-203,-205,-207,-209,-211,-213,-215,
        -217,-218,-220,-222,-224,-226,-228,-230,-232,-234,-236,-238,-240,-242,-244,-246,-248,-250,-251,-253,-255,-257,-259,-261,
        -263,-265,-267,-269,-271,-273,-275,-277,-279,-281,-283,-285,-287,-289,-291,-293,-295,-297,-299,-301,-303,-305,-307,-309,
        -311,-313,-315,-317,-319,-321,-324,-326,-328,-330,-332,-334,-336,-338,-340,-342,-344,-346,-348,-350,-352,-354,-357,-359,
        -361,-363,-365,-367,-369,-371,-373,-375,-377,-380,-382,-384,-386,-388,-390,-392,-394,-397,-399,-401,-403,-405,-407,-409,
        -412,-414,-416,-418,-420,-422,-425,-427,-429,-431,-433,-435,-438,-440,-442,-444,-446,-448,-451,-453,-455,-457,-460,-462,
        -464,-466,-468,-471,-473,-475,-477,-480,-482,-484,-486,-488,-491,-493,-495,-497,-500,-502,-504,-507,-509,-511,-513,-516,
        -518,-520,-523,-525,-527,-529,-532,-534,-536,-539,-541,-543,-546,-548,-550,-553,-555,-557,-560,-562,-564,-567,-569,-571,
        -574,-576,-578,-581,-583,-586,-588,-590,-593,-595,-597,-600,-602,-605,-607,-609,-612,-614,-617,-619,-622,-624,-626,-629,
        -631,-634,-636,-639,-641,-644,-646,-648,-651,-653,-656,-658,-661,-663,-666,-668,-671,-673,-676,-678,-681,-683,-686,-688,
        -691,-693,-696,-698,-701,-704,-706,-709,-711,-714,-716,-719,-721,-724,-727,-729,-732,-734,-737,-739,-742,-745,-747,-750,
        -753,-755,-758,-760,-763,-766,-768,-771,-774,-776,-779,-782,-784,-787,-790,-792,-795,-798,-800,-803,-806,-808,-811,-814,
        -816,-819,-822,-825,-827,-830,-833,-836,-838,-841,-844,-847,-849,-852,-855,-858,-860,-863,-866,-869,-872,-874,-877,-880,
        -883,-886,-889,-891,-894,-897,-900,-903,-906,-908,-911,-914,-917,-920,-923,-926,-929,-931,-934,-937,-940,-943,-946,-949,
        -952,-955,-958,-961,-964,-967,-970,-973,-976,-979,-982,-984,-987,-990,-993,-996,-1000,-1003,-1006,-1009,-1012,-1015,-1018,-1021,
        -1024,-1027,-1030,-1033,-1036,-1039,-1042,-1045,-1048,-1052,-1055,-1058,-1061,-1064,-1067,-1070,-1073,-1077,-1080,-1083,-1086,-1089,-1092,-1096,
        -1099,-1102,-1105,-1108,-1112,-1115,-1118,-1121,-1125,-1128,-1131,-1134,-1138,-1141,-1144,-1147,-1151,-1154,-1157,-1161,-1164,-1167,-1171,-1174,
        -1177,-1181,-1184,-1187,-1191,-1194,-1197,-1201,-1204,-1208,-1211,-1214,-1218,-1221,-1225,-1228,-1231,-1235,-1238,-1242,-1245,-1249,-1252,-1256,
        -1259,-1263,-1266,-1270,-1273,-1277,-1280,-1284,-1288,-1291,-1295,-1298,-1302,-1305,-1309,-1313,-1316,-1320,-1323,-1327,-1331,-1334,-1338,-1342,
        -1345,-1349,-1353,-1357,-1360,-1364,-1368,-1371,-1375,-1379,-1383,-1386,-1390,-1394,-1398,-1402,-1405,-1409,-1413,-1417,-1421,-1424,-1428,-1432,
        -1436,-1440,-1444,-1448,-1452,-1456,-1460,-1463,-1467,-1471,-1475,-1479,-1483,-1487,-1491,-1495,-1499,-1503,-1507,-1511,-1515,-1519,-1524,-1528,
        -1532,-1536,-1540,-1544,-1548,-1552,-1556,-1561,-1565,-1569,-1573,-1577,-1582,-1586,-1590,-1594,-1599,-1603,-1607,-1611,-1616,-1620,-1624,-1629,
        -1633,-1637,-1642,-1646,-1650,-1655,-1659,-1664,-1668,-1672,-1677,-1681,-1686,-1690,-1695,-1699,-1704,-1708,-1713,-1717,-1722,-1727,-1731,-1736,
        -1740,-1745,-1750,-1754,-1759,-1764,-1768,-1773,-1778,-1783,-1787,-1792,-1797,-1802,-1806,-1811,-1816,-1821,-1826,-1831,-1835,-1840,-1845,-1850,
        -1855,-1860,-1865,-1870,-1875,-1880,-1885,-1890,-1895,-1900,-1905,-1910,-1915,-1920,-1926,-1931,-1936,-1941,-1946,-1951,-1957,-1962,-1967,-1972,
        -1978,-1983,-1988,-1994,-1999,-2004,-2010,-2015,-2021,-2026,-2031,-2037,-2042,-2048,-2053,-2059,-2065,-2070,-2076,-2081,-2087,-2093,-2098,-2104,
        -2110,-2115,-2121,-2127,-2133,-2139,-2144,-2150,-2156,-2162,-2168,-2174,-2180,-2186,-2192,-2198,-2204,-2210,-2216,-2222,-2228,-2234,-2240,-2246,
        -2253,-2259,-2265,-2271,-2278,-2284,-2290,-2297,-2303,-2309,-2316,-2322,-2329,-2335,-2342,-2348,-2355,-2361,-2368,-2375,-2381,-2388,-2395,-2401,
        -2408,-2415,-2422,-2429,-2436,-2443,-2449,-2456,-2463,-2470,-2477,-2485,-2492,-2499,-2506,-2513,-2520,-2528,-2535,-2542,-2550,-2557,-2564,-2572,
        -2579,-2587,-2594,-2602,-2609,-2617,-2625,-2632,-2640,-2648,-2656,-2664,-2672,-2679,-2687,-2695,-2703,-2711,-2720,-2728,-2736,-2744,-2752,-2761,
        -2769,-2777,-2786,-2794,-2803,-2811,-2820,-2828,-2837,-2846,-2855,-2863,-2872,-2881,-2890,-2899,-2908,-2917,-2926,-2935,-2945,-2954,-2963,-2973,
        -2982,-2991,-3001,-3010,-3020,-3030,-3040,-3049,-3059,-3069,-3079,-3089,-3099,-3109,-3119,-3130,-3140,-3150,-3161,-3171,-3182,-3192,-3203,-3214,
        -3225,-3236,-3247,-3258,-3269,-3280,-3291,-3302,-3314,-3325,-3337,-3348,-3360,-3372,-3384,-3396,-3408,-3420,-3432,-3444,-3457,-3469,-3482,-3494,
        -3507,-3520,-3533,-3546,-3559,-3572,-3585,-3599,-3612,-3626,-3640,-3654,-3668,-3682,-3696,-3710,-3724,-3739,-3754,-3768,-3783,-3798,-3814,-3829,
        -3844,-3860,-3876,-3891,-3908,-3924,-3940,-3956,-3973,-3990,-4007,-4024,-4041,-4059,-4076,-4094,-4112,-4130,-4149,-4167,-4186,-4205,-4224,-4244,
        -4263,-4283,-4303,-4324,-4344,-4365,-4386,-4407,-4429,-4451,-4473,-4495,-4518,-4541,-4564,-4588,-4612,-4636,-4661,-4686,-4711,-4737,-4763,-4790,
        -4816,-4844,-4872,-4900,-4929,-4958,-4987,-5018,-5048,-5080,-5112,-5144,-5177,-5211,-5245,-5280,-5316,-5353,-5390,-5428,-5467,-5507,-5548,-5590,
        -5633,-5677,-5722,-5768,-5816,-5865,-5915,-5967,-6021,-6076,-6133,-6192,-6253,-6316,-6381,-6449,-6520,-6594,-6672,-6752,-6837,-6926,-7020,-7119,
        -7225,-7337,-7457,-7585,-7724,-7876,-8041,-8224,-8429,-8661,-8929,-9245,-9600,-12000,-14400,-19200,
    ];
}

#[derive(Debug, Clone, PartialEq)]
pub struct OriginalAuxiliaryEnvelope {
    pub targets: [i16; 7],
    pub times: [usize; 7],
    pub loop_type: i32,
    pub num_loops: i32,
    pub level: i32,
    pub target: i32,
    pub increment: u32,
    pub segment: usize,
    pub backward: bool,
    pub holding: bool,
    pub finished: bool,
    released: bool,
    loops_remaining: i32,
    release_offset: i32,
    remaining: u32,
    direction: i32,
    pub attack_rate: f32,
    pub decay_rate: f32,
    pub release_rate: f32,
}

impl OriginalAuxiliaryEnvelope {
    pub fn new(levels: [i32; 7], times: [usize; 7], loop_type: i32, num_loops: i32) -> Self {
        let mut compiled = levels;
        for i in 1..=2 {
            if times[i] == 0 {
                compiled[i] = compiled[i - 1];
            }
        }
        if times[4] == 0 {
            compiled[4] = 0;
        }
        if times[5] == 0 {
            compiled[5] = compiled[4];
        }
        let mut targets = [0i16; 7];
        for i in 0..7 {
            targets[i] = Self::LEVEL_WORDS[(compiled[i] + 100).clamp(0, 200) as usize];
        }
        Self {
            targets,
            times,
            loop_type,
            num_loops,
            level: 0,
            target: 0,
            increment: 0,
            segment: 0,
            backward: false,
            holding: false,
            finished: false,
            released: false,
            loops_remaining: num_loops,
            release_offset: 0,
            remaining: 0,
            direction: 0,
            attack_rate: 1.0,
            decay_rate: 1.0,
            release_rate: 1.0,
        }
    }

    #[inline]
    pub const fn output_word(&self) -> i16 {
        (self.level >> 16) as i16
    }

    #[inline]
    pub const fn adjacent_word(&self) -> u16 {
        self.level as u16
    }

    #[inline]
    pub const fn value(&self) -> VastSample {
        VastSample::new((self.output_word() as i32) << 8)
    }

    pub fn cold_constructor(&mut self) {
        self.level = if self.times[0] == 0 {
            (self.targets[0] as i32) << 16
        } else {
            0
        };
        self.segment = 0;
        self.backward = false;
        self.holding = false;
        self.finished = false;
    }

    pub fn trigger(&mut self, attack: f32, decay: f32, release: f32) {
        self.level = 0;
        self.release_offset = 0;
        self.loops_remaining = self.num_loops;
        self.released = false;
        self.holding = false;
        self.finished = false;
        self.backward = false;
        self.attack_rate = attack;
        self.decay_rate = decay;
        self.release_rate = release;
        self.enter(0, false, false);
    }

    pub fn initialize_provider(&mut self, flags: u8, attack: f32, decay: f32, release: f32) {
        self.trigger(attack, decay, release);
        self.released = flags == 0;
    }

    fn begin_release(&mut self) {
        self.release_offset = self.output_word() as i32;
        self.holding = false;
        self.backward = false;
        self.enter(4, false, false);
    }

    pub fn provider(&mut self, flags: u8, attack: f32, decay: f32, release: f32) {
        self.attack_rate = attack;
        self.decay_rate = decay;
        self.release_rate = release;
        if self.finished {
            return;
        }
        if self.released && flags != 0 {
            self.released = false;
            if (flags & 1) != 0 {
                self.release_offset = 0;
                self.loops_remaining = self.num_loops;
                self.holding = false;
                self.backward = false;
                self.enter(0, false, false);
            } else if self.targets[3] == 0 && self.loop_type == 0 {
                self.holding = false;
                self.backward = false;
                self.enter(3, false, false);
            } else {
                self.holding = true;
            }
            return;
        }
        if (flags & 8) != 0 {
            return;
        }
        if flags == 0 && !self.released {
            self.released = true;
            self.begin_release();
            return;
        }
        if self.holding {
            return;
        }
        let complete = match self.direction {
            1 => {
                let next = (self.level as i64) + ((self.increment as i32) as i64);
                let done = next >= (self.target as i64)
                    || next > (i32::MAX as i64)
                    || next < (i32::MIN as i64);
                self.level = if done { self.target } else { next as i32 };
                done
            }
            -1 => {
                let next = (self.level as i64) - ((self.increment as i32) as i64);
                let done = next <= (self.target as i64)
                    || next < (i32::MIN as i64)
                    || next > (i32::MAX as i64);
                self.level = if done { self.target } else { next as i32 };
                done
            }
            _ => {
                let before = self.remaining;
                self.remaining = before.wrapping_sub(self.increment);
                self.target = self.remaining as i32;
                before < self.increment
            }
        };
        if complete {
            self.advance();
        }
    }

    fn loop_transition(&mut self) -> Option<(usize, bool)> {
        if !((1..=3).contains(&self.loop_type) || (5..=7).contains(&self.loop_type)) {
            return None;
        }
        if self.num_loops != 0 && self.loops_remaining <= 0 {
            return None;
        }
        if self.num_loops > 0 {
            self.loops_remaining -= 1;
        }
        if self.loop_type <= 3 {
            Some(((self.loop_type - 1) as usize, false))
        } else {
            Some((3, true))
        }
    }

    fn advance(&mut self) {
        if self.backward {
            let start = (self.loop_type - 5) as usize;
            if self.segment > start {
                self.enter(self.segment - 1, true, false);
            } else {
                self.enter(start, false, false);
            }
        } else if self.segment == 3 {
            if let Some((idx, rev)) = self.loop_transition() {
                self.enter(idx, rev, true);
            } else {
                self.holding = true;
            }
        } else if self.segment == 6 {
            self.finished = true;
        } else {
            self.enter(self.segment + 1, false, false);
        }
    }

    fn enter(&mut self, initial: usize, reverse: bool, loop_entry: bool) {
        let mut index = initial;
        let mut reverse = reverse;
        let mut loop_entry = loop_entry;
        let mut visited: u16 = 0;
        while index <= 6 {
            let state = index + if reverse { 8 } else { 0 };
            let bit = 1u16 << state;
            if (visited & bit) != 0 {
                self.holding = true;
                return;
            }
            visited |= bit;
            self.segment = index;
            self.backward = reverse;
            let nominal_target = if reverse {
                if index > 0 {
                    self.targets[index - 1]
                } else {
                    self.targets[0]
                }
            } else {
                self.targets[index]
            };
            let nominal_start = if reverse {
                self.targets[index]
            } else if loop_entry {
                self.targets[3]
            } else if index == 0 || index == 4 {
                0
            } else {
                self.targets[index - 1]
            };
            let sum = (nominal_target as i32) + self.release_offset;
            let word = if sum < -32768 {
                -32767
            } else {
                sum.min(32767)
            } as i16;
            let time = if (loop_entry || reverse) && index == 0 && self.times[index] == 0 {
                4
            } else {
                self.times[index]
            };
            if time > 0 {
                self.target = (word as i32) << 16;
                let distance = if reverse && index == 0 {
                    -(self.targets[0] as i32)
                } else {
                    (nominal_target as i32) - (nominal_start as i32)
                };
                self.direction = if distance > 0 {
                    1
                } else if distance < 0 {
                    -1
                } else {
                    0
                };
                self.remaining = 0xffff_0000;
                if self.direction == 0 {
                    self.target = self.remaining as i32;
                }
                let delta = if distance == 0 {
                    65535u32
                } else {
                    distance.unsigned_abs().min(65535)
                };
                let rate = if index < 3 || (reverse && index == 3) {
                    self.attack_rate
                } else if index == 3 {
                    self.decay_rate
                } else {
                    self.release_rate
                };
                let cents = if rate.is_finite() && rate > 0.0 {
                    (1200.0 * (rate as f64).log2()).round() as i32
                } else {
                    0
                };
                let coeff = EnvelopeRateControl::stage_coefficient(
                    cents - EnvelopeRateControl::TIME_RATE_CENTS[time.min(255)],
                );
                self.increment = delta * (coeff as u32);
                return;
            }
            if !(1..=2).contains(&index) && index < 4 {
                self.level = (word as i32) << 16;
            }
            if reverse {
                let start = (self.loop_type - 5) as usize;
                if index > start {
                    index -= 1;
                } else {
                    reverse = false;
                    index = start;
                }
            } else if index == 3 {
                if let Some((next_idx, next_rev)) = self.loop_transition() {
                    index = next_idx;
                    reverse = next_rev;
                    loop_entry = true;
                } else {
                    self.holding = true;
                    return;
                }
            } else if index == 6 {
                self.finished = true;
                return;
            } else {
                index += 1;
            }
        }
        self.finished = true;
    }

    pub const LEVEL_WORDS: [i16; 201] = [
        -32768,-32439,-32111,-31783,-31456,-31128,-30800,-30473,-30145,-29817,-29490,-29162,-28834,-28507,-28179,-27851,-27524,-27196,-26868,-26541,
        -26213,-25885,-25558,-25230,-24902,-24575,-24247,-23919,-23592,-23264,-22936,-22609,-22281,-21953,-21626,-21298,-20970,-20643,-20315,-19987,
        -19660,-19332,-19004,-18677,-18349,-18021,-17694,-17366,-17038,-16711,-16383,-16055,-15728,-15400,-15072,-14745,-14417,-14089,-13762,-13434,
        -13106,-12779,-12451,-12123,-11796,-11468,-11140,-10813,-10485,-10157,-9830,-9502,-9174,-8847,-8519,-8191,-7864,-7536,-7208,-6881,
        -6553,-6225,-5898,-5570,-5242,-4915,-4587,-4259,-3932,-3604,-3276,-2949,-2621,-2293,-1966,-1638,-1310,-983,-655,-327,
        0,327,655,983,1310,1638,1966,2293,2621,2949,3276,3604,3932,4259,4587,4915,5242,5570,5898,6225,
        6553,6881,7208,7536,7864,8191,8519,8847,9174,9502,9830,10157,10485,10813,11140,11468,11796,12123,12451,12779,
        13106,13434,13762,14089,14417,14745,15072,15400,15728,16055,16383,16711,17038,17366,17694,18021,18349,18677,19004,19332,
        19660,19987,20315,20643,20970,21298,21626,21953,22281,22609,22936,23264,23592,23919,24247,24575,24902,25230,25558,25885,
        26213,26541,26868,27196,27524,27851,28179,28507,28834,29162,29490,29817,30145,30473,30800,31128,31456,31783,32111,32439,
        32767,
    ];
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct EnvelopeSegment {
    pub target_level: VastSample,
    pub duration_samples: i32,
    pub encoded_rate: Option<usize>,
}

#[derive(Debug, Clone)]
pub struct Envelope {
    pub segments: [EnvelopeSegment; 7],
    pub current_level: VastSample,
    pub segment_index: usize,
    pub samples_left: i32,
    pub increment: i64,
    pub holding: bool,
    pub finished: bool,
    loop_state_reached: bool,
    pub loop_type: i32,
    pub num_loops: i32,
    pub loops_remaining: i32,
    pub traversing_backward: bool,
    pub original_auxiliary: Option<OriginalAuxiliaryEnvelope>,
    original_auxiliary_legacy_released: bool,
    pub original_user_targets: Option<[i16; 7]>,
    pub original_user_trajectory: Option<OriginalUserAmplitudeTrajectory>,
    original_user_provider_frames: i32,
    original_user_release_offset: i32,
    original_user_loop_start_word: Option<i16>,
    original_user_released: bool,
    pub bipolar: bool,
    pub attack_rate: f32,
    pub decay_rate: f32,
    pub release_rate: f32,
    pub uses_firmware_rate_coefficients: bool,
    rate_phase: f64,
}

impl Default for Envelope {
    fn default() -> Self {
        Self::new()
    }
}

impl Envelope {
    pub const SAMPLE_RATE: f32 = 44_100.0;

    pub fn new() -> Self {
        Self {
            segments: [EnvelopeSegment::default(); 7],
            current_level: VastSample::ZERO,
            segment_index: 0,
            samples_left: 0,
            increment: 0,
            holding: false,
            finished: false,
            loop_state_reached: false,
            loop_type: 0,
            num_loops: 0,
            loops_remaining: 0,
            traversing_backward: false,
            original_auxiliary: None,
            original_auxiliary_legacy_released: false,
            original_user_targets: None,
            original_user_trajectory: None,
            original_user_provider_frames: 0,
            original_user_release_offset: 0,
            original_user_loop_start_word: None,
            original_user_released: false,
            bipolar: false,
            attack_rate: 1.0,
            decay_rate: 1.0,
            release_rate: 1.0,
            uses_firmware_rate_coefficients: false,
            rate_phase: 0.0,
        }
    }

    pub fn loop_state_reached(&self) -> bool {
        self.loop_state_reached
    }

    pub fn set_segment(
        &mut self,
        index: usize,
        level: i32,
        time_seconds: f32,
        encoded_rate: Option<usize>,
    ) {
        if index >= 7 {
            return;
        }
        let target = if self.bipolar {
            VastSample::from_f32((level.clamp(-100, 100) as f32) / 100.0)
        } else {
            VastSample::from_f32((level.clamp(0, 100) as f32) / 100.0)
        };
        let samples = (time_seconds * Self::SAMPLE_RATE) as i32;
        self.segments[index] = EnvelopeSegment {
            target_level: target,
            duration_samples: samples,
            encoded_rate,
        };
    }

    pub fn trigger(&mut self) {
        if let Some(aux) = self.original_auxiliary.as_mut() {
            aux.trigger(self.attack_rate, self.decay_rate, self.release_rate);
            self.publish_auxiliary();
            self.original_user_provider_frames = 0;
            self.original_auxiliary_legacy_released = false;
            return;
        }
        self.rate_phase = 0.0;
        self.current_level = VastSample::ZERO;
        self.original_user_provider_frames = 0;
        self.original_user_release_offset = 0;
        self.original_user_released = false;
        self.original_user_loop_start_word = None;
        self.original_user_trajectory = self
            .original_user_targets
            .map(|_| OriginalUserAmplitudeTrajectory::new());
        self.segment_index = 0;
        self.holding = false;
        self.finished = false;
        self.loop_state_reached = false;
        self.traversing_backward = false;
        self.loops_remaining = self.num_loops;
        self.enter_segment(0, false);
        if self.original_user_trajectory.is_some() && !self.holding && !self.finished {
            let done = {
                let traj = self.original_user_trajectory.as_mut().unwrap();
                traj.tick();
                traj.finished_segment
            };
            if done {
                self.advance_to_next_segment();
            }
        }
        if self.original_user_trajectory.is_some() {
            self.original_user_provider_frames = 1;
        }
        self.publish_original_user_gain();
    }

    pub fn release(&mut self) {
        if self.original_auxiliary.is_some() {
            self.original_auxiliary_legacy_released = true;
            let _ = self.advance_original_auxiliary_provider(0, false);
            return;
        }
        if self.finished {
            return;
        }
        self.loop_state_reached = true;
        self.holding = false;
        self.traversing_backward = false;
        self.original_user_loop_start_word = None;
        if let Some(traj) = self.original_user_trajectory.as_ref() {
            self.original_user_release_offset = traj.level >> 16;
        }
        self.enter_segment(4, false);
    }

    fn publish_auxiliary(&mut self) {
        if let Some(aux) = self.original_auxiliary.as_ref() {
            self.current_level = aux.value();
            self.segment_index = aux.segment;
            self.holding = aux.holding;
            self.finished = aux.finished;
            self.traversing_backward = aux.backward;
        }
    }

    pub fn prepare_original_auxiliary_constructor(&mut self) {
        if let Some(aux) = self.original_auxiliary.as_mut() {
            aux.cold_constructor();
        }
        self.publish_auxiliary();
    }

    pub fn advance_original_auxiliary_provider(&mut self, flags: u8, initialize: bool) -> VastSample {
        if let Some(aux) = self.original_auxiliary.as_mut() {
            if initialize {
                aux.initialize_provider(flags, self.attack_rate, self.decay_rate, self.release_rate);
            } else {
                aux.provider(flags, self.attack_rate, self.decay_rate, self.release_rate);
            }
        }
        self.publish_auxiliary();
        self.current_level
    }

    pub fn advance_original_user_provider(&mut self, flags: u8) -> VastSample {
        if self.original_user_trajectory.is_none() || self.finished {
            return self.current_level;
        }
        if self.original_user_released && flags != 0 {
            self.original_user_released = false;
            if (flags & 1) != 0 {
                self.original_user_release_offset = 0;
                self.original_user_loop_start_word = None;
                self.loops_remaining = self.num_loops;
                self.holding = false;
                self.loop_state_reached = false;
                self.enter_segment(0, false);
            } else if self
                .original_user_targets
                .map(|t| t[3] == OriginalUserAmplitudeTrajectory::TARGETS[0])
                .unwrap_or(false)
                && self.loop_type == 0
            {
                self.holding = false;
                self.traversing_backward = false;
                self.enter_segment(3, false);
            } else {
                self.hold_or_finish_decay();
            }
            self.publish_original_user_gain();
            return self.current_level;
        }
        if (flags & 8) != 0 {
            return self.current_level;
        }
        if flags == 0 && !self.original_user_released {
            self.original_user_released = true;
            self.release();
            return self.current_level;
        }
        self.next_sample(Some(true))
    }

    fn finish_original_user(&mut self) {
        self.finished = true;
        self.holding = false;
        self.current_level = VastSample::ZERO;
        if let Some(traj) = self.original_user_trajectory.as_mut() {
            traj.level = (-19200 << 16) | ((traj.level as u16) as i32);
        }
    }

    fn hold_or_finish_decay(&mut self) {
        self.loop_state_reached = true;
        if self
            .original_user_targets
            .map(|t| t[3] == OriginalUserAmplitudeTrajectory::TARGETS[0])
            .unwrap_or(false)
        {
            self.finish_original_user();
        } else {
            self.holding = true;
        }
    }

    fn original_user_start_word(&self, index: usize) -> i16 {
        let Some(targets) = self.original_user_targets else {
            return -20000;
        };
        if index == 0 {
            return -20000;
        }
        let mut previous = index - 1;
        while (1..=2).contains(&previous) && self.segments[previous].encoded_rate == Some(0) {
            previous -= 1;
        }
        targets[previous]
    }

    fn original_user_rate(&self, index: usize, backward: bool) -> f32 {
        if index < 3 || (backward && index == 3) {
            self.attack_rate
        } else if index == 3 {
            self.decay_rate
        } else {
            self.release_rate
        }
    }

    fn publish_original_user_gain(&mut self) {
        if let Some(traj) = self.original_user_trajectory.as_ref() {
            self.current_level = if self.finished {
                VastSample::ZERO
            } else {
                VastSample::from_f32(NaturalAmplitudeProjection::envelope_gain(traj.level) as f32)
            };
        }
    }

    fn start_level(&self, index: usize) -> VastSample {
        if index == 0 {
            return VastSample::ZERO;
        }
        let mut previous = index - 1;
        while (1..=2).contains(&previous) && self.segments[previous].duration_samples == 0 {
            previous -= 1;
        }
        self.segments[previous].target_level
    }

    fn loop_transition_from_decay(&mut self) -> Option<(usize, bool)> {
        if !((1..=3).contains(&self.loop_type) || (5..=7).contains(&self.loop_type)) {
            return None;
        }
        if self.num_loops != 0 && self.loops_remaining <= 0 {
            return None;
        }
        if self.num_loops > 0 {
            self.loops_remaining -= 1;
        }
        if self.loop_type <= 3 {
            self.original_user_loop_start_word = self.original_user_targets.map(|t| t[3]);
            Some(((self.loop_type - 1) as usize, false))
        } else {
            Some((3, true))
        }
    }

    fn enter_segment(&mut self, initial_index: usize, initial_backward: bool) {
        let mut index = initial_index;
        let mut backward = initial_backward;
        let mut visited_instant_states: u16 = 0;

        while index <= 6 {
            let state = index + if backward { 8 } else { 0 };
            let state_bit = 1u16 << state;
            if self.num_loops == 0 && (visited_instant_states & state_bit) != 0 {
                self.holding = true;
                self.samples_left = 0;
                self.increment = 0;
                return;
            }

            if index >= 3 {
                self.loop_state_reached = true;
            }
            self.segment_index = index;
            self.traversing_backward = backward;
            let seg = self.segments[index];
            let target = if backward {
                self.start_level(index)
            } else {
                seg.target_level
            };

            let user_time = if self.original_user_trajectory.is_some()
                && index == 0
                && !backward
                && self.original_user_loop_start_word.is_some()
                && seg.encoded_rate == Some(0)
            {
                4
            } else {
                seg.encoded_rate.unwrap_or(0)
            };
            let is_timed = if self.original_user_trajectory.is_none() {
                seg.duration_samples > 0
            } else {
                user_time > 0
            };

            if is_timed {
                self.samples_left = seg.duration_samples.max(1);
                let delta = (target.raw as i64) - (self.current_level.raw as i64);
                self.increment = delta / (seg.duration_samples.max(1) as i64);
                if let (Some(targets), Some(_)) = (
                    self.original_user_targets,
                    self.original_user_trajectory.as_ref(),
                ) {
                    let target_index = if backward { index.saturating_sub(1) } else { index };
                    let nominal_target = if index == 6 {
                        OriginalUserAmplitudeTrajectory::TARGETS[0]
                    } else if backward {
                        self.original_user_start_word(index)
                    } else {
                        targets[target_index]
                    };
                    let nominal_start = if index == 4 {
                        0i16
                    } else if backward {
                        targets[index]
                    } else {
                        self.original_user_loop_start_word
                            .unwrap_or_else(|| self.original_user_start_word(index))
                    };
                    self.original_user_loop_start_word = None;
                    let word = ((nominal_target as i32) + self.original_user_release_offset)
                        .clamp(-32767, 32767) as i16;
                    let rate = self.original_user_rate(index, backward);
                    let cents = if rate.is_finite() && rate > 0.0 {
                        (1200.0 * (rate as f64).log2()).round() as i32
                    } else {
                        0
                    };
                    let distance_word = (nominal_target as i32) - (nominal_start as i32);
                    self.original_user_trajectory.as_mut().unwrap().enter(
                        word,
                        user_time,
                        cents,
                        Some(distance_word),
                    );
                }
                return;
            }

            visited_instant_states |= state_bit;
            self.samples_left = 0;
            self.increment = 0;

            if !(1..=2).contains(&index) && !(self.original_user_trajectory.is_some() && index >= 4)
            {
                self.current_level = target;
                if let (Some(targets), Some(_)) = (
                    self.original_user_targets,
                    self.original_user_trajectory.as_ref(),
                ) {
                    let target_index = if backward { index.saturating_sub(1) } else { index };
                    let word = if backward {
                        self.original_user_start_word(index)
                    } else {
                        targets[target_index]
                    };
                    self.original_user_trajectory.as_mut().unwrap().level = (word as i32) << 16;
                    self.publish_original_user_gain();
                    self.original_user_loop_start_word = None;
                }
            }

            if backward {
                let loop_start = (self.loop_type - 5) as usize;
                if index > loop_start {
                    index -= 1;
                } else {
                    backward = false;
                    index = loop_start;
                }
                continue;
            }

            if index == 3 {
                if let Some((next_idx, next_back)) = self.loop_transition_from_decay() {
                    index = next_idx;
                    backward = next_back;
                    continue;
                }
                self.hold_or_finish_decay();
                return;
            }

            if index >= 6 {
                self.finish_original_user();
                return;
            }
            index += 1;
        }

        self.finished = true;
        self.current_level = VastSample::ZERO;
    }

    fn advance_to_next_segment(&mut self) {
        if self.traversing_backward {
            let loop_start = (self.loop_type - 5) as usize;
            if self.segment_index > loop_start {
                self.enter_segment(self.segment_index - 1, true);
            } else {
                self.enter_segment(loop_start, false);
            }
            return;
        }
        if self.segment_index == 3 {
            if let Some((next_idx, next_back)) = self.loop_transition_from_decay() {
                self.enter_segment(next_idx, next_back);
                return;
            }
            self.hold_or_finish_decay();
            return;
        }
        if self.segment_index >= 6 {
            self.finish_original_user();
            return;
        }
        self.enter_segment(self.segment_index + 1, false);
    }

    #[inline]
    pub fn next_sample(&mut self, control_tick: Option<bool>) -> VastSample {
        if self.original_auxiliary.is_some() {
            let tick = control_tick.unwrap_or(self.original_user_provider_frames == 881);
            if tick {
                let flags = if self.original_auxiliary_legacy_released { 0 } else { 1 };
                let _ = self.advance_original_auxiliary_provider(flags, false);
            }
            self.original_user_provider_frames = (self.original_user_provider_frames + 1) % 882;
            return self.current_level;
        }
        if self.finished {
            return VastSample::ZERO;
        }
        if self.original_user_trajectory.is_some() {
            if !self.holding {
                let tick = control_tick.unwrap_or(self.original_user_provider_frames == 0);
                if tick {
                    let done = {
                        let traj = self.original_user_trajectory.as_mut().unwrap();
                        traj.tick();
                        traj.finished_segment
                    };
                    if done {
                        self.advance_to_next_segment();
                    }
                }
                self.original_user_provider_frames = (self.original_user_provider_frames + 1) % 882;
            }
            if self.finished {
                self.current_level = VastSample::ZERO;
                return VastSample::ZERO;
            }
            let level = self.original_user_trajectory.as_ref().unwrap().level;
            let gain = NaturalAmplitudeProjection::envelope_gain(level);
            self.current_level = VastSample::from_f32(gain as f32);
            return self.current_level;
        }
        if self.holding {
            return self.current_level;
        }

        let mut rate = if self.segment_index < 3 {
            self.attack_rate
        } else if self.segment_index == 3 {
            self.decay_rate
        } else {
            self.release_rate
        };
        if self.uses_firmware_rate_coefficients {
            if let Some(encoded) = self.segments[self.segment_index].encoded_rate {
                if rate.is_finite() && rate > 0.0 {
                    let cents = (1200.0 * (rate as f64).log2()).round() as i32;
                    rate = EnvelopeRateControl::relative_stage_rate(encoded, cents) as f32;
                }
            }
        }
        self.rate_phase += (rate.clamp(0.000_001, 100_000.0)) as f64;
        let mut ticks = self.rate_phase as i32;
        self.rate_phase -= ticks as f64;
        while ticks > 0 && !self.holding && !self.finished {
            let step = ticks.min(self.samples_left);
            if step <= 0 {
                break;
            }
            let new_raw = (self.current_level.raw as i64) + self.increment * (step as i64);
            self.current_level.raw =
                VastSample::clamp(new_raw.clamp(i32::MIN as i64, i32::MAX as i64) as i32);
            self.samples_left -= step;
            ticks -= step;
            if self.samples_left == 0 {
                self.current_level = if self.traversing_backward {
                    self.start_level(self.segment_index)
                } else {
                    self.segments[self.segment_index].target_level
                };
                self.advance_to_next_segment();
            }
        }
        self.current_level
    }
}
