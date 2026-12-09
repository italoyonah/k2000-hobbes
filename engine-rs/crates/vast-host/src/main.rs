//! Cross-platform native Kurzweil K2000 VAST host (`vast-host`).
//!
//! Modes:
//! - `--render-vast-plan <plan.json> [--out <out.wav>] [--metrics-out <m.json>] [--solo 0,1] [--bundle-dir <dir>]`
//! - `--instrument-bridge [--bundle-dir <dir>]`
//! - `--check-plan <plan.json>`

mod bridge;
mod bundle;
mod render;

use std::collections::BTreeSet;
use std::env;
use std::fs;
use std::path::Path;
use std::process;

use vast_core::plan::VastPlan;

use crate::bundle::BundleStore;

fn arg_value(args: &[String], flag: &str) -> Result<Option<String>, String> {
    if let Some(pos) = args.iter().position(|a| a == flag) {
        let Some(val) = args.get(pos + 1) else {
            return Err(format!("Missing value for {flag}"));
        };
        if val.starts_with("--") {
            return Err(format!("Missing value for {flag}"));
        }
        return Ok(Some(val.clone()));
    }
    Ok(None)
}

fn run() -> Result<(), String> {
    let args: Vec<String> = env::args().collect();

    if let Some(path) = arg_value(&args, "--check-plan")? {
        let text = fs::read_to_string(&path).map_err(|e| format!("read {path}: {e}"))?;
        let plan: VastPlan =
            serde_json::from_str(&text).map_err(|e| format!("invalid vast-plan-v1: {e}"))?;
        plan.validate().map_err(|e| format!("validation failed: {e}"))?;
        println!(
            "vast-host: valid {} ({} channels, {} events, {:.1} BPM)",
            plan.format,
            plan.channels.len(),
            plan.events.len(),
            plan.bpm.unwrap_or(120.0)
        );
        return Ok(());
    }

    let explicit_bundle = arg_value(&args, "--bundle-dir")?;

    if let Some(plan_path) = arg_value(&args, "--render-vast-plan")? {
        let out_path = arg_value(&args, "--out")?;
        let metrics_out = arg_value(&args, "--metrics-out")?;
        let solo_raw = arg_value(&args, "--solo")?;
        let solo_set: Option<BTreeSet<u8>> = if let Some(raw) = solo_raw {
            let mut set = BTreeSet::new();
            for part in raw.split(',') {
                let ch: u8 = part
                    .trim()
                    .parse()
                    .map_err(|_| format!("Invalid --solo channel: {part}"))?;
                if ch >= 16 {
                    return Err(format!("Invalid --solo channel: {ch}"));
                }
                set.insert(ch);
            }
            if set.is_empty() {
                return Err("Empty --solo channel list".to_string());
            }
            Some(set)
        } else {
            None
        };

        let text = fs::read_to_string(&plan_path).map_err(|e| format!("read {plan_path}: {e}"))?;
        let plan: VastPlan =
            serde_json::from_str(&text).map_err(|e| format!("parse {plan_path}: {e}"))?;
        let bundle_dir = BundleStore::discover_bundle_dir(explicit_bundle.as_deref())?;
        // Only build full index lazily if any patch selector isn't explicit <bank>:<rec>
        let needs_name_index = plan
            .channels
            .iter()
            .any(|c| !c.patch.contains(':'));
        let mut bundle = BundleStore::load(&bundle_dir, needs_name_index)?;
        let metrics = render::render_vast_plan(
            &mut bundle,
            &plan,
            out_path.as_deref().map(Path::new),
            solo_set.as_ref(),
        )?;
        let json = serde_json::to_string(&metrics).map_err(|e| e.to_string())?;
        if let Some(mpath) = metrics_out {
            fs::write(&mpath, format!("{json}\n")).map_err(|e| format!("write {mpath}: {e}"))?;
        }
        println!("{json}");
        return Ok(());
    }

    if args.iter().any(|a| a == "--instrument-bridge") {
        let bundle_dir = BundleStore::discover_bundle_dir(explicit_bundle.as_deref())?;
        let bundle = BundleStore::load(&bundle_dir, true)?;
        return bridge::run_instrument_bridge(bundle);
    }

    println!(
        "vast-host ready (K2000 VAST Rust engine; owner_tables={} bytes). Use --render-vast-plan or --instrument-bridge.",
        krz_format::ORIGINAL_OWNER_COMMAND_TABLES.len()
    );
    Ok(())
}

fn main() {
    if let Err(err) = run() {
        eprintln!("{err}");
        process::exit(1);
    }
}
