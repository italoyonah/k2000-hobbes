//! Fixed-point K2000 Hobbes sample-domain DSP blocks and per-voice command-frame adapters.

pub mod balance;
pub mod dist_wrap;
pub mod four_pole;
pub mod gain_mix;
pub mod lp_shapemod69;
pub mod oscillators;
pub mod owner64_74;
pub mod pwm22;
pub mod shaper19;

pub use balance::*;
pub use dist_wrap::*;
pub use four_pole::*;
pub use gain_mix::*;
pub use lp_shapemod69::*;
pub use oscillators::*;
pub use owner64_74::*;
pub use pwm22::*;
pub use shaper19::*;

/// Pre-build all static Q1.23 DSP lookup tables (call once at engine init, never on audio thread).
pub fn prepare_all_tables() {
    shaper19::HobbesShaper19::prepare();
    dist_wrap::HobbesDistWrap::prepare();
    oscillators::HobbesOscillatorBlock::prepare();
    let _ = crate::owner_tables::OriginalOwnerCommandTables::shared();
    let _ = crate::owner_tables::HobbesFourPoleProjection::shared();
}
