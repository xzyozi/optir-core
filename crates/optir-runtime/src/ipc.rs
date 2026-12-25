use std::collections::BTreeMap;

use optir_core::{
    ActiveConstraint, ActiveKind, ConstraintSlack, ConstraintSpec, DiagnosticWarning,
    DiagnosticsReport, OptimizationSnapshot, ProblemClass, QuadTerm, ReasonCode, SolveConfig,
    SolveOutcome, SolveStatus, SparseEntry, StageObjective, VariableSpec,
};
use serde::{Deserialize, Serialize};

/// In-memory pipe IPC envelope sent from parent process to isolated worker (`A-02`).
#[derive(Debug, Serialize, Deserialize)]
pub struct IpcRequest {
    pub snapshot: WireSnapshot,
    pub config: WireConfig,
}

/// In-memory pipe IPC envelope returned from isolated worker to parent process (`A-02`).
#[derive(Debug, Serialize, Deserialize)]
pub struct IpcResponse {
    pub outcome: WireOutcome,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct WireSnapshot {
    pub schema_version: String,
    pub snapshot_id: String,
    pub problem_class: String,
    pub variables: Vec<WireVariable>,
    pub quad_terms: Vec<WireQuadTerm>,
    pub constraints: Vec<WireConstraint>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct WireVariable {
    pub id: String,
    pub lower: Option<f64>,
    pub upper: Option<f64>,
    pub x_ref: f64,
    pub linear_cost: f64,
    pub cost_group: Option<String>,
    pub change_penalty_group: Option<String>,
    pub stage: u32,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct WireQuadTerm {
    pub var_i: String,
    pub var_j: String,
    pub value: f64,
    pub cost_group: Option<String>,
    pub stage: u32,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct WireSparseEntry {
    pub var_id: String,
    pub value: f64,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct WireConstraint {
    pub id: String,
    pub lower: Option<f64>,
    pub upper: Option<f64>,
    pub entries: Vec<WireSparseEntry>,
    pub is_soft: bool,
    pub slack_group_upper: Option<String>,
    pub slack_group_lower: Option<String>,
    pub stage: u32,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct WireConfig {
    pub group_weights: BTreeMap<String, f64>,
    pub ramp_limits: BTreeMap<String, f64>,
    pub default_change_penalty: f64,
    pub default_slack_weight: f64,
    pub slack_quad_weight: f64,
    pub max_stage: Option<u32>,
    pub stage_abs_tol: f64,
    pub stage_rel_tol: f64,
    pub budget_ms: u64,
    pub deterministic_mode: bool,
    pub max_iters: u32,
    pub tol_gap_abs: f64,
    pub tol_gap_rel: f64,
    pub tol_feas: f64,
    pub active_primal_tol: f64,
    pub active_dual_tol: f64,
    pub verify_primal_tol: f64,
    pub scale_ratio_warn_threshold: f64,
    pub weight_ratio_warn_threshold: f64,
    pub min_linear_cost_for_ratio: f64,
    pub min_diag_quad_warn_threshold: f64,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct WireOutcome {
    pub snapshot_id: String,
    pub schema_version: String,
    pub config_hash: String,
    pub status: String,
    pub reason_code: String,
    pub values: BTreeMap<String, f64>,
    pub objective_by_stage: Vec<WireStageObjective>,
    pub constraint_duals: BTreeMap<String, f64>,
    pub lower_bound_duals: BTreeMap<String, f64>,
    pub upper_bound_duals: BTreeMap<String, f64>,
    pub slacks: BTreeMap<String, WireSlack>,
    pub active_constraints: Vec<WireActiveConstraint>,
    pub diagnostics: WireDiagnostics,
    pub iterations: u32,
    pub solve_time_ms: f64,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct WireStageObjective {
    pub stage: u32,
    pub objective: f64,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct WireSlack {
    pub upper: f64,
    pub lower: f64,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct WireActiveConstraint {
    pub id: String,
    pub kind: String,
    pub dual: f64,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct WireDiagnostics {
    pub coeff_scale_ratio: f64,
    pub weight_scale_ratio: f64,
    pub min_diag_quad: Option<f64>,
    pub primal_residual: f64,
    pub warnings: Vec<WireWarning>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct WireWarning {
    pub code: String,
    pub message: String,
    pub metric: f64,
}

impl From<&OptimizationSnapshot> for WireSnapshot {
    fn from(s: &OptimizationSnapshot) -> Self {
        Self {
            schema_version: s.schema_version.clone(),
            snapshot_id: s.snapshot_id.clone(),
            problem_class: match s.problem_class {
                ProblemClass::Lp => "lp".to_string(),
                ProblemClass::Qp => "qp".to_string(),
            },
            variables: s
                .variables
                .iter()
                .map(|v| WireVariable {
                    id: v.id.clone(),
                    lower: encode_lower(v.lower),
                    upper: encode_upper(v.upper),
                    x_ref: v.x_ref,
                    linear_cost: v.linear_cost,
                    cost_group: v.cost_group.clone(),
                    change_penalty_group: v.change_penalty_group.clone(),
                    stage: v.stage,
                })
                .collect(),
            quad_terms: s
                .quad_terms
                .iter()
                .map(|q| WireQuadTerm {
                    var_i: q.var_i.clone(),
                    var_j: q.var_j.clone(),
                    value: q.value,
                    cost_group: q.cost_group.clone(),
                    stage: q.stage,
                })
                .collect(),
            constraints: s
                .constraints
                .iter()
                .map(|c| WireConstraint {
                    id: c.id.clone(),
                    lower: encode_lower(c.lower),
                    upper: encode_upper(c.upper),
                    entries: c
                        .entries
                        .iter()
                        .map(|e| WireSparseEntry {
                            var_id: e.var_id.clone(),
                            value: e.value,
                        })
                        .collect(),
                    is_soft: c.is_soft,
                    slack_group_upper: c.slack_group_upper.clone(),
                    slack_group_lower: c.slack_group_lower.clone(),
                    stage: c.stage,
                })
                .collect(),
        }
    }
}

impl TryFrom<WireSnapshot> for OptimizationSnapshot {
    type Error = String;

    fn try_from(w: WireSnapshot) -> Result<Self, Self::Error> {
        let problem_class = match w.problem_class.as_str() {
            "lp" | "LP" => ProblemClass::Lp,
            "qp" | "QP" => ProblemClass::Qp,
            other => return Err(format!("unknown problem_class in IPC request: {other:?}")),
        };
        Ok(Self {
            schema_version: w.schema_version,
            snapshot_id: w.snapshot_id,
            problem_class,
            variables: w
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
            quad_terms: w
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
            constraints: w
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
}

impl From<&SolveConfig> for WireConfig {
    fn from(c: &SolveConfig) -> Self {
        Self {
            group_weights: c.group_weights.clone(),
            ramp_limits: c.ramp_limits.clone(),
            default_change_penalty: c.default_change_penalty,
            default_slack_weight: c.default_slack_weight,
            slack_quad_weight: c.slack_quad_weight,
            max_stage: c.max_stage,
            stage_abs_tol: c.stage_abs_tol,
            stage_rel_tol: c.stage_rel_tol,
            budget_ms: c.budget_ms,
            deterministic_mode: c.deterministic_mode,
            max_iters: c.max_iters,
            tol_gap_abs: c.tol_gap_abs,
            tol_gap_rel: c.tol_gap_rel,
            tol_feas: c.tol_feas,
            active_primal_tol: c.active_primal_tol,
            active_dual_tol: c.active_dual_tol,
            verify_primal_tol: c.verify_primal_tol,
            scale_ratio_warn_threshold: c.scale_ratio_warn_threshold,
            weight_ratio_warn_threshold: c.weight_ratio_warn_threshold,
            min_linear_cost_for_ratio: c.min_linear_cost_for_ratio,
            min_diag_quad_warn_threshold: c.min_diag_quad_warn_threshold,
        }
    }
}

impl From<WireConfig> for SolveConfig {
    fn from(w: WireConfig) -> Self {
        Self {
            group_weights: w.group_weights,
            ramp_limits: w.ramp_limits,
            default_change_penalty: w.default_change_penalty,
            default_slack_weight: w.default_slack_weight,
            slack_quad_weight: w.slack_quad_weight,
            max_stage: w.max_stage,
            stage_abs_tol: w.stage_abs_tol,
            stage_rel_tol: w.stage_rel_tol,
            budget_ms: w.budget_ms,
            deterministic_mode: w.deterministic_mode,
            max_iters: w.max_iters,
            tol_gap_abs: w.tol_gap_abs,
            tol_gap_rel: w.tol_gap_rel,
            tol_feas: w.tol_feas,
            active_primal_tol: w.active_primal_tol,
            active_dual_tol: w.active_dual_tol,
            verify_primal_tol: w.verify_primal_tol,
            scale_ratio_warn_threshold: w.scale_ratio_warn_threshold,
            weight_ratio_warn_threshold: w.weight_ratio_warn_threshold,
            min_linear_cost_for_ratio: w.min_linear_cost_for_ratio,
            min_diag_quad_warn_threshold: w.min_diag_quad_warn_threshold,
        }
    }
}

impl From<&SolveOutcome> for WireOutcome {
    fn from(o: &SolveOutcome) -> Self {
        Self {
            snapshot_id: o.snapshot_id.clone(),
            schema_version: o.schema_version.clone(),
            config_hash: o.config_hash.clone(),
            status: match o.status {
                SolveStatus::Optimal => "OPTIMAL".to_string(),
                SolveStatus::Fallback => "FALLBACK".to_string(),
            },
            reason_code: reason_to_str(o.reason_code).to_string(),
            values: o.values.clone(),
            objective_by_stage: o
                .objective_by_stage
                .iter()
                .map(|s| WireStageObjective {
                    stage: s.stage,
                    objective: s.objective,
                })
                .collect(),
            constraint_duals: o.constraint_duals.clone(),
            lower_bound_duals: o.lower_bound_duals.clone(),
            upper_bound_duals: o.upper_bound_duals.clone(),
            slacks: o
                .slacks
                .iter()
                .map(|(k, v)| {
                    (
                        k.clone(),
                        WireSlack {
                            upper: v.upper,
                            lower: v.lower,
                        },
                    )
                })
                .collect(),
            active_constraints: o
                .active_constraints
                .iter()
                .map(|a| WireActiveConstraint {
                    id: a.id.clone(),
                    kind: match a.kind {
                        ActiveKind::Equal => "EQUAL".to_string(),
                        ActiveKind::Lower => "LOWER".to_string(),
                        ActiveKind::Upper => "UPPER".to_string(),
                        ActiveKind::SoftLowerViolated => "SOFT_LOWER_VIOLATED".to_string(),
                        ActiveKind::SoftUpperViolated => "SOFT_UPPER_VIOLATED".to_string(),
                    },
                    dual: a.dual,
                })
                .collect(),
            diagnostics: WireDiagnostics {
                coeff_scale_ratio: o.diagnostics.coeff_scale_ratio,
                weight_scale_ratio: o.diagnostics.weight_scale_ratio,
                min_diag_quad: o.diagnostics.min_diag_quad,
                primal_residual: o.diagnostics.primal_residual,
                warnings: o
                    .diagnostics
                    .warnings
                    .iter()
                    .map(|w| WireWarning {
                        code: w.code.clone(),
                        message: w.message.clone(),
                        metric: w.metric,
                    })
                    .collect(),
            },
            iterations: o.iterations,
            solve_time_ms: o.solve_time_ms,
        }
    }
}

impl TryFrom<WireOutcome> for SolveOutcome {
    type Error = String;

    fn try_from(w: WireOutcome) -> Result<Self, Self::Error> {
        let status = match w.status.as_str() {
            "OPTIMAL" => SolveStatus::Optimal,
            "FALLBACK" => SolveStatus::Fallback,
            other => return Err(format!("unknown status in IPC response: {other:?}")),
        };
        let reason_code = str_to_reason(&w.reason_code)?;
        let mut active_constraints = Vec::with_capacity(w.active_constraints.len());
        for a in w.active_constraints {
            let kind = match a.kind.as_str() {
                "EQUAL" => ActiveKind::Equal,
                "LOWER" => ActiveKind::Lower,
                "UPPER" => ActiveKind::Upper,
                "SOFT_LOWER_VIOLATED" => ActiveKind::SoftLowerViolated,
                "SOFT_UPPER_VIOLATED" => ActiveKind::SoftUpperViolated,
                other => return Err(format!("unknown active kind in IPC response: {other:?}")),
            };
            active_constraints.push(ActiveConstraint {
                id: a.id,
                kind,
                dual: a.dual,
            });
        }
        Ok(Self {
            snapshot_id: w.snapshot_id,
            schema_version: w.schema_version,
            config_hash: w.config_hash,
            status,
            reason_code,
            values: w.values,
            objective_by_stage: w
                .objective_by_stage
                .into_iter()
                .map(|s| StageObjective {
                    stage: s.stage,
                    objective: s.objective,
                })
                .collect(),
            constraint_duals: w.constraint_duals,
            lower_bound_duals: w.lower_bound_duals,
            upper_bound_duals: w.upper_bound_duals,
            slacks: w
                .slacks
                .into_iter()
                .map(|(k, v)| {
                    (
                        k,
                        ConstraintSlack {
                            upper: v.upper,
                            lower: v.lower,
                        },
                    )
                })
                .collect(),
            active_constraints,
            diagnostics: DiagnosticsReport {
                coeff_scale_ratio: w.diagnostics.coeff_scale_ratio,
                weight_scale_ratio: w.diagnostics.weight_scale_ratio,
                min_diag_quad: w.diagnostics.min_diag_quad,
                primal_residual: w.diagnostics.primal_residual,
                warnings: w
                    .diagnostics
                    .warnings
                    .into_iter()
                    .map(|wn| DiagnosticWarning {
                        code: wn.code,
                        message: wn.message,
                        metric: wn.metric,
                    })
                    .collect(),
            },
            iterations: w.iterations,
            solve_time_ms: w.solve_time_ms,
        })
    }
}

fn encode_lower(v: f64) -> Option<f64> {
    if v == f64::NEG_INFINITY {
        None
    } else {
        Some(v)
    }
}

fn encode_upper(v: f64) -> Option<f64> {
    if v == f64::INFINITY {
        None
    } else {
        Some(v)
    }
}

fn reason_to_str(r: ReasonCode) -> &'static str {
    match r {
        ReasonCode::Optimal => "OPTIMAL",
        ReasonCode::InvalidInput => "INVALID_INPUT",
        ReasonCode::UnsupportedSchema => "UNSUPPORTED_SCHEMA",
        ReasonCode::InvalidBounds => "INVALID_BOUNDS",
        ReasonCode::Infeasible => "INFEASIBLE",
        ReasonCode::Numerical => "NUMERICAL",
        ReasonCode::Timeout => "TIMEOUT",
        ReasonCode::MaxIter => "MAX_ITER",
        ReasonCode::VerifyNg => "VERIFY_NG",
    }
}

fn str_to_reason(s: &str) -> Result<ReasonCode, String> {
    match s {
        "OPTIMAL" => Ok(ReasonCode::Optimal),
        "INVALID_INPUT" => Ok(ReasonCode::InvalidInput),
        "UNSUPPORTED_SCHEMA" => Ok(ReasonCode::UnsupportedSchema),
        "INVALID_BOUNDS" => Ok(ReasonCode::InvalidBounds),
        "INFEASIBLE" => Ok(ReasonCode::Infeasible),
        "NUMERICAL" => Ok(ReasonCode::Numerical),
        "TIMEOUT" => Ok(ReasonCode::Timeout),
        "MAX_ITER" => Ok(ReasonCode::MaxIter),
        "VERIFY_NG" => Ok(ReasonCode::VerifyNg),
        other => Err(format!("unknown reason_code in IPC response: {other:?}")),
    }
}
