use std::collections::BTreeMap;
use std::path::Path;

use optir_core::{
    ActiveConstraint, ActiveKind, ConstraintSlack, ConstraintSpec, DiagnosticWarning,
    DiagnosticsReport, OptimizationSnapshot, ProblemClass, QuadTerm, ReasonCode, SolveConfig,
    SolveOutcome, SolveStatus, SparseEntry, StageObjective, VariableSpec,
};
use serde::{Deserialize, Serialize};

#[derive(Debug, Deserialize)]
pub struct SnapshotJson {
    pub schema_version: String,
    pub snapshot_id: String,
    pub problem_class: String,
    #[serde(default)]
    pub variables: Vec<VariableJson>,
    #[serde(default)]
    pub quad_terms: Vec<QuadTermJson>,
    #[serde(default)]
    pub constraints: Vec<ConstraintJson>,
}

#[derive(Debug, Deserialize)]
pub struct VariableJson {
    pub id: String,
    pub lower: Option<f64>,
    pub upper: Option<f64>,
    #[serde(default)]
    pub x_ref: f64,
    #[serde(default)]
    pub linear_cost: f64,
    pub cost_group: Option<String>,
    pub change_penalty_group: Option<String>,
    #[serde(default = "default_stage")]
    pub stage: u32,
}

#[derive(Debug, Deserialize)]
pub struct QuadTermJson {
    pub var_i: String,
    pub var_j: String,
    pub value: f64,
    pub cost_group: Option<String>,
    #[serde(default = "default_stage")]
    pub stage: u32,
}

#[derive(Debug, Deserialize)]
pub struct SparseEntryJson {
    pub var_id: String,
    pub value: f64,
}

#[derive(Debug, Deserialize)]
pub struct ConstraintJson {
    pub id: String,
    pub lower: Option<f64>,
    pub upper: Option<f64>,
    pub entries: Vec<SparseEntryJson>,
    #[serde(default)]
    pub is_soft: bool,
    pub slack_group_upper: Option<String>,
    pub slack_group_lower: Option<String>,
    #[serde(default = "default_stage")]
    pub stage: u32,
}

fn default_stage() -> u32 {
    1
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct ConfigJson {
    pub group_weights: BTreeMap<String, f64>,
    pub ramp_limits: BTreeMap<String, f64>,
    pub default_change_penalty: Option<f64>,
    pub default_slack_weight: Option<f64>,
    pub slack_quad_weight: Option<f64>,
    pub max_stage: Option<u32>,
    pub stage_abs_tol: Option<f64>,
    pub stage_rel_tol: Option<f64>,
    pub budget_ms: Option<u64>,
    pub deterministic_mode: Option<bool>,
    pub max_iters: Option<u32>,
    pub tol_gap_abs: Option<f64>,
    pub tol_gap_rel: Option<f64>,
    pub tol_feas: Option<f64>,
    pub active_primal_tol: Option<f64>,
    pub active_dual_tol: Option<f64>,
    pub verify_primal_tol: Option<f64>,
    pub scale_ratio_warn_threshold: Option<f64>,
    pub weight_ratio_warn_threshold: Option<f64>,
    pub min_linear_cost_for_ratio: Option<f64>,
    pub min_diag_quad_warn_threshold: Option<f64>,
}

impl From<ConfigJson> for SolveConfig {
    fn from(c: ConfigJson) -> Self {
        let mut cfg = SolveConfig {
            group_weights: c.group_weights,
            ramp_limits: c.ramp_limits,
            ..SolveConfig::default()
        };
        if let Some(v) = c.default_change_penalty {
            cfg.default_change_penalty = v;
        }
        if let Some(v) = c.default_slack_weight {
            cfg.default_slack_weight = v;
        }
        if let Some(v) = c.slack_quad_weight {
            cfg.slack_quad_weight = v;
        }
        cfg.max_stage = c.max_stage;
        if let Some(v) = c.stage_abs_tol {
            cfg.stage_abs_tol = v;
        }
        if let Some(v) = c.stage_rel_tol {
            cfg.stage_rel_tol = v;
        }
        if let Some(v) = c.budget_ms {
            cfg.budget_ms = v;
        }
        if let Some(v) = c.deterministic_mode {
            cfg.deterministic_mode = v;
        }
        if let Some(v) = c.max_iters {
            cfg.max_iters = v;
        }
        if let Some(v) = c.tol_gap_abs {
            cfg.tol_gap_abs = v;
        }
        if let Some(v) = c.tol_gap_rel {
            cfg.tol_gap_rel = v;
        }
        if let Some(v) = c.tol_feas {
            cfg.tol_feas = v;
        }
        if let Some(v) = c.active_primal_tol {
            cfg.active_primal_tol = v;
        }
        if let Some(v) = c.active_dual_tol {
            cfg.active_dual_tol = v;
        }
        if let Some(v) = c.verify_primal_tol {
            cfg.verify_primal_tol = v;
        }
        if let Some(v) = c.scale_ratio_warn_threshold {
            cfg.scale_ratio_warn_threshold = v;
        }
        if let Some(v) = c.weight_ratio_warn_threshold {
            cfg.weight_ratio_warn_threshold = v;
        }
        if let Some(v) = c.min_linear_cost_for_ratio {
            cfg.min_linear_cost_for_ratio = v;
        }
        if let Some(v) = c.min_diag_quad_warn_threshold {
            cfg.min_diag_quad_warn_threshold = v;
        }
        cfg
    }
}

pub fn load_snapshot_file(path: &Path) -> Result<OptimizationSnapshot, String> {
    let text = std::fs::read_to_string(path)
        .map_err(|e| format!("failed to read {}: {e}", path.display()))?;
    let dto: SnapshotJson = serde_json::from_str(&text)
        .map_err(|e| format!("failed to parse {}: {e}", path.display()))?;
    let problem_class = match dto.problem_class.as_str() {
        "lp" | "LP" => ProblemClass::Lp,
        "qp" | "QP" => ProblemClass::Qp,
        other => {
            return Err(format!(
                "unknown problem_class {other:?} in {}",
                path.display()
            ))
        }
    };
    Ok(OptimizationSnapshot {
        schema_version: dto.schema_version,
        snapshot_id: dto.snapshot_id,
        problem_class,
        variables: dto
            .variables
            .into_iter()
            .map(|v| VariableSpec {
                id: v.id,
                lower: v.lower.unwrap_or(f64::NEG_INFINITY),
                upper: v.upper.unwrap_or(f64::INFINITY),
                x_ref: v.x_ref,
                linear_cost: v.linear_cost,
                cost_group: v.cost_group,
                change_penalty_group: v.change_penalty_group,
                stage: v.stage,
            })
            .collect(),
        quad_terms: dto
            .quad_terms
            .into_iter()
            .map(|q| QuadTerm {
                var_i: q.var_i,
                var_j: q.var_j,
                value: q.value,
                cost_group: q.cost_group,
                stage: q.stage,
            })
            .collect(),
        constraints: dto
            .constraints
            .into_iter()
            .map(|c| ConstraintSpec {
                id: c.id,
                lower: c.lower.unwrap_or(f64::NEG_INFINITY),
                upper: c.upper.unwrap_or(f64::INFINITY),
                entries: c
                    .entries
                    .into_iter()
                    .map(|e| SparseEntry {
                        var_id: e.var_id,
                        value: e.value,
                    })
                    .collect(),
                is_soft: c.is_soft,
                slack_group_upper: c.slack_group_upper,
                slack_group_lower: c.slack_group_lower,
                stage: c.stage,
            })
            .collect(),
    })
}

pub fn load_config_file(path: &Path) -> Result<SolveConfig, String> {
    let text = std::fs::read_to_string(path)
        .map_err(|e| format!("failed to read config {}: {e}", path.display()))?;
    let dto: ConfigJson = serde_json::from_str(&text)
        .map_err(|e| format!("failed to parse config {}: {e}", path.display()))?;
    Ok(SolveConfig::from(dto))
}

#[derive(Debug, Serialize)]
pub struct OutcomeJson<'a> {
    pub snapshot_id: &'a str,
    pub schema_version: &'a str,
    pub config_hash: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub profile_hash: Option<&'a str>,
    pub status: &'static str,
    pub reason_code: &'static str,
    pub values: &'a BTreeMap<String, f64>,
    pub objective_by_stage: Vec<StageObjectiveJson>,
    pub constraint_duals: &'a BTreeMap<String, f64>,
    pub lower_bound_duals: &'a BTreeMap<String, f64>,
    pub upper_bound_duals: &'a BTreeMap<String, f64>,
    pub slacks: BTreeMap<&'a str, SlackJson>,
    pub active_constraints: Vec<ActiveConstraintJson<'a>>,
    pub diagnostics: DiagnosticsJson<'a>,
    pub iterations: u32,
    pub solve_time_ms: f64,
}

#[derive(Debug, Serialize)]
pub struct StageObjectiveJson {
    pub stage: u32,
    pub objective: f64,
}

#[derive(Debug, Serialize)]
pub struct SlackJson {
    pub upper: f64,
    pub lower: f64,
}

#[derive(Debug, Serialize)]
pub struct ActiveConstraintJson<'a> {
    pub id: &'a str,
    pub kind: &'static str,
    pub dual: f64,
}

#[derive(Debug, Serialize)]
pub struct DiagnosticsJson<'a> {
    pub coeff_scale_ratio: f64,
    pub weight_scale_ratio: f64,
    pub min_diag_quad: Option<f64>,
    pub primal_residual: f64,
    pub warnings: Vec<WarningJson<'a>>,
}

#[derive(Debug, Serialize)]
pub struct WarningJson<'a> {
    pub code: &'a str,
    pub message: &'a str,
    pub metric: f64,
}

pub fn outcome_to_json<'a>(o: &'a SolveOutcome, profile_hash: Option<&'a str>) -> OutcomeJson<'a> {
    let status = match o.status {
        SolveStatus::Optimal => "OPTIMAL",
        SolveStatus::Fallback => "FALLBACK",
    };
    let reason_code = match o.reason_code {
        ReasonCode::Optimal => "OPTIMAL",
        ReasonCode::InvalidInput => "INVALID_INPUT",
        ReasonCode::UnsupportedSchema => "UNSUPPORTED_SCHEMA",
        ReasonCode::InvalidBounds => "INVALID_BOUNDS",
        ReasonCode::Infeasible => "INFEASIBLE",
        ReasonCode::Numerical => "NUMERICAL",
        ReasonCode::Timeout => "TIMEOUT",
        ReasonCode::MaxIter => "MAX_ITER",
        ReasonCode::VerifyNg => "VERIFY_NG",
    };
    OutcomeJson {
        snapshot_id: &o.snapshot_id,
        schema_version: &o.schema_version,
        config_hash: &o.config_hash,
        profile_hash,
        status,
        reason_code,
        values: &o.values,
        objective_by_stage: o
            .objective_by_stage
            .iter()
            .map(|s: &StageObjective| StageObjectiveJson {
                stage: s.stage,
                objective: s.objective,
            })
            .collect(),
        constraint_duals: &o.constraint_duals,
        lower_bound_duals: &o.lower_bound_duals,
        upper_bound_duals: &o.upper_bound_duals,
        slacks: o
            .slacks
            .iter()
            .map(|(k, v): (&String, &ConstraintSlack)| {
                (
                    k.as_str(),
                    SlackJson {
                        upper: v.upper,
                        lower: v.lower,
                    },
                )
            })
            .collect(),
        active_constraints: o
            .active_constraints
            .iter()
            .map(|a: &ActiveConstraint| ActiveConstraintJson {
                id: &a.id,
                kind: match a.kind {
                    ActiveKind::Equal => "EQUAL",
                    ActiveKind::Lower => "LOWER",
                    ActiveKind::Upper => "UPPER",
                    ActiveKind::SoftLowerViolated => "SOFT_LOWER_VIOLATED",
                    ActiveKind::SoftUpperViolated => "SOFT_UPPER_VIOLATED",
                },
                dual: a.dual,
            })
            .collect(),
        diagnostics: diag_to_json(&o.diagnostics),
        iterations: o.iterations,
        solve_time_ms: o.solve_time_ms,
    }
}

fn diag_to_json(d: &DiagnosticsReport) -> DiagnosticsJson<'_> {
    DiagnosticsJson {
        coeff_scale_ratio: d.coeff_scale_ratio,
        weight_scale_ratio: d.weight_scale_ratio,
        min_diag_quad: d.min_diag_quad,
        primal_residual: d.primal_residual,
        warnings: d
            .warnings
            .iter()
            .map(|w: &DiagnosticWarning| WarningJson {
                code: &w.code,
                message: &w.message,
                metric: w.metric,
            })
            .collect(),
    }
}
