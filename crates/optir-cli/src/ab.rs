use std::path::Path;

use optir_core::{OptimizationSnapshot, OptimizationSolver, SolveOutcome, SolveStatus};
use serde::Serialize;

use crate::profile::{apply_constraint_overrides, LoadedProfile};

#[derive(Debug, Serialize)]
pub struct AbReport {
    pub total_snapshots: usize,
    pub baseline_config_hash: String,
    pub candidate_config_hash: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub baseline_profile_hash: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub candidate_profile_hash: Option<String>,
    pub baseline_fallback_rate: f64,
    pub candidate_fallback_rate: f64,
    pub baseline_p95_ms: f64,
    pub baseline_p99_ms: f64,
    pub candidate_p95_ms: f64,
    pub candidate_p99_ms: f64,
    pub regressions: Vec<RegressionCase>,
    pub cases: Vec<CaseDelta>,
}

#[derive(Debug, Serialize)]
pub struct RegressionCase {
    pub snapshot_id: String,
    pub reasons: Vec<String>,
}

#[derive(Debug, Serialize)]
pub struct CaseDelta {
    pub snapshot_id: String,
    pub baseline_status: &'static str,
    pub candidate_status: &'static str,
    pub delta_objective: Option<f64>,
    pub delta_total_slack: f64,
    pub delta_chatter_l2: f64,
    pub delta_iterations: i64,
    pub baseline_ms: f64,
    pub candidate_ms: f64,
}

pub fn run_ab_comparison(
    solver: &dyn OptimizationSolver,
    snapshots: &[OptimizationSnapshot],
    baseline: &LoadedProfile,
    candidate: &LoadedProfile,
) -> AbReport {
    let mut base_times = Vec::with_capacity(snapshots.len());
    let mut cand_times = Vec::with_capacity(snapshots.len());
    let mut base_fallbacks = 0_usize;
    let mut cand_fallbacks = 0_usize;
    let mut regressions = Vec::new();
    let mut cases = Vec::with_capacity(snapshots.len());

    for snap in snapshots {
        let snap_a = apply_constraint_overrides(snap, &baseline.constraints);
        let snap_b = apply_constraint_overrides(snap, &candidate.constraints);
        let out_a = solver.solve(&snap_a, &baseline.config);
        let out_b = solver.solve(&snap_b, &candidate.config);

        base_times.push(out_a.solve_time_ms);
        cand_times.push(out_b.solve_time_ms);
        if out_a.status == SolveStatus::Fallback {
            base_fallbacks += 1;
        }
        if out_b.status == SolveStatus::Fallback {
            cand_fallbacks += 1;
        }

        let slack_a = total_slack(&out_a);
        let slack_b = total_slack(&out_b);
        let chatter_a = chatter_l2(&snap_a, &out_a);
        let chatter_b = chatter_l2(&snap_b, &out_b);

        let obj_a = total_objective(&out_a);
        let obj_b = total_objective(&out_b);
        let delta_objective = match (obj_a, obj_b) {
            (Some(a), Some(b)) => Some(b - a),
            _ => None,
        };

        let mut reasons = Vec::new();
        if out_a.status == SolveStatus::Optimal && out_b.status == SolveStatus::Fallback {
            reasons.push(format!("NEW_FALLBACK({:?})", out_b.reason_code));
        }
        if slack_b > slack_a + 1e-6 {
            reasons.push(format!("SLACK_INCREASED({slack_a:.4}->{slack_b:.4})"));
        }
        if out_a.status == SolveStatus::Optimal
            && out_b.status == SolveStatus::Optimal
            && chatter_b > chatter_a + 1e-4
        {
            reasons.push(format!("CHATTER_INCREASED({chatter_a:.4}->{chatter_b:.4})"));
        }

        if !reasons.is_empty() {
            regressions.push(RegressionCase {
                snapshot_id: snap.snapshot_id.clone(),
                reasons,
            });
        }

        cases.push(CaseDelta {
            snapshot_id: snap.snapshot_id.clone(),
            baseline_status: status_str(out_a.status),
            candidate_status: status_str(out_b.status),
            delta_objective,
            delta_total_slack: slack_b - slack_a,
            delta_chatter_l2: chatter_b - chatter_a,
            delta_iterations: i64::from(out_b.iterations) - i64::from(out_a.iterations),
            baseline_ms: out_a.solve_time_ms,
            candidate_ms: out_b.solve_time_ms,
        });
    }

    let denom = snapshots.len().max(1) as f64;
    AbReport {
        total_snapshots: snapshots.len(),
        baseline_config_hash: baseline.config.canonical_hash(),
        candidate_config_hash: candidate.config.canonical_hash(),
        baseline_profile_hash: baseline.profile_hash.clone(),
        candidate_profile_hash: candidate.profile_hash.clone(),
        baseline_fallback_rate: base_fallbacks as f64 / denom,
        candidate_fallback_rate: cand_fallbacks as f64 / denom,
        baseline_p95_ms: percentile(&mut base_times.clone(), 0.95),
        baseline_p99_ms: percentile(&mut base_times, 0.99),
        candidate_p95_ms: percentile(&mut cand_times.clone(), 0.95),
        candidate_p99_ms: percentile(&mut cand_times, 0.99),
        regressions,
        cases,
    }
}

pub fn collect_json_files(path: &Path) -> Result<Vec<std::path::PathBuf>, String> {
    let mut files = Vec::new();
    collect_recursive(path, &mut files)?;
    files.sort();
    Ok(files)
}

fn collect_recursive(path: &Path, out: &mut Vec<std::path::PathBuf>) -> Result<(), String> {
    if path.is_file() {
        if path.extension().and_then(|s| s.to_str()) == Some("json") {
            out.push(path.to_path_buf());
        }
        return Ok(());
    }
    let entries = std::fs::read_dir(path)
        .map_err(|e| format!("failed to read directory {}: {e}", path.display()))?;
    for entry in entries {
        let entry = entry.map_err(|e| format!("directory entry error: {e}"))?;
        let p = entry.path();
        if p.is_dir() {
            collect_recursive(&p, out)?;
        } else if p.extension().and_then(|s| s.to_str()) == Some("json") {
            out.push(p);
        }
    }
    Ok(())
}

fn total_slack(out: &SolveOutcome) -> f64 {
    out.slacks.values().map(|s| s.upper + s.lower).sum()
}

fn chatter_l2(snap: &OptimizationSnapshot, out: &SolveOutcome) -> f64 {
    if out.status != SolveStatus::Optimal {
        return 0.0;
    }
    snap.variables
        .iter()
        .map(|v| {
            let val = out.values.get(&v.id).copied().unwrap_or(v.x_ref);
            let d = val - v.x_ref;
            d * d
        })
        .sum::<f64>()
        .sqrt()
}

fn total_objective(out: &SolveOutcome) -> Option<f64> {
    if out.objective_by_stage.is_empty() {
        None
    } else {
        Some(out.objective_by_stage.iter().map(|s| s.objective).sum())
    }
}

fn status_str(status: SolveStatus) -> &'static str {
    match status {
        SolveStatus::Optimal => "OPTIMAL",
        SolveStatus::Fallback => "FALLBACK",
    }
}

fn percentile(vals: &mut [f64], p: f64) -> f64 {
    if vals.is_empty() {
        return 0.0;
    }
    vals.sort_by(|a, b| a.total_cmp(b));
    let idx = ((vals.len() - 1) as f64 * p).round() as usize;
    vals[idx.min(vals.len() - 1)]
}
