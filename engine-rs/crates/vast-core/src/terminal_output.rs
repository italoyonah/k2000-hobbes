//! K2000 terminal AMP, output pan, channel volume, mixer gain, voice selection word,
//! and DAC output coupling (`OriginalAMPGetter.swift`, `OriginalTerminalAMPParameters.swift`,
//! `OriginalOutputPan.swift`, `OriginalChannelVolume.swift`, `OriginalMixerGainModel.swift`,
//! `OriginalVoiceSelectionWord.swift`, `OriginalDACOutputCoupling.swift`).

use crate::firmware_control::FirmwareControl;
use crate::natural_envelope::{NaturalAmplitudeProjection, NaturalFirmwareAmplitude};
use crate::owner_tables::{OriginalOwnerCommandTables, OwnerTable};

pub struct OriginalAmpContextDefaults;
impl OriginalAmpContextDefaults {
    pub const GETTER_FLAGS: u8 = 0;
    pub const GETTER_SAMPLE: i8 = 0;
    pub const VOICE82: i16 = 0;
}

pub struct OriginalAmpGetter;

impl OriginalAmpGetter {
    #[inline]
    pub fn seed(raw: &[u8]) -> i16 {
        let w = ((((raw[12] as u16) << 8) | (raw[13] as u16)) & 0xfff0)
            .wrapping_add((raw[1] >> 4) as u16);
        w as i16
    }

    pub fn value(mode: i32, seed: i16, flags: u8, sample: i8, key_offset: i8) -> u32 {
        let mut byte = seed as u8;
        if (flags & 0x60) == 0x60 {
            byte = byte.wrapping_shl(4);
        }
        byte &= 0xf0;
        let mut overflow = false;
        let add = |byte: &mut u8, overflow: &mut bool, rhs: i8| {
            let left = *byte;
            let right = rhs as u8;
            let result = left.wrapping_add(right);
            *overflow = ((!(left ^ right)) & (left ^ result) & 0x80) != 0;
            *byte = result;
        };
        let subtract = |byte: &mut u8, overflow: &mut bool, rhs: i8| {
            let left = *byte;
            let right = rhs as u8;
            let result = left.wrapping_sub(right);
            *overflow = ((left ^ right) & (left ^ result) & 0x80) != 0;
            *byte = result;
        };
        if mode != 0 {
            add(&mut byte, &mut overflow, sample);
        }
        if !overflow && mode == 2 {
            add(&mut byte, &mut overflow, key_offset);
        } else if !overflow && mode == 3 {
            subtract(&mut byte, &mut overflow, key_offset);
        }
        let tables = OriginalOwnerCommandTables::shared();
        let result = if overflow {
            let tbl = if (byte & 0x80) != 0 {
                OwnerTable::GetterPositiveOverflow
            } else {
                OwnerTable::GetterNegativeOverflow
            };
            tables.signed32(tbl, 0)
        } else {
            tables.signed32(OwnerTable::GetterNormal, ((byte as i8) as i32) >> 4)
        };
        result as u32
    }
}

/// Original AMP-family authored payload compiler prefix and output getter (`NaturalEnvelope.swift`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NaturalFirmwareAmpParameters {
    pub raw: [u8; 14],
}

impl NaturalFirmwareAmpParameters {
    pub fn from_raw(raw: &[u8]) -> Option<Self> {
        if raw.len() != 14 {
            return None;
        }
        let mut buf = [0u8; 14];
        buf.copy_from_slice(raw);
        Some(Self { raw: buf })
    }

    pub fn compiled_words(&self) -> [i16; 9] {
        let signed = |idx: usize| (self.raw[idx] as i8) as i32;
        [
            (signed(0) * 200) as i16,
            (signed(2) * 4) as i16,
            (signed(3) * 200) as i16,
            (self.raw[4] as i16) * 8,
            (signed(5) * 200) as i16,
            (self.raw[6] as i16) * 8,
            ((signed(8) - signed(7)) * 200) as i16,
            (signed(7) * 200) as i16,
            (self.raw[9] as i16) * 8,
        ]
    }

    #[inline] pub fn source1(&self) -> usize { self.raw[4] as usize }
    #[inline] pub fn depth_source(&self) -> usize { self.raw[6] as usize }
    #[inline] pub fn source2(&self) -> usize { self.raw[9] as usize }

    #[inline]
    pub const fn accepts_compiler_class(value: i32) -> bool {
        matches!(value, 1 | 48 | 49 | 75)
    }

    pub fn initial_gain(&self, note_word: i16, velocity_word: i16, selected_volume: i16) -> i32 {
        let w = self.compiled_words();
        NaturalFirmwareAmplitude::initial_gain(
            w[0],
            w[1],
            w[2],
            note_word.wrapping_sub(15360),
            velocity_word ^ 32767,
            selected_volume,
        )
    }

    pub fn effective_gain(
        &self,
        initial: i32,
        voice82: i16,
        source1_word: i16,
        depth_source_word: i16,
        source2_word: i16,
        route: u32,
    ) -> i32 {
        let w = self.compiled_words();
        NaturalFirmwareAmplitude::effective_gain(
            initial,
            voice82,
            source1_word,
            w[4],
            depth_source_word,
            w[6],
            w[7],
            source2_word,
            Self::fixed_gain(route),
        )
    }

    #[inline]
    pub fn getter_mode(&self) -> i32 {
        ((self.raw[13] & 12) >> 2) as i32
    }

    #[inline]
    pub fn route_word(&self) -> i16 {
        OriginalAmpGetter::seed(&self.raw)
    }

    #[inline]
    pub fn route(&self, layer_flags_1a: u8, channel_d2: i8, key_5c: i8) -> u32 {
        OriginalAmpGetter::value(
            self.getter_mode(),
            self.route_word(),
            layer_flags_1a,
            channel_d2,
            key_5c,
        )
    }

    #[inline]
    pub const fn fixed_gain(route: u32) -> i16 {
        (route >> 16) as u16 as i16
    }
}

/// Original registered class 38 (A1F28) and class 39 (A26C4) terminal recipes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OriginalTerminalAmpParameters {
    pub compiler_class: i32,
    pub first: NaturalFirmwareAmpParameters,
    pub second: NaturalFirmwareAmpParameters,
}

impl OriginalTerminalAmpParameters {
    pub fn new(compiler_class: i32, first: &[u8], second: &[u8]) -> Option<Self> {
        if compiler_class != 38 && compiler_class != 39 {
            return None;
        }
        Some(Self {
            compiler_class,
            first: NaturalFirmwareAmpParameters::from_raw(first)?,
            second: NaturalFirmwareAmpParameters::from_raw(second)?,
        })
    }

    pub fn source_indices(&self) -> [usize; 6] {
        [
            self.first.source1(),
            self.first.depth_source(),
            self.first.source2(),
            self.second.source1(),
            self.second.depth_source(),
            self.second.source2(),
        ]
    }

    pub fn initial_gains(
        &self,
        note_word: i16,
        velocity_word: i16,
        selected_volume: i16,
    ) -> [i32; 2] {
        [
            self.first.initial_gain(note_word, velocity_word, selected_volume),
            self.second.initial_gain(note_word, velocity_word, selected_volume),
        ]
    }

    pub fn balance_position(
        &self,
        note_word: i16,
        velocity_word: i16,
        channel_balance: i16,
        word: impl Fn(usize) -> i16,
    ) -> i32 {
        let signed = |i: usize| (self.first.raw[i] as i8) as i16;
        let initial = (signed(0) as i32) * 10
            + (((note_word.wrapping_sub(15360) as i32) * ((signed(2) * 2) as i32)) >> 8)
            + (FirmwareControl::modulation(velocity_word, signed(3) * 20) as i32);
        let depth = FirmwareControl::modulation(
            word(self.first.depth_source()),
            (signed(8) - signed(7)) * 20,
        )
        .wrapping_add(signed(7) * 20);
        let position = initial
            + (FirmwareControl::modulation(word(self.first.source1()), signed(5) * 20) as i32)
            + (FirmwareControl::modulation(word(self.first.source2()), depth) as i32)
            + ((channel_balance >> 4) as i32);
        position.clamp(-1000, 1000)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn gains_q23(
        &self,
        level: i32,
        initial: [i32; 2],
        note_word: i16,
        velocity_word: i16,
        voice82: i16,
        routes: [u32; 2],
        word: impl Fn(usize) -> i16,
    ) -> [i32; 2] {
        let gain = |p: &NaturalFirmwareAmpParameters, base: i32, route: u32| {
            p.effective_gain(
                base,
                voice82,
                word(p.source1()),
                word(p.depth_source()),
                word(p.source2()),
                route,
            )
        };
        if self.compiler_class == 38 {
            return [
                NaturalAmplitudeProjection::combined_gain_q23(level, gain(&self.first, initial[0], routes[0])),
                NaturalAmplitudeProjection::combined_gain_q23(level, gain(&self.second, initial[1], routes[1])),
            ];
        }
        let position = self.balance_position(note_word, velocity_word, 0, &word);
        let common = gain(&self.second, initial[1], 0);
        [
            NaturalAmplitudeProjection::combined_gain_q23(
                level,
                common - (Self::attenuation(position) as i32),
            ),
            NaturalAmplitudeProjection::combined_gain_q23(
                level,
                common - (Self::attenuation(-position) as i32),
            ),
        ]
    }

    #[inline]
    pub const fn attenuation(position: i32) -> i16 {
        let clamped = if position < -1000 {
            -1000
        } else if position > 1000 {
            1000
        } else {
            position
        };
        Self::BALANCE_ATTENUATION[(clamped + 1000) as usize]
    }

    pub const BALANCE_ATTENUATION: [i16; 2001] = [
        0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,
        0,1,1,1,1,1,1,1,1,1,1,1,1,1,1,1,1,1,1,1,1,1,1,1,1,2,2,2,2,2,2,2,
        2,2,2,2,2,2,2,2,2,3,3,3,3,3,3,3,3,3,3,3,3,3,4,4,4,4,4,4,4,4,4,4,
        4,4,5,5,5,5,5,5,5,5,5,5,6,6,6,6,6,6,6,6,6,7,7,7,7,7,7,7,7,7,8,8,
        8,8,8,8,8,8,9,9,9,9,9,9,9,9,10,10,10,10,10,10,10,11,11,11,11,11,11,11,12,12,12,12,
        12,12,13,13,13,13,13,13,13,14,14,14,14,14,14,15,15,15,15,15,15,16,16,16,16,16,17,17,17,17,17,17,
        18,18,18,18,18,19,19,19,19,19,20,20,20,20,20,20,21,21,21,21,22,22,22,22,22,23,23,23,23,23,24,24,
        24,24,24,25,25,25,25,26,26,26,26,26,27,27,27,27,28,28,28,28,29,29,29,29,30,30,30,30,30,31,31,31,
        31,32,32,32,32,33,33,33,34,34,34,34,35,35,35,35,36,36,36,36,37,37,37,37,38,38,38,39,39,39,39,40,
        40,40,41,41,41,41,42,42,42,43,43,43,43,44,44,44,45,45,45,46,46,46,46,47,47,47,48,48,48,49,49,49,
        50,50,50,50,51,51,51,52,52,52,53,53,53,54,54,54,55,55,55,56,56,56,57,57,57,58,58,58,59,59,59,60,
        60,61,61,61,62,62,62,63,63,63,64,64,64,65,65,66,66,66,67,67,67,68,68,69,69,69,70,70,70,71,71,72,
        72,72,73,73,74,74,74,75,75,75,76,76,77,77,77,78,78,79,79,79,80,80,81,81,82,82,82,83,83,84,84,84,
        85,85,86,86,87,87,87,88,88,89,89,90,90,90,91,91,92,92,93,93,94,94,94,95,95,96,96,97,97,98,98,99,
        99,99,100,100,101,101,102,102,103,103,104,104,105,105,106,106,106,107,107,108,108,109,109,110,110,111,111,112,112,113,113,114,
        114,115,115,116,116,117,117,118,118,119,119,120,120,121,121,122,122,123,123,124,125,125,126,126,127,127,128,128,129,129,130,130,
        131,131,132,133,133,134,134,135,135,136,136,137,137,138,139,139,140,140,141,141,142,142,143,144,144,145,145,146,146,147,148,148,
        149,149,150,151,151,152,152,153,153,154,155,155,156,156,157,158,158,159,159,160,161,161,162,162,163,164,164,165,166,166,167,167,
        168,169,169,170,171,171,172,172,173,174,174,175,176,176,177,178,178,179,180,180,181,181,182,183,183,184,185,185,186,187,187,188,
        189,189,190,191,191,192,193,193,194,195,196,196,197,198,198,199,200,200,201,202,202,203,204,205,205,206,207,207,208,209,210,210,
        211,212,212,213,214,215,215,216,217,218,218,219,220,220,221,222,223,223,224,225,226,226,227,228,229,229,230,231,232,232,233,234,
        235,236,236,237,238,239,239,240,241,242,243,243,244,245,246,247,247,248,249,250,250,251,252,253,254,255,255,256,257,258,259,259,
        260,261,262,263,264,264,265,266,267,268,269,269,270,271,272,273,274,274,275,276,277,278,279,280,281,281,282,283,284,285,286,287,
        287,288,289,290,291,292,293,294,295,295,296,297,298,299,300,301,302,303,304,305,305,306,307,308,309,310,311,312,313,314,315,316,
        317,318,319,319,320,321,322,323,324,325,326,327,328,329,330,331,332,333,334,335,336,337,338,339,340,341,342,343,344,345,346,347,
        348,349,350,351,352,353,354,355,356,357,358,359,360,361,362,363,364,365,366,367,368,369,370,372,373,374,375,376,377,378,379,380,
        381,382,383,384,385,387,388,389,390,391,392,393,394,395,396,398,399,400,401,402,403,404,405,407,408,409,410,411,412,413,414,416,
        417,418,419,420,421,423,424,425,426,427,428,430,431,432,433,434,436,437,438,439,440,442,443,444,445,446,448,449,450,451,453,454,
        455,456,457,459,460,461,462,464,465,466,468,469,470,471,473,474,475,476,478,479,480,482,483,484,485,487,488,489,491,492,493,495,
        496,497,499,500,501,503,504,505,507,508,509,511,512,514,515,516,518,519,520,522,523,525,526,527,529,530,532,533,534,536,537,539,
        540,542,543,544,546,547,549,550,552,553,555,556,557,559,560,562,563,565,566,568,569,571,572,574,575,577,578,580,581,583,584,586,
        588,589,591,592,594,595,597,598,600,602,603,605,606,608,609,611,613,614,616,617,619,621,622,624,625,627,629,630,632,633,635,637,
        638,640,641,643,645,646,648,650,651,653,654,656,658,659,661,663,664,666,668,669,671,673,674,676,678,679,681,683,684,686,688,689,
        691,693,694,696,698,699,701,703,705,706,708,710,711,713,715,716,718,720,722,723,725,727,729,730,732,734,735,737,739,741,742,744,
        746,748,749,751,753,755,756,758,760,762,764,765,767,769,771,772,774,776,778,780,781,783,785,787,789,790,792,794,796,798,800,801,
        803,805,807,809,810,812,814,816,818,820,822,823,825,827,829,831,833,835,836,838,840,842,844,846,848,850,851,853,855,857,859,861,
        863,865,867,869,870,872,874,876,878,880,882,884,886,888,890,892,894,896,898,900,901,903,905,907,909,911,913,915,917,919,921,923,
        925,927,929,931,933,935,937,939,941,943,945,947,949,951,953,955,957,959,961,964,966,968,970,972,974,976,978,980,982,984,986,988,
        990,992,995,997,999,1001,1003,1005,1007,1009,1011,1013,1016,1018,1020,1022,1024,1026,1028,1030,1033,1035,1037,1039,1041,1043,1046,1048,1050,1052,1054,1056,
        1059,1061,1063,1065,1067,1070,1072,1074,1076,1078,1081,1083,1085,1087,1089,1092,1094,1096,1098,1101,1103,1105,1107,1110,1112,1114,1116,1119,1121,1123,1126,1128,
        1130,1132,1135,1137,1139,1142,1144,1146,1149,1151,1153,1155,1158,1160,1162,1165,1167,1170,1172,1174,1177,1179,1181,1184,1186,1188,1191,1193,1196,1198,1200,1203,
        1205,1208,1210,1212,1215,1217,1220,1222,1225,1227,1229,1232,1234,1237,1239,1242,1244,1247,1249,1252,1254,1257,1259,1262,1264,1267,1269,1272,1274,1277,1279,1282,
        1284,1287,1289,1292,1294,1297,1299,1302,1305,1307,1310,1312,1315,1318,1320,1323,1325,1328,1331,1333,1336,1338,1341,1344,1346,1349,1352,1354,1357,1360,1362,1365,
        1368,1370,1373,1376,1378,1381,1384,1386,1389,1392,1395,1397,1400,1403,1405,1408,1411,1414,1416,1419,1422,1425,1428,1430,1433,1436,1439,1441,1444,1447,1450,1453,
        1456,1458,1461,1464,1467,1470,1473,1476,1478,1481,1484,1487,1490,1493,1496,1499,1502,1504,1507,1510,1513,1516,1519,1522,1525,1528,1531,1534,1537,1540,1543,1546,
        1549,1552,1555,1558,1561,1564,1567,1570,1573,1576,1579,1582,1585,1588,1591,1595,1598,1601,1604,1607,1610,1613,1616,1619,1623,1626,1629,1632,1635,1638,1642,1645,
        1648,1651,1654,1658,1661,1664,1667,1670,1674,1677,1680,1683,1687,1690,1693,1697,1700,1703,1706,1710,1713,1716,1720,1723,1727,1730,1733,1737,1740,1743,1747,1750,
        1754,1757,1760,1764,1767,1771,1774,1778,1781,1785,1788,1792,1795,1799,1802,1806,1809,1813,1816,1820,1823,1827,1830,1834,1838,1841,1845,1848,1852,1856,1859,1863,
        1867,1870,1874,1878,1881,1885,1889,1892,1896,1900,1904,1907,1911,1915,1919,1922,1926,1930,1934,1938,1941,1945,1949,1953,1957,1961,1965,1968,1972,1976,1980,1984,
        1988,1992,1996,2000,2004,2008,2012,2016,2020,2024,2028,2032,2036,2040,2044,2048,2052,2056,2060,2065,2069,2073,2077,2081,2085,2090,2094,2098,2102,2106,2111,2115,
        2119,2123,2128,2132,2136,2141,2145,2149,2154,2158,2162,2167,2171,2176,2180,2184,2189,2193,2198,2202,2207,2211,2216,2220,2225,2229,2234,2238,2243,2248,2252,2257,
        2262,2266,2271,2276,2280,2285,2290,2294,2299,2304,2309,2313,2318,2323,2328,2333,2338,2342,2347,2352,2357,2362,2367,2372,2377,2382,2387,2392,2397,2402,2407,2412,
        2417,2422,2427,2433,2438,2443,2448,2453,2459,2464,2469,2474,2480,2485,2490,2496,2501,2506,2512,2517,2522,2528,2533,2539,2544,2550,2555,2561,2566,2572,2578,2583,
        2589,2595,2600,2606,2612,2617,2623,2629,2635,2640,2646,2652,2658,2664,2670,2676,2682,2688,2694,2700,2706,2712,2718,2724,2730,2736,2742,2749,2755,2761,2767,2774,
        2780,2786,2793,2799,2805,2812,2818,2825,2831,2838,2844,2851,2858,2864,2871,2878,2884,2891,2898,2905,2911,2918,2925,2932,2939,2946,2953,2960,2967,2974,2981,2988,
        2995,3003,3010,3017,3024,3032,3039,3046,3054,3061,3069,3076,3084,3091,3099,3107,3114,3122,3130,3137,3145,3153,3161,3169,3177,3185,3193,3201,3209,3217,3225,3234,
        3242,3250,3259,3267,3275,3284,3292,3301,3310,3318,3327,3336,3344,3353,3362,3371,3380,3389,3398,3407,3416,3426,3435,3444,3453,3463,3472,3482,3491,3501,3511,3520,
        3530,3540,3550,3560,3570,3580,3590,3600,3611,3621,3631,3642,3652,3663,3673,3684,3695,3706,3717,3727,3739,3750,3761,3772,3783,3795,3806,3818,3829,3841,3853,3865,
        3877,3889,3901,3913,3925,3938,3950,3963,3976,3988,4001,4014,4027,4040,4054,4067,4080,4094,4108,4121,4135,4149,4163,4178,4192,4206,4221,4236,4251,4266,4281,4296,
        4311,4327,4342,4358,4374,4390,4406,4423,4439,4456,4473,4490,4507,4525,4542,4560,4578,4596,4614,4633,4651,4670,4689,4709,4728,4748,4768,4788,4809,4830,4851,4872,
        4893,4915,4937,4959,4982,5005,5028,5052,5076,5100,5124,5149,5174,5200,5226,5253,5279,5307,5334,5362,5391,5420,5450,5480,5510,5542,5573,5606,5639,5672,5707,5742,
        5777,5814,5851,5889,5928,5968,6008,6050,6093,6137,6182,6228,6275,6324,6374,6426,6479,6534,6591,6650,6710,6773,6839,6906,6977,7051,7128,7208,7293,7381,7475,7574,
        7679,7791,7910,8038,8177,8328,8493,8675,8879,9110,9377,9692,10079,10576,11278,12477,23918,
    ];
}

pub struct OriginalOutputPan;

impl OriginalOutputPan {
    pub const COMPENSATION: [i16; 8] = [-600, -252, -58, -15, -4, -2, -1, 0];

    #[inline]
    pub fn far_side(abs_nibble: usize) -> f32 {
        let c = Self::COMPENSATION[abs_nibble.min(7)];
        (((-(c as f64) / 600.0).exp2() - 1.0).sqrt()) as f32
    }

    #[inline]
    pub fn nibble(pan: f32) -> i32 {
        (pan.clamp(-1.0, 1.0) * 7.0).round() as i32
    }

    #[inline]
    pub fn gains(pan: f32) -> (f32, f32) {
        Self::gains_nibble(Self::nibble(pan))
    }

    #[inline]
    pub fn gains_nibble(n: i32) -> (f32, f32) {
        let far = Self::far_side(n.unsigned_abs() as usize);
        if n < 0 {
            (1.0, far)
        } else if n > 0 {
            (far, 1.0)
        } else {
            (1.0, 1.0)
        }
    }

    #[inline]
    pub fn getter_mode(mode: &str) -> Option<i32> {
        match mode {
            "Fixed" => Some(0),
            "+MIDI" => Some(1),
            "Auto" => Some(2),
            "Reverse" => Some(3),
            _ => None,
        }
    }

    #[inline]
    pub const fn nibble_from_code(code: i32) -> i32 {
        if code == 8 {
            0
        } else if code < 8 {
            code
        } else {
            -(code - 8)
        }
    }

    pub fn getter_nibble(authored: i32, mode: i32, sample: i8, key: i8) -> i32 {
        let seed_byte = ((authored.clamp(-7, 7) * 16) as i8) as u8;
        let seed = seed_byte as i16;
        let long = OriginalAmpGetter::value(mode, seed, 0, sample, key);
        Self::nibble_from_code((long & 0xf) as i32)
    }

    #[inline]
    pub fn output_gain(db: f32) -> f32 {
        (db / 6.0).exp2()
    }

    #[inline]
    pub fn linear(route: u32) -> f64 {
        (NaturalFirmwareAmpParameters::fixed_gain(route) as f64 / 1200.0).exp2()
    }
}

pub struct OriginalChannelVolume;

impl OriginalChannelVolume {
    pub const TAPER: [i16; 128] = [
        -19200, -19200, -19200, -16001, -15000, -14000, -13001, -12000, -11000, -10001, -9667, -9334, -9000, -8667, -8334, -8000,
        -7834, -7667, -7500, -7334, -7167, -7001, -6834, -6667, -6500, -6334, -6167, -6000, -5934, -5867, -5801, -5734,
        -5667, -5600, -5534, -5467, -5400, -5334, -5267, -5201, -5134, -5067, -5000, -4934, -4867, -4800, -4734, -4667,
        -4601, -4534, -4467, -4400, -4334, -4267, -4200, -4134, -4067, -4001, -3934, -3867, -3800, -3734, -3667, -3600,
        -3534, -3467, -3401, -3334, -3267, -3200, -3134, -3067, -3000, -2934, -2867, -2801, -2734, -2667, -2600, -2534,
        -2467, -2400, -2334, -2267, -2201, -2134, -2067, -2000, -1945, -1890, -1834, -1778, -1723, -1667, -1612, -1556,
        -1500, -1445, -1389, -1334, -1278, -1223, -1167, -1111, -1056, -1001, -945, -889, -834, -778, -723, -667,
        -612, -556, -500, -445, -390, -334, -278, -223, -167, -112, -56, -28, -14, -6, 0, 0,
    ];

    pub const CONTROLLER_WORDS: [u16; 128] = [
        0, 258, 516, 774, 1032, 1290, 1548, 1806, 2064, 2322, 2580, 2838, 3096, 3354, 3612, 3870,
        4128, 4386, 4644, 4902, 5160, 5418, 5676, 5934, 6192, 6450, 6708, 6966, 7224, 7482, 7740, 7998,
        8256, 8514, 8772, 9030, 9288, 9546, 9804, 10062, 10320, 10578, 10836, 11094, 11352, 11610, 11868, 12126,
        12384, 12642, 12900, 13158, 13416, 13674, 13932, 14190, 14448, 14706, 14964, 15222, 15480, 15738, 15996, 16254,
        16513, 16771, 17029, 17287, 17545, 17803, 18061, 18319, 18577, 18835, 19093, 19351, 19609, 19867, 20125, 20383,
        20641, 20899, 21157, 21415, 21673, 21931, 22189, 22447, 22705, 22963, 23221, 23479, 23737, 23995, 24253, 24511,
        24769, 25027, 25285, 25543, 25801, 26059, 26317, 26575, 26833, 27091, 27349, 27607, 27865, 28123, 28381, 28639,
        28897, 29155, 29413, 29671, 29929, 30187, 30445, 30703, 30961, 31219, 31477, 31735, 31993, 32251, 32509, 32767,
    ];

    #[inline]
    pub fn midi_index(value: f32) -> usize {
        if value.is_nan() {
            return 127;
        }
        (value.clamp(0.0, 1.0) * 127.0).round() as usize
    }

    #[inline]
    pub fn taper_index(volume: f32, expression: f32) -> usize {
        let w7 = Self::CONTROLLER_WORDS[Self::midi_index(volume)] as u32;
        let w11 = Self::CONTROLLER_WORDS[Self::midi_index(expression)] as u32;
        (((w7 * w11) / 0x7fff) >> 8) as usize
    }

    #[inline]
    pub fn word(volume: f32, expression: f32) -> i16 {
        Self::TAPER[Self::taper_index(volume, expression)]
    }

    #[inline]
    pub fn linear(volume: f32, expression: f32) -> f64 {
        (Self::word(volume, expression) as f64 / 1200.0).exp2()
    }

    #[inline]
    pub const fn voice82(existing: i16, d0: i16) -> i16 {
        let sum = (existing as i32) + (d0 as i32);
        if sum < -32768 {
            -32767
        } else if sum > 32767 {
            32767
        } else {
            sum as i16
        }
    }
}

pub struct OriginalMixerGainModel;

impl OriginalMixerGainModel {
    pub const GAINS: [f32; 11] = [
        0.0, 1.0 / 16.0, 1.0 / 16.0, 3.0 / 32.0, 1.0 / 8.0, 11.0 / 64.0,
        1.0 / 4.0, 21.0 / 64.0, 1.0 / 2.0, 21.0 / 32.0, 1.0,
    ];

    #[inline]
    pub fn gain(ordinal: i32) -> f32 {
        Self::GAINS[ordinal.clamp(0, 10) as usize]
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VoiceSelectionInputs {
    pub amplitude_level: i32,
    pub terminal_gain: i16,
    pub flags18: u8,
    pub release_velocity_word: u16,
    pub key: u8,
    pub channel_key_boundary: u8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OriginalVoiceSelectionWord {
    raw_value: u32,
}

impl Default for OriginalVoiceSelectionWord {
    fn default() -> Self {
        Self::new(Self::FREE)
    }
}

impl OriginalVoiceSelectionWord {
    pub const FREE: u32 = 0;
    pub const RESERVATION: u32 = 0xFFFF_FF01;
    pub const ALLOCATOR_CEILING: u32 = 0xFFFF_FF00;

    pub const fn new(raw_value: u32) -> Self {
        Self { raw_value }
    }

    pub const fn raw_value(&self) -> u32 {
        self.raw_value
    }

    #[inline]
    pub const fn channel_d2(controller_word: i16) -> i16 {
        let centered = if controller_word >= 0 {
            controller_word.wrapping_sub(0x4000)
        } else {
            controller_word.wrapping_add(0x4000)
        };
        centered.wrapping_mul(2)
    }

    pub fn voice82(source_offset: usize, flags_1a: u8, channel_word: impl Fn(usize) -> i16) -> i16 {
        let source_word = channel_word(source_offset);
        let mut magnitude = if source_word < 0 { !source_word } else { source_word };
        if (flags_1a & 0x10) != 0 {
            magnitude ^= 0x7FFF;
        }
        let index = ((magnitude as i32) * 4000) >> 16;
        let curve = OriginalTerminalAmpParameters::attenuation(index - 1000);
        let (partial, overflow) = source_word.overflowing_sub(curve);
        if overflow {
            0x8001u16 as i16
        } else {
            partial
        }
    }

    pub fn reserve(&mut self) {
        self.raw_value = Self::RESERVATION;
    }

    pub fn release_to_free_pool(&mut self) {
        self.raw_value = Self::FREE;
    }

    pub fn update(&mut self, inputs: VoiceSelectionInputs) {
        let amplitude_byte = ((inputs.amplitude_level as u32) >> 24) as u8;
        let terminal_byte = ((inputs.terminal_gain as u16) >> 8) as u8;
        let mut middle = amplitude_byte.wrapping_add(terminal_byte).wrapping_add(0x7F);
        if inputs.key <= inputs.channel_key_boundary {
            middle = middle.wrapping_add(8);
        }
        let counter = (self.raw_value as u16).wrapping_sub(1);
        let mut leading = inputs.flags18.rotate_right(1);
        if (leading & 0x80) != 0 && inputs.release_velocity_word != 0 {
            leading = (leading & 0x7F) | 1;
        }
        self.raw_value = ((leading as u32) << 24) | ((middle as u32) << 16) | (counter as u32);
    }

    pub fn selected_index(count: usize, is_free: impl Fn(usize) -> bool, word: impl Fn(usize) -> u32) -> Option<usize> {
        let mut selected = None;
        let mut minimum = Self::ALLOCATOR_CEILING;
        for index in 0..count {
            if is_free(index) {
                return Some(index);
            }
            let value = word(index);
            if value <= minimum {
                minimum = value;
                selected = Some(index);
            }
        }
        selected
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct StereoFrame {
    pub left: f32,
    pub right: f32,
}

impl StereoFrame {
    pub const ZERO: Self = Self { left: 0.0, right: 0.0 };
    pub const fn new(left: f32, right: f32) -> Self {
        Self { left, right }
    }
}

#[derive(Debug, Clone, Copy)]
struct DacCouplingChannel {
    k: f64,
    previous_input: f64,
    previous_output: f64,
}

impl DacCouplingChannel {
    fn new() -> Self {
        Self {
            k: 2.0 * 44_100.0 * OriginalDacOutputCoupling::TIME_CONSTANT,
            previous_input: 0.0,
            previous_output: 0.0,
        }
    }

    #[inline]
    fn process(&mut self, input: f32) -> f32 {
        if !input.is_finite() {
            self.previous_input = 0.0;
            self.previous_output = 0.0;
            return 0.0;
        }
        let x = input as f64;
        let y = (self.k * (x - self.previous_input) + (self.k - 1.0) * self.previous_output)
            / (self.k + 1.0);
        if !y.is_finite() {
            self.previous_input = 0.0;
            self.previous_output = 0.0;
            return 0.0;
        }
        self.previous_input = x;
        self.previous_output = y;
        y as f32
    }

    fn reset(&mut self) {
        self.previous_input = 0.0;
        self.previous_output = 0.0;
    }
}

#[derive(Debug, Clone, Copy)]
pub struct OriginalDacOutputCoupling {
    left: DacCouplingChannel,
    right: DacCouplingChannel,
}

impl Default for OriginalDacOutputCoupling {
    fn default() -> Self {
        Self::new()
    }
}

impl OriginalDacOutputCoupling {
    pub const TIME_CONSTANT: f64 = (3320.0 + 3320.0) * 10e-6;

    pub fn new() -> Self {
        Self {
            left: DacCouplingChannel::new(),
            right: DacCouplingChannel::new(),
        }
    }

    #[inline]
    pub fn process(&mut self, input: StereoFrame) -> StereoFrame {
        StereoFrame::new(self.left.process(input.left), self.right.process(input.right))
    }

    pub fn reset(&mut self) {
        self.left.reset();
        self.right.reset();
    }
}
