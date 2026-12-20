#![forbid(unsafe_code)]

//! In-memory single-slice LP/QP constrained optimization core (`optir-core`).

pub mod config;
pub mod diagnostics;
pub mod ir;
pub mod solver;

pub use config::SolveConfig;
pub use ir::{
    ActiveConstraint, ActiveKind, ConstraintSlack, ConstraintSpec, DiagnosticWarning,
    DiagnosticsReport, OptimizationSnapshot, ProblemClass, QuadTerm, ReasonCode, SolveOutcome,
    SolveStatus, SparseEntry, StageObjective, VariableSpec,
};
pub use solver::{ClarabelSolver, OptimizationSolver};
