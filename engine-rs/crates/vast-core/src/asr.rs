//! K2000 ASR modulation envelope (`OriginalASRTrajectory.swift` + `ASR.swift`).

use crate::fun::FunFunctions;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(u8)]
pub enum AsrMode {
    #[default]
    Normal = 0,
    Hold = 1,
    Repeat = 2,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u16)]
pub enum OriginalAsrStage {
    Waiting = 196,
    Delay = 250,
    Attack = 330,
    Hold = 374,
    TriggeredRelease = 454,
    AutomaticRelease = 534,
    Completed = 572,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OriginalAsrTrajectory {
    pub stage: OriginalAsrStage,
    pub progress: u16,
    pub level: u16,
    pub mode: AsrMode,
    pub times: (usize, usize, usize),
}

impl OriginalAsrTrajectory {
    pub const fn new(mode: AsrMode, times: (usize, usize, usize)) -> Self {
        Self {
            stage: OriginalAsrStage::Waiting,
            progress: 0,
            level: 0,
            mode,
            times,
        }
    }

    #[inline(always)]
    pub fn value(&self) -> f32 {
        (self.level as f32) / 32_768.0
    }

    pub fn cold(&mut self, trigger: i16) {
        self.stage = OriginalAsrStage::Waiting;
        self.progress = 0;
        self.level = if trigger >= 0x4000 && self.times.0 == 0 && self.times.1 == 0 {
            32767
        } else {
            0
        };
    }

    pub fn tick(&mut self, trigger: i16) {
        match self.stage {
            OriginalAsrStage::Waiting => {
                if trigger >= 0x5000 {
                    self.progress = Self::DELAY_WORDS[self.times.0];
                    if self.progress == 0 {
                        self.begin_attack();
                    } else {
                        self.stage = OriginalAsrStage::Delay;
                    }
                }
            }
            OriginalAsrStage::Delay => {
                if trigger <= 0x3000 {
                    self.level = 0;
                    self.stage = OriginalAsrStage::Waiting;
                } else {
                    self.progress = self.progress.wrapping_sub(20);
                    if (self.progress as i16) <= 0 {
                        self.begin_attack();
                    }
                }
            }
            OriginalAsrStage::Attack => {
                if trigger <= 0x3000 {
                    self.begin_release(false);
                } else {
                    self.level = self.level.wrapping_add(self.progress);
                    if (self.level as i16) < 0 {
                        self.level = 32767;
                        self.stage = OriginalAsrStage::Hold;
                    }
                }
            }
            OriginalAsrStage::Hold => {
                if trigger <= 0x3000 {
                    self.begin_release(false);
                } else if self.mode != AsrMode::Hold {
                    self.begin_release(true);
                }
            }
            OriginalAsrStage::TriggeredRelease => {
                if trigger >= 0x5000 {
                    self.begin_attack();
                } else {
                    self.subtract_release();
                }
            }
            OriginalAsrStage::AutomaticRelease => self.subtract_release(),
            OriginalAsrStage::Completed => {
                if trigger <= 0x3000 {
                    self.level = 0;
                    self.stage = OriginalAsrStage::Waiting;
                } else if self.mode == AsrMode::Repeat {
                    self.begin_attack();
                }
            }
        }
    }

    fn begin_attack(&mut self) {
        if self.times.1 < 4 {
            self.level = 32767;
            self.stage = OriginalAsrStage::Hold;
        } else {
            self.progress = Self::SLOPE_WORDS[self.times.1];
            self.stage = OriginalAsrStage::Attack;
        }
    }

    fn begin_release(&mut self, automatic: bool) {
        if self.times.2 < 4 {
            self.level = 0;
            self.stage = OriginalAsrStage::Completed;
        } else {
            self.progress = Self::SLOPE_WORDS[self.times.2];
            self.stage = if automatic {
                OriginalAsrStage::AutomaticRelease
            } else {
                OriginalAsrStage::TriggeredRelease
            };
        }
    }

    fn subtract_release(&mut self) {
        self.level = self.level.wrapping_sub(self.progress);
        if (self.level as i16) < 0 {
            self.level = 0;
            self.stage = OriginalAsrStage::Completed;
        }
    }

    pub const DELAY_WORDS: [u16; 256] = [
        0,2,5,10,20,40,60,80,100,120,140,160,180,200,220,240,260,280,300,320,
        340,360,380,400,420,440,460,480,500,520,540,560,580,600,620,640,660,680,700,720,
        740,760,780,800,820,840,860,880,900,920,940,960,980,1000,1020,1040,1060,1080,1100,1120,
        1140,1160,1180,1200,1220,1240,1260,1280,1300,1320,1340,1360,1380,1400,1420,1440,1460,1480,1500,1520,
        1540,1560,1580,1600,1620,1640,1660,1680,1700,1720,1740,1760,1780,1800,1820,1840,1860,1880,1900,1920,
        1940,1960,1980,2000,2040,2080,2120,2160,2200,2240,2280,2320,2360,2400,2440,2480,2520,2560,2600,2640,
        2680,2720,2760,2800,2840,2880,2920,2960,3000,3040,3080,3120,3160,3200,3240,3280,3320,3360,3400,3440,
        3480,3520,3560,3600,3640,3680,3720,3760,3800,3840,3880,3920,3960,4000,4040,4080,4120,4160,4200,4240,
        4280,4320,4360,4400,4440,4480,4520,4560,4600,4640,4680,4720,4760,4800,4840,4880,4920,4960,5000,5100,
        5200,5300,5400,5500,5600,5700,5800,5900,6000,6100,6200,6300,6400,6500,6600,6700,6800,6900,7000,7100,
        7200,7300,7400,7500,7600,7700,7800,7900,8000,8100,8200,8300,8400,8500,8600,8700,8800,8900,9000,9100,
        9200,9300,9400,9500,9600,9700,9800,9900,10000,10500,11000,11500,12000,12500,13000,13500,14000,14500,15000,16000,
        17000,18000,19000,20000,21000,22000,23000,24000,25000,30000,35000,40000,45000,50000,55000,60000,
    ];

    pub const SLOPE_WORDS: [u16; 256] = [
        32768,32768,32768,32768,32768,16384,10922,8192,6555,5461,4681,4096,3641,3277,2979,2731,2520,2340,2185,2048,
        1927,1820,1724,1639,1560,1490,1425,1365,1310,1260,1214,1170,1130,1092,1057,1024,993,964,936,910,
        886,862,840,819,799,780,762,745,728,712,697,683,669,655,642,630,618,607,596,585,
        575,565,555,546,537,529,520,512,504,497,489,482,475,468,461,455,449,443,437,431,
        426,420,415,410,405,400,395,390,386,381,377,372,368,364,360,356,352,348,345,341,
        338,334,331,328,321,315,309,303,298,293,288,282,278,273,269,264,260,256,252,248,
        245,241,237,234,231,228,224,221,218,216,213,210,207,205,202,200,197,195,193,190,
        188,186,184,182,180,178,176,174,172,171,169,167,166,164,162,161,159,157,156,155,
        153,152,150,149,148,146,145,144,142,141,140,139,138,137,135,134,133,132,131,129,
        126,124,121,119,117,115,113,111,109,107,106,104,102,101,99,98,96,95,94,92,
        91,90,89,87,86,85,84,83,82,81,80,79,78,77,76,75,74,74,73,72,
        71,70,70,69,68,68,67,66,66,62,60,57,55,52,50,49,47,45,44,41,
        39,36,34,33,31,30,28,27,26,22,19,16,39111,39360,39610,39860,
    ];
}

#[derive(Debug, Clone, Copy, Default)]
pub struct AsrConfig {
    pub active: bool,
    pub trigger_source: usize,
    pub mode: AsrMode,
    pub delay_seconds: f32,
    pub attack_seconds: f32,
    pub release_seconds: f32,
    pub encoded_times: Option<(usize, usize, usize)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FallbackStage {
    Idle,
    Delay,
    Attack,
    Hold,
    Release,
}

#[derive(Debug, Clone, Copy)]
pub struct Asr {
    pub config: AsrConfig,
    pub value: f32,
    stage: FallbackStage,
    samples_left: i32,
    increment: f32,
    trigger_high: bool,
    pub original_trajectory: Option<OriginalAsrTrajectory>,
    original_trigger_word: i16,
    original_provider_frames: u32,
}

impl Asr {
    pub const SAMPLE_RATE: f32 = 44_100.0;

    pub fn new() -> Self {
        Self {
            config: AsrConfig::default(),
            value: 0.0,
            stage: FallbackStage::Idle,
            samples_left: 0,
            increment: 0.0,
            trigger_high: false,
            original_trajectory: None,
            original_trigger_word: 0,
            original_provider_frames: 0,
        }
    }

    pub fn configure(&mut self, config: AsrConfig) {
        self.config = config;
        self.reset();
    }

    pub fn reconfigure_without_reset(&mut self, config: AsrConfig) {
        let was_qualified = self.original_trajectory.is_some();
        self.config = config;
        if was_qualified != config.encoded_times.is_some() {
            self.reset();
            return;
        }
        if let (Some(times), Some(traj)) = (config.encoded_times, self.original_trajectory.as_mut()) {
            traj.times = times;
            traj.mode = config.mode;
        }
    }

    pub fn reset(&mut self) {
        self.value = 0.0;
        self.stage = FallbackStage::Idle;
        self.samples_left = 0;
        self.increment = 0.0;
        self.trigger_high = false;
        self.original_trigger_word = 0;
        self.original_provider_frames = 0;
        self.original_trajectory = self
            .config
            .encoded_times
            .map(|t| OriginalAsrTrajectory::new(self.config.mode, t));
    }

    pub fn set_initial_trigger(&mut self, source_value: f32) {
        if !self.config.active {
            return;
        }
        if let Some(traj) = self.original_trajectory.as_mut() {
            self.original_trigger_word = FunFunctions::encode(source_value) as i16;
            traj.cold(self.original_trigger_word);
            self.value = traj.value();
            return;
        }
        self.trigger_high = FunFunctions::encode(source_value) >= 0x4000;
        if self.trigger_high {
            self.start_cycle();
        }
    }

    pub fn set_trigger(&mut self, source_value: f32) {
        if !self.config.active {
            return;
        }
        if self.original_trajectory.is_some() {
            self.original_trigger_word = FunFunctions::encode(source_value) as i16;
            return;
        }
        let word = FunFunctions::encode(source_value);
        let high = if self.trigger_high { word > 0x3000 } else { word >= 0x5000 };
        if high && !self.trigger_high {
            self.start_cycle();
        } else if !high && self.trigger_high {
            match self.stage {
                FallbackStage::Delay | FallbackStage::Attack | FallbackStage::Hold => {
                    self.begin_release()
                }
                FallbackStage::Release | FallbackStage::Idle => {}
            }
        }
        self.trigger_high = high;
    }

    #[inline(always)]
    pub fn next_sample(&mut self, control_tick: Option<bool>) -> f32 {
        if !self.config.active {
            return 0.0;
        }
        if let Some(traj) = self.original_trajectory.as_mut() {
            let fire = control_tick.unwrap_or(self.original_provider_frames == 881);
            if fire {
                traj.tick(self.original_trigger_word);
                self.value = traj.value();
            }
            if control_tick.is_none() {
                self.original_provider_frames = (self.original_provider_frames + 1) % 882;
            }
            return self.value;
        }
        match self.stage {
            FallbackStage::Idle | FallbackStage::Hold => {}
            FallbackStage::Delay => {
                self.samples_left -= 1;
                if self.samples_left <= 0 {
                    self.begin_attack();
                }
            }
            FallbackStage::Attack => {
                self.value = (self.value + self.increment).min(1.0);
                self.samples_left -= 1;
                if self.samples_left <= 0 {
                    self.value = 1.0;
                    match self.config.mode {
                        AsrMode::Normal | AsrMode::Repeat => self.begin_release(),
                        AsrMode::Hold => self.stage = FallbackStage::Hold,
                    }
                }
            }
            FallbackStage::Release => {
                self.value = (self.value + self.increment).max(0.0);
                self.samples_left -= 1;
                if self.samples_left <= 0 {
                    self.value = 0.0;
                    if self.config.mode == AsrMode::Repeat && self.trigger_high {
                        self.start_cycle();
                    } else {
                        self.stage = FallbackStage::Idle;
                    }
                }
            }
        }
        self.value
    }

    fn start_cycle(&mut self) {
        let delay = (self.config.delay_seconds * Self::SAMPLE_RATE) as i32;
        if delay > 0 {
            self.stage = FallbackStage::Delay;
            self.samples_left = delay;
            self.increment = 0.0;
        } else {
            self.begin_attack();
        }
    }

    fn begin_attack(&mut self) {
        let samples = (self.config.attack_seconds * Self::SAMPLE_RATE) as i32;
        if samples > 0 {
            self.stage = FallbackStage::Attack;
            self.samples_left = samples;
            self.increment = (1.0 - self.value) / (samples as f32);
        } else {
            self.value = 1.0;
            match self.config.mode {
                AsrMode::Normal | AsrMode::Repeat => self.begin_release(),
                AsrMode::Hold => self.stage = FallbackStage::Hold,
            }
        }
    }

    fn begin_release(&mut self) {
        let samples = (self.config.release_seconds * Self::SAMPLE_RATE) as i32;
        if samples > 0 && self.value > 0.0 {
            self.stage = FallbackStage::Release;
            self.samples_left = samples;
            self.increment = -self.value / (samples as f32);
        } else {
            self.value = 0.0;
            if self.config.mode == AsrMode::Repeat && self.trigger_high && samples > 0 {
                self.start_cycle();
            } else {
                self.stage = FallbackStage::Idle;
            }
        }
    }
}

impl Default for Asr {
    fn default() -> Self {
        Self::new()
    }
}
