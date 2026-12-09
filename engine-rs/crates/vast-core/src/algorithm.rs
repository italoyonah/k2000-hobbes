//! All 31 Kurzweil K2000 VAST algorithm topologies (`Algorithm.swift`).

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SlotInput {
    Source,
    Page(usize),
    Mix(usize, usize),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AlgorithmNode {
    pub page: usize,
    pub input: SlotInput,
    pub bypass: Option<SlotInput>,
}

impl AlgorithmNode {
    pub const fn single(page: usize, input: SlotInput) -> Self {
        Self { page, input, bypass: None }
    }
    pub const fn dual(page: usize, input: SlotInput, bypass: SlotInput) -> Self {
        Self { page, input, bypass: Some(bypass) }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AlgorithmDef {
    pub number: usize,
    pub routing: &'static str,
    pub nodes: [AlgorithmNode; 4],
    pub stereo: bool,
}

#[inline]
pub const fn resolved_vast_algorithm_number(authored_number: i32) -> usize {
    if authored_number >= 1 && authored_number <= 31 {
        authored_number as usize
    } else {
        1
    }
}

#[inline]
pub const fn resolved_vast_algorithm(authored_number: i32) -> &'static AlgorithmDef {
    &VAST_ALGORITHMS[resolved_vast_algorithm_number(authored_number) - 1]
}

use AlgorithmNode as N;
use SlotInput::{Page, Source};

pub const VAST_ALGORITHMS: [AlgorithmDef; 31] = [
    // 1
    AlgorithmDef {
        number: 1,
        routing: "Pitch -> F1(3-block) -> Amp",
        nodes: [N::single(1, Source), N::single(2, Page(1)), N::single(3, Page(2)), N::single(4, Page(3))],
        stereo: false,
    },
    // 2
    AlgorithmDef {
        number: 2,
        routing: "Pitch -> F1(2-block) -> Pan -> Amp",
        nodes: [N::single(1, Source), N::single(2, Page(1)), N::single(3, Page(2)), N::single(4, Page(3))],
        stereo: true,
    },
    // 3
    AlgorithmDef {
        number: 3,
        routing: "Pitch -> F1(2-block) -> F3(2-block stereo)",
        nodes: [N::single(1, Source), N::single(2, Page(1)), N::dual(3, Page(2), Source), N::single(4, Page(3))],
        stereo: true,
    },
    // 4
    AlgorithmDef {
        number: 4,
        routing: "Pitch -> F1(2-block) -> F3 -> Amp",
        nodes: [N::single(1, Source), N::single(2, Page(1)), N::single(3, Page(2)), N::single(4, Page(3))],
        stereo: false,
    },
    // 5
    AlgorithmDef {
        number: 5,
        routing: "Pitch -> F1(2-block) -> F3 -> Amp",
        nodes: [N::single(1, Source), N::single(2, Page(1)), N::single(3, Page(2)), N::single(4, Page(3))],
        stereo: false,
    },
    // 6
    AlgorithmDef {
        number: 6,
        routing: "Pitch -> F1(2-block) -> F3 -> F4(source bypass)",
        nodes: [N::single(1, Source), N::single(2, Page(1)), N::single(3, Page(2)), N::dual(4, Page(3), Source)],
        stereo: false,
    },
    // 7
    AlgorithmDef {
        number: 7,
        routing: "Pitch -> F1(2-block) || F3 -> F4",
        nodes: [N::single(1, Source), N::single(2, Page(1)), N::single(3, Source), N::dual(4, Page(2), Page(3))],
        stereo: false,
    },
    // 8
    AlgorithmDef {
        number: 8,
        routing: "Pitch -> F1 -> F2 -> F3 -> Amp",
        nodes: [N::single(1, Source), N::single(2, Page(1)), N::single(3, Page(2)), N::single(4, Page(3))],
        stereo: false,
    },
    // 9
    AlgorithmDef {
        number: 9,
        routing: "Pitch -> F1 -> F2 -> F3 -> Amp",
        nodes: [N::single(1, Source), N::single(2, Page(1)), N::single(3, Page(2)), N::single(4, Page(3))],
        stereo: false,
    },
    // 10
    AlgorithmDef {
        number: 10,
        routing: "Pitch -> F1 || F2 -> F3(F1) -> F4(F3+F2)",
        nodes: [N::single(1, Source), N::single(2, Source), N::single(3, Page(1)), N::dual(4, Page(3), Page(2))],
        stereo: false,
    },
    // 11
    AlgorithmDef {
        number: 11,
        routing: "Pitch -> F1 -> F2 || F3 -> F4",
        nodes: [N::single(1, Source), N::single(2, Page(1)), N::single(3, Page(1)), N::dual(4, Page(3), Page(2))],
        stereo: false,
    },
    // 12
    AlgorithmDef {
        number: 12,
        routing: "Pitch -> F1 -> F2 -> F3 -> F4(F1 bypass)",
        nodes: [N::single(1, Source), N::single(2, Page(1)), N::single(3, Page(2)), N::dual(4, Page(3), Page(1))],
        stereo: false,
    },
    // 13
    AlgorithmDef {
        number: 13,
        routing: "Pitch -> F1 -> F2 -> Pan -> Amp",
        nodes: [N::single(1, Source), N::single(2, Page(1)), N::single(3, Page(2)), N::single(4, Page(3))],
        stereo: true,
    },
    // 14
    AlgorithmDef {
        number: 14,
        routing: "Pitch -> F1 || F2 -> F3(2-block stereo)",
        nodes: [N::single(1, Source), N::single(2, Source), N::dual(3, Page(1), Page(2)), N::single(4, Page(3))],
        stereo: true,
    },
    // 15
    AlgorithmDef {
        number: 15,
        routing: "Pitch -> F1 -> (F2 || F1) -> F3(2-block stereo)",
        nodes: [N::single(1, Source), N::single(2, Page(1)), N::dual(3, Page(2), Page(1)), N::single(4, Page(3))],
        stereo: true,
    },
    // 16
    AlgorithmDef {
        number: 16,
        routing: "Pitch -> F1 -> F2(2-block EQ) -> Amp",
        nodes: [N::single(1, Source), N::single(2, Page(1)), N::single(3, Page(2)), N::single(4, Page(3))],
        stereo: false,
    },
    // 17
    AlgorithmDef {
        number: 17,
        routing: "Pitch -> F1 -> F2(2-block ShapeMod) -> Amp",
        nodes: [N::single(1, Source), N::single(2, Page(1)), N::single(3, Page(2)), N::single(4, Page(3))],
        stereo: false,
    },
    // 18
    AlgorithmDef {
        number: 18,
        routing: "Pitch -> F1 -> F2(2-block ShapeMod, bypass) -> Amp",
        nodes: [N::single(1, Source), N::dual(2, Page(1), Source), N::single(3, Page(2)), N::single(4, Page(3))],
        stereo: false,
    },
    // 19
    AlgorithmDef {
        number: 19,
        routing: "Pitch -> F1(LOPAS2) -> F2(2-block ShapeMod) -> Amp",
        nodes: [N::single(1, Source), N::single(2, Page(1)), N::single(3, Page(2)), N::single(4, Page(3))],
        stereo: false,
    },
    // 20
    AlgorithmDef {
        number: 20,
        routing: "Pitch -> F1 -> F2(combine) -> F3 -> Amp",
        nodes: [N::single(1, Source), N::dual(2, Page(1), Source), N::single(3, Page(2)), N::single(4, Page(3))],
        stereo: false,
    },
    // 21
    AlgorithmDef {
        number: 21,
        routing: "Pitch -> F1 -> F2(combine) -> F3 -> Amp",
        nodes: [N::single(1, Source), N::dual(2, Page(1), Source), N::single(3, Page(2)), N::single(4, Page(3))],
        stereo: false,
    },
    // 22
    AlgorithmDef {
        number: 22,
        routing: "Pitch -> F1; F2(F1+source) || F3(F1) -> F4",
        nodes: [N::single(1, Source), N::dual(2, Page(1), Source), N::single(3, Page(1)), N::dual(4, Page(3), Page(2))],
        stereo: false,
    },
    // 23
    AlgorithmDef {
        number: 23,
        routing: "Pitch -> F1 -> F2(combine) -> F3 -> F4",
        nodes: [N::single(1, Source), N::dual(2, Page(1), Source), N::single(3, Page(2)), N::dual(4, Page(3), Page(2))],
        stereo: false,
    },
    // 24
    AlgorithmDef {
        number: 24,
        routing: "Pitch -> F1 -> F2(combine) -> Pan -> Amp",
        nodes: [N::single(1, Source), N::dual(2, Page(1), Source), N::single(3, Page(2)), N::single(4, Page(3))],
        stereo: true,
    },
    // 25
    AlgorithmDef {
        number: 25,
        routing: "Pitch -> F1 -> F2(combine) -> F3(2-block stereo)",
        nodes: [N::single(1, Source), N::dual(2, Page(1), Source), N::dual(3, Page(1), Page(2)), N::single(4, Page(3))],
        stereo: true,
    },
    // 26
    AlgorithmDef {
        number: 26,
        routing: "SYNC M -> SYNC S -> Pan -> Amp",
        nodes: [N::single(1, Source), N::single(2, Page(1)), N::single(3, Page(2)), N::single(4, Page(3))],
        stereo: true,
    },
    // 27
    AlgorithmDef {
        number: 27,
        routing: "SYNC M -> SYNC S -> F3 -> Amp",
        nodes: [N::single(1, Source), N::single(2, Page(1)), N::single(3, Page(2)), N::single(4, Page(3))],
        stereo: false,
    },
    // 28
    AlgorithmDef {
        number: 28,
        routing: "SYNC M -> SYNC S -> F3 -> Amp",
        nodes: [N::single(1, Source), N::single(2, Page(1)), N::single(3, Page(2)), N::single(4, Page(3))],
        stereo: false,
    },
    // 29
    AlgorithmDef {
        number: 29,
        routing: "SYNC M -> (SYNC S || F3) -> F4",
        nodes: [N::single(1, Source), N::single(2, Page(1)), N::single(3, Page(1)), N::dual(4, Page(2), Page(3))],
        stereo: false,
    },
    // 30
    AlgorithmDef {
        number: 30,
        routing: "SYNC M -> SYNC S -> F3 -> F4(SYNC M bypass)",
        nodes: [N::single(1, Source), N::single(2, Page(1)), N::single(3, Page(2)), N::dual(4, Page(3), Page(1))],
        stereo: false,
    },
    // 31
    AlgorithmDef {
        number: 31,
        routing: "SYNC M -> SYNC S -> F3(2-block stereo)",
        nodes: [N::single(1, Source), N::single(2, Page(1)), N::dual(3, Page(2), Page(1)), N::single(4, Page(3))],
        stereo: true,
    },
];
