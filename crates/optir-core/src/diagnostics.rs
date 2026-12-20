use std::collections::BTreeSet;

use crate::config::SolveConfig;
use crate::ir::{DiagnosticWarning, DiagnosticsReport, OptimizationSnapshot, ReasonCode};

pub const SUPPORTED_SCHEMA_VERSION: &str = "0.1";

#[derive(Debug, Clone)]
pub struct DiagnosticFailure {
    pub reason_code: ReasonCode,
    pub message: String,
    pub report: DiagnosticsReport,
}

/// Computes effective variable bounds `[lower, upper]` combining `ramp_limits` if configured.
pub fn effective_var_bounds(
    var_id: &str,
    change_group: Option<&str>,
    lower: f64,
    upper: f64,
    x_ref: f64,
    config: &SolveConfig,
) -> (f64, f64) {
    let ramp = config
        .ramp_limits
        .get(var_id)
        .copied()
        .or_else(|| change_group.and_then(|g| config.ramp_limits.get(g).copied()));
    match ramp {
        Some(r) => (lower.max(x_ref - r), upper.min(x_ref + r)),
        None => (lower, upper),
    }
}

/// Performs pre-solve structural, finiteness, bounds, and scaling diagnostics (F-03 / N-05).
pub fn diagnose_snapshot(
    snapshot: &OptimizationSnapshot,
    config: &SolveConfig,
) -> Result<DiagnosticsReport, DiagnosticFailure> {
    let mut report = DiagnosticsReport::default();

    if snapshot.schema_version != SUPPORTED_SCHEMA_VERSION {
        return Err(DiagnosticFailure {
            reason_code: ReasonCode::UnsupportedSchema,
            message: format!(
                "unsupported schema_version {:?}; expected {:?}",
                snapshot.schema_version, SUPPORTED_SCHEMA_VERSION
            ),
            report,
        });
    }

    if snapshot.variables.is_empty() {
        return Err(DiagnosticFailure {
            reason_code: ReasonCode::InvalidInput,
            message: "snapshot must contain at least one variable".to_string(),
            report,
        });
    }

    // Validate config numeric parameters.
    for (name, val) in [
        ("default_change_penalty", config.default_change_penalty),
        ("default_slack_weight", config.default_slack_weight),
        ("slack_quad_weight", config.slack_quad_weight),
        ("stage_abs_tol", config.stage_abs_tol),
        ("stage_rel_tol", config.stage_rel_tol),
        ("tol_gap_abs", config.tol_gap_abs),
        ("tol_gap_rel", config.tol_gap_rel),
        ("tol_feas", config.tol_feas),
        (
            "min_linear_cost_for_ratio",
            config.min_linear_cost_for_ratio,
        ),
    ] {
        if !val.is_finite() || val < 0.0 {
            return Err(DiagnosticFailure {
                reason_code: ReasonCode::InvalidInput,
                message: format!("invalid config parameter {name}: {val}"),
                report,
            });
        }
    }
    for (group, &w) in &config.group_weights {
        if !w.is_finite() {
            return Err(DiagnosticFailure {
                reason_code: ReasonCode::InvalidInput,
                message: format!("non-finite weight for group {group:?}"),
                report,
            });
        }
    }
    for (key, &ramp) in &config.ramp_limits {
        if !ramp.is_finite() || ramp < 0.0 {
            return Err(DiagnosticFailure {
                reason_code: ReasonCode::InvalidInput,
                message: format!("invalid ramp limit for {key:?}: {ramp}"),
                report,
            });
        }
    }

    let mut var_ids = BTreeSet::new();
    let mut nonzero_weights: Vec<f64> = Vec::new();
    let mut nonzero_coeffs: Vec<f64> = Vec::new();
    let mut diag_quads: Vec<f64> = Vec::new();

    for v in &snapshot.variables {
        if v.id.is_empty() || !var_ids.insert(v.id.as_str()) {
            return Err(DiagnosticFailure {
                reason_code: ReasonCode::InvalidInput,
                message: format!("empty or duplicate variable id {:?}", v.id),
                report,
            });
        }
        if v.lower.is_nan()
            || v.upper.is_nan()
            || !v.x_ref.is_finite()
            || !v.linear_cost.is_finite()
            || v.lower == f64::INFINITY
            || v.upper == f64::NEG_INFINITY
        {
            return Err(DiagnosticFailure {
                reason_code: ReasonCode::InvalidInput,
                message: format!("non-finite or invalid numeric value on variable {:?}", v.id),
                report,
            });
        }

        let (eff_lo, eff_hi) = effective_var_bounds(
            &v.id,
            v.change_penalty_group.as_deref(),
            v.lower,
            v.upper,
            v.x_ref,
            config,
        );
        if eff_lo > eff_hi {
            return Err(DiagnosticFailure {
                reason_code: ReasonCode::InvalidBounds,
                message: format!(
                    "variable {:?} has lower ({eff_lo}) > upper ({eff_hi})",
                    v.id
                ),
                report,
            });
        }

        let cost_scale = config.group_weight(v.cost_group.as_deref(), 1.0);
        let eff_lin = (v.linear_cost * cost_scale).abs();
        // Exclude near-zero linear signals from the extreme-weight-ratio warning so quiet regimes
        // do not emit false alarms against normal slack weights (#19).
        if eff_lin >= config.min_linear_cost_for_ratio && eff_lin > 0.0 {
            nonzero_weights.push(eff_lin);
        }

        if let Some(chg_grp) = v.change_penalty_group.as_deref() {
            let w_chg = config.group_weight(Some(chg_grp), config.default_change_penalty);
            if w_chg < 0.0 {
                return Err(DiagnosticFailure {
                    reason_code: ReasonCode::InvalidInput,
                    message: format!("negative change penalty weight for {:?}", v.id),
                    report,
                });
            }
            if w_chg > 0.0 {
                nonzero_weights.push(w_chg);
                diag_quads.push(w_chg);
            }
        }
    }

    for q in &snapshot.quad_terms {
        if !var_ids.contains(q.var_i.as_str()) || !var_ids.contains(q.var_j.as_str()) {
            return Err(DiagnosticFailure {
                reason_code: ReasonCode::InvalidInput,
                message: format!(
                    "quad_term references unknown variable ({:?}, {:?})",
                    q.var_i, q.var_j
                ),
                report,
            });
        }
        if !q.value.is_finite() {
            return Err(DiagnosticFailure {
                reason_code: ReasonCode::InvalidInput,
                message: "non-finite value in quad_terms".to_string(),
                report,
            });
        }
        let scale = config.group_weight(q.cost_group.as_deref(), 1.0);
        let eff = (q.value * scale).abs();
        if eff > 0.0 && q.var_i == q.var_j {
            // Only diagonal quadratic weights participate in the weight-ratio check:
            // near-zero off-diagonal correlations denote near-independence, not poor scaling (#19).
            nonzero_weights.push(eff);
            diag_quads.push(eff);
        }
    }

    let mut con_ids = BTreeSet::new();
    for c in &snapshot.constraints {
        if c.id.is_empty() || !con_ids.insert(c.id.as_str()) {
            return Err(DiagnosticFailure {
                reason_code: ReasonCode::InvalidInput,
                message: format!("empty or duplicate constraint id {:?}", c.id),
                report,
            });
        }
        if c.lower.is_nan()
            || c.upper.is_nan()
            || c.lower == f64::INFINITY
            || c.upper == f64::NEG_INFINITY
        {
            return Err(DiagnosticFailure {
                reason_code: ReasonCode::InvalidInput,
                message: format!("non-finite bounds on constraint {:?}", c.id),
                report,
            });
        }
        if c.lower > c.upper {
            return Err(DiagnosticFailure {
                reason_code: ReasonCode::InvalidBounds,
                message: format!(
                    "constraint {:?} has lower ({}) > upper ({})",
                    c.id, c.lower, c.upper
                ),
                report,
            });
        }
        if c.entries.is_empty() {
            return Err(DiagnosticFailure {
                reason_code: ReasonCode::InvalidInput,
                message: format!("constraint {:?} has no entries", c.id),
                report,
            });
        }
        for e in &c.entries {
            if !var_ids.contains(e.var_id.as_str()) {
                return Err(DiagnosticFailure {
                    reason_code: ReasonCode::InvalidInput,
                    message: format!(
                        "constraint {:?} references unknown variable {:?}",
                        c.id, e.var_id
                    ),
                    report,
                });
            }
            if !e.value.is_finite() {
                return Err(DiagnosticFailure {
                    reason_code: ReasonCode::InvalidInput,
                    message: format!("non-finite entry value in constraint {:?}", c.id),
                    report,
                });
            }
            if e.value.abs() > 0.0 {
                nonzero_coeffs.push(e.value.abs());
            }
        }
        if c.is_soft {
            let wu =
                config.group_weight(c.slack_group_upper.as_deref(), config.default_slack_weight);
            let wl =
                config.group_weight(c.slack_group_lower.as_deref(), config.default_slack_weight);
            if wu < 0.0 || wl < 0.0 {
                return Err(DiagnosticFailure {
                    reason_code: ReasonCode::InvalidInput,
                    message: format!("negative slack weight on soft constraint {:?}", c.id),
                    report,
                });
            }
            if wu > 0.0 {
                nonzero_weights.push(wu);
            }
            if wl > 0.0 {
                nonzero_weights.push(wl);
            }
        }
    }

    report.coeff_scale_ratio = compute_ratio(&nonzero_coeffs);
    report.weight_scale_ratio = compute_ratio(&nonzero_weights);
    report.min_diag_quad = diag_quads.iter().copied().reduce(f64::min);

    if report.coeff_scale_ratio > config.scale_ratio_warn_threshold {
        report.warnings.push(DiagnosticWarning {
            code: "LARGE_COEFF_RANGE".to_string(),
            message: format!(
                "constraint coefficient dynamic range ({:.3e}) exceeds threshold ({:.3e})",
                report.coeff_scale_ratio, config.scale_ratio_warn_threshold
            ),
            metric: report.coeff_scale_ratio,
        });
    }
    if report.weight_scale_ratio > config.weight_ratio_warn_threshold {
        report.warnings.push(DiagnosticWarning {
            code: "LARGE_WEIGHT_RATIO".to_string(),
            message: format!(
                "objective weight ratio ({:.3e}) exceeds threshold ({:.3e}); consider lexicographic stages",
                report.weight_scale_ratio, config.weight_ratio_warn_threshold
            ),
            metric: report.weight_scale_ratio,
        });
    }
    if let Some(min_q) = report.min_diag_quad {
        if min_q < config.min_diag_quad_warn_threshold {
            report.warnings.push(DiagnosticWarning {
                code: "TINY_QUAD_DIAG".to_string(),
                message: format!(
                    "minimum diagonal quadratic term ({min_q:.3e}) is below threshold ({:.3e})",
                    config.min_diag_quad_warn_threshold
                ),
                metric: min_q,
            });
        }
    }

    Ok(report)
}

fn compute_ratio(values: &[f64]) -> f64 {
    if values.len() < 2 {
        return 1.0;
    }
    let min_v = values.iter().copied().fold(f64::INFINITY, f64::min);
    let max_v = values.iter().copied().fold(0.0_f64, f64::max);
    if min_v <= 0.0 || !min_v.is_finite() {
        f64::INFINITY
    } else {
        max_v / min_v
    }
}
