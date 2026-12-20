mod ab;
mod codec;
mod profile;

use std::path::PathBuf;
use std::process::ExitCode;

use optir_core::{ClarabelSolver, OptimizationSolver};

use crate::ab::{collect_json_files, run_ab_comparison};
use crate::codec::{load_snapshot_file, outcome_to_json};
use crate::profile::{apply_constraint_overrides, load_profile_file, LoadedProfile};

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() {
        print_usage();
        return ExitCode::from(2);
    }

    match args[0].as_str() {
        "replay" => match run_replay(&args[1..]) {
            Ok(()) => ExitCode::SUCCESS,
            Err(msg) => {
                eprintln!("error: {msg}");
                ExitCode::from(1)
            }
        },
        "ab" => match run_ab(&args[1..]) {
            Ok(()) => ExitCode::SUCCESS,
            Err(msg) => {
                eprintln!("error: {msg}");
                ExitCode::from(1)
            }
        },
        "-h" | "--help" => {
            print_usage();
            ExitCode::SUCCESS
        }
        other => {
            eprintln!("unknown subcommand: {other}");
            print_usage();
            ExitCode::from(2)
        }
    }
}

fn run_replay(args: &[String]) -> Result<(), String> {
    let mut snapshot_path: Option<PathBuf> = None;
    let mut config_path: Option<PathBuf> = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--config" => {
                i += 1;
                let p = args.get(i).ok_or("--config requires a file path")?;
                config_path = Some(PathBuf::from(p));
            }
            arg if arg.starts_with('-') => {
                return Err(format!("unknown option for replay: {arg}"));
            }
            arg => {
                if snapshot_path.is_some() {
                    return Err("replay takes exactly one snapshot file".to_string());
                }
                snapshot_path = Some(PathBuf::from(arg));
            }
        }
        i += 1;
    }

    let snap_path = snapshot_path.ok_or("replay requires <snapshot.json>")?;
    let raw_snapshot = load_snapshot_file(&snap_path)?;
    let profile = match config_path {
        Some(p) => load_profile_file(&p)?,
        None => LoadedProfile::default_empty(),
    };
    let snapshot = apply_constraint_overrides(&raw_snapshot, &profile.constraints);

    let solver = ClarabelSolver;
    let outcome = solver.solve(&snapshot, &profile.config);
    let json =
        serde_json::to_string_pretty(&outcome_to_json(&outcome, profile.profile_hash.as_deref()))
            .map_err(|e| format!("failed to serialize outcome: {e}"))?;
    println!("{json}");
    Ok(())
}

fn run_ab(args: &[String]) -> Result<(), String> {
    let mut corpus_path: Option<PathBuf> = None;
    let mut baseline_path: Option<PathBuf> = None;
    let mut candidate_path: Option<PathBuf> = None;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--baseline" => {
                i += 1;
                let p = args.get(i).ok_or("--baseline requires a file path")?;
                baseline_path = Some(PathBuf::from(p));
            }
            "--candidate" => {
                i += 1;
                let p = args.get(i).ok_or("--candidate requires a file path")?;
                candidate_path = Some(PathBuf::from(p));
            }
            arg if arg.starts_with('-') => {
                return Err(format!("unknown option for ab: {arg}"));
            }
            arg => {
                if corpus_path.is_some() {
                    return Err("ab takes a single corpus path".to_string());
                }
                corpus_path = Some(PathBuf::from(arg));
            }
        }
        i += 1;
    }

    let corpus = corpus_path.ok_or("ab requires <corpus_dir_or_file>")?;
    let files = collect_json_files(&corpus)?;
    if files.is_empty() {
        return Err(format!(
            "no .json snapshot files found under {}",
            corpus.display()
        ));
    }

    let mut snapshots = Vec::with_capacity(files.len());
    for f in files {
        snapshots.push(load_snapshot_file(&f)?);
    }

    let baseline = match baseline_path {
        Some(p) => load_profile_file(&p)?,
        None => LoadedProfile::default_empty(),
    };
    let candidate = match candidate_path {
        Some(p) => load_profile_file(&p)?,
        None => LoadedProfile::default_empty(),
    };

    let solver = ClarabelSolver;
    let report = run_ab_comparison(&solver, &snapshots, &baseline, &candidate);
    let json = serde_json::to_string_pretty(&report)
        .map_err(|e| format!("failed to serialize A/B report: {e}"))?;
    println!("{json}");
    Ok(())
}

fn print_usage() {
    eprintln!(
        "Usage:\n  optir-cli replay <snapshot.json> [--config <config.json|profile.toml>]\n  optir-cli ab <corpus_dir> [--baseline <a.json|a.toml>] [--candidate <b.json|b.toml>]"
    );
}
