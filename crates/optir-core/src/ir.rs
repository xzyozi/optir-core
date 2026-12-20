use std::collections::BTreeMap;

/// Supported optimization problem classes for MVP v0.1.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProblemClass {
    Lp,
    Qp,
}

/// Variable specification in the language-agnostic in-memory IR.
#[derive(Debug, Clone, PartialEq)]
pub struct VariableSpec {
    pub id: String,
    pub lower: f64,
    pub upper: f64,
    pub x_ref: f64,
    pub linear_cost: f64,
    pub cost_group: Option<String>,
    pub change_penalty_group: Option<String>,
    pub stage: u32,
}

/// Sparse quadratic objective entry for 1/2 x^T Q x.
#[derive(Debug, Clone, PartialEq)]
pub struct QuadTerm {
    pub var_i: String,
    pub var_j: String,
    pub value: f64,
    pub cost_group: Option<String>,
    pub stage: u32,
}

/// Sparse linear constraint coefficient entry.
#[derive(Debug, Clone, PartialEq)]
pub struct SparseEntry {
    pub var_id: String,
    pub value: f64,
}

/// Two-sided linear constraint specification: lower <= A x <= upper.
#[derive(Debug, Clone, PartialEq)]
pub struct ConstraintSpec {
    pub id: String,
    pub lower: f64,
    pub upper: f64,
    pub entries: Vec<SparseEntry>,
    pub is_soft: bool,
    pub slack_group_upper: Option<String>,
    pub slack_group_lower: Option<String>,
    pub stage: u32,
}

/// Complete single-slice input snapshot passed in-memory into `optir-core`.
#[derive(Debug, Clone, PartialEq)]
pub struct OptimizationSnapshot {
    pub schema_version: String,
    pub snapshot_id: String,
    pub problem_class: ProblemClass,
    pub variables: Vec<VariableSpec>,
    pub quad_terms: Vec<QuadTerm>,
    pub constraints: Vec<ConstraintSpec>,
}

/// Top-level execution outcome status.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SolveStatus {
    Optimal,
    Fallback,
}

/// Structured reason code explaining success or fallback transition (F-05).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReasonCode {
    Optimal,
    InvalidInput,
    UnsupportedSchema,
    InvalidBounds,
    Infeasible,
    Numerical,
    Timeout,
    MaxIter,
    VerifyNg,
}

/// Upper and lower residual violations for a soft constraint (W/U/L decomposition).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct ConstraintSlack {
    pub upper: f64,
    pub lower: f64,
}

/// Classification of how a constraint is binding at the solution.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActiveKind {
    Equal,
    Lower,
    Upper,
    SoftLowerViolated,
    SoftUpperViolated,
}

/// Binding constraint metadata returned in `SolveOutcome` (F-06).
#[derive(Debug, Clone, PartialEq)]
pub struct ActiveConstraint {
    pub id: String,
    pub kind: ActiveKind,
    pub dual: f64,
}

/// Non-fatal numerical or modeling warning emitted by pre-solve diagnostics (F-03).
#[derive(Debug, Clone, PartialEq)]
pub struct DiagnosticWarning {
    pub code: String,
    pub message: String,
    pub metric: f64,
}

/// Numerical condition & residual summary (F-03 / N-04).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct DiagnosticsReport {
    pub coeff_scale_ratio: f64,
    pub weight_scale_ratio: f64,
    pub min_diag_quad: Option<f64>,
    pub primal_residual: f64,
    pub warnings: Vec<DiagnosticWarning>,
}

/// Stage objective value recorded for lexicographic solving (F-04).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StageObjective {
    pub stage: u32,
    pub objective: f64,
}

/// Complete single-slice output outcome returned in-memory by `optir-core`.
#[derive(Debug, Clone, PartialEq)]
pub struct SolveOutcome {
    pub snapshot_id: String,
    pub schema_version: String,
    pub config_hash: String,
    pub status: SolveStatus,
    pub reason_code: ReasonCode,
    pub values: BTreeMap<String, f64>,
    pub objective_by_stage: Vec<StageObjective>,
    pub constraint_duals: BTreeMap<String, f64>,
    pub lower_bound_duals: BTreeMap<String, f64>,
    pub upper_bound_duals: BTreeMap<String, f64>,
    pub slacks: BTreeMap<String, ConstraintSlack>,
    pub active_constraints: Vec<ActiveConstraint>,
    pub diagnostics: DiagnosticsReport,
    pub iterations: u32,
    pub solve_time_ms: f64,
}
