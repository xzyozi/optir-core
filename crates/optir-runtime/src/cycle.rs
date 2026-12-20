use std::collections::BTreeMap;

use optir_core::{
    ActiveConstraint, OptimizationSnapshot, OptimizationSolver, ReasonCode, SolveConfig,
    SolveOutcome, SolveStatus,
};

/// Selected execution path recorded in structured audit logs (`N-04`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExecutionPath {
    Normal,
    Relinearize,
    Fallback,
}

/// Failure detail reported by the outer layer-2 `OutcomeVerifier` (`N-03`).
#[derive(Debug, Clone)]
pub struct VerifyFailure {
    pub max_error: f64,
    pub message: String,
}

/// Layer-2 external verification contract (`N-03`).
///
/// Operational paths must pass this verifier even when the core solver reports `Optimal`.
pub trait OutcomeVerifier {
    fn verify(
        &self,
        snapshot: &OptimizationSnapshot,
        outcome: &SolveOutcome,
    ) -> Result<f64, VerifyFailure>;
}

/// Deterministic fallback command producer (`F-05` / `AC-06`).
pub trait FallbackPolicy {
    fn fallback(
        &self,
        snapshot: &OptimizationSnapshot,
        reason_code: ReasonCode,
    ) -> BTreeMap<String, f64>;
}

/// Default deterministic fallback holding every variable at its reference point `x_ref`.
#[derive(Debug, Default, Clone, Copy)]
pub struct HoldRefFallback;

impl FallbackPolicy for HoldRefFallback {
    fn fallback(
        &self,
        snapshot: &OptimizationSnapshot,
        _reason_code: ReasonCode,
    ) -> BTreeMap<String, f64> {
        snapshot
            .variables
            .iter()
            .map(|v| (v.id.clone(), v.x_ref))
            .collect()
    }
}

/// Structured audit record emitted for every control cycle (`N-04`).
#[derive(Debug, Clone)]
pub struct AuditRecord {
    pub snapshot_id: String,
    pub config_hash: String,
    pub schema_version: String,
    pub execution_path: ExecutionPath,
    pub status: SolveStatus,
    pub reason_code: ReasonCode,
    pub iterations: u32,
    pub solve_time_ms: f64,
    pub verifier_error: Option<f64>,
    pub duals: BTreeMap<String, f64>,
    pub active_constraints: Vec<ActiveConstraint>,
    pub message: Option<String>,
}

/// Result of running a single non-bypassable control cycle (`N-03` / `N-04`).
#[derive(Debug, Clone)]
pub struct CycleOutput {
    pub commands: BTreeMap<String, f64>,
    pub outcome: SolveOutcome,
    pub audit: AuditRecord,
}

/// Non-bypassable execution runner coupling any `OptimizationSolver` with layer-2 verification
/// and deterministic fallback (`A-02` / `N-03` / `N-04`).
pub struct ControlCycleRunner<'a> {
    solver: &'a dyn OptimizationSolver,
    verifier: &'a dyn OutcomeVerifier,
    fallback: &'a dyn FallbackPolicy,
}

impl<'a> ControlCycleRunner<'a> {
    pub fn new(
        solver: &'a dyn OptimizationSolver,
        verifier: &'a dyn OutcomeVerifier,
        fallback: &'a dyn FallbackPolicy,
    ) -> Self {
        Self {
            solver,
            verifier,
            fallback,
        }
    }

    pub fn execute(&self, snapshot: &OptimizationSnapshot, config: &SolveConfig) -> CycleOutput {
        self.execute_with_path(snapshot, config, ExecutionPath::Normal)
    }

    pub fn execute_with_path(
        &self,
        snapshot: &OptimizationSnapshot,
        config: &SolveConfig,
        nominal_path: ExecutionPath,
    ) -> CycleOutput {
        let outcome = self.solver.solve(snapshot, config);

        if outcome.status != SolveStatus::Optimal {
            let commands = self.fallback.fallback(snapshot, outcome.reason_code);
            let audit = AuditRecord {
                snapshot_id: outcome.snapshot_id.clone(),
                config_hash: outcome.config_hash.clone(),
                schema_version: outcome.schema_version.clone(),
                execution_path: ExecutionPath::Fallback,
                status: SolveStatus::Fallback,
                reason_code: outcome.reason_code,
                iterations: outcome.iterations,
                solve_time_ms: outcome.solve_time_ms,
                verifier_error: None,
                duals: outcome.constraint_duals.clone(),
                active_constraints: outcome.active_constraints.clone(),
                message: outcome
                    .diagnostics
                    .warnings
                    .first()
                    .map(|w| w.message.clone()),
            };
            return CycleOutput {
                commands,
                outcome,
                audit,
            };
        }

        match self.verifier.verify(snapshot, &outcome) {
            Ok(verifier_error) => {
                let audit = AuditRecord {
                    snapshot_id: outcome.snapshot_id.clone(),
                    config_hash: outcome.config_hash.clone(),
                    schema_version: outcome.schema_version.clone(),
                    execution_path: nominal_path,
                    status: SolveStatus::Optimal,
                    reason_code: ReasonCode::Optimal,
                    iterations: outcome.iterations,
                    solve_time_ms: outcome.solve_time_ms,
                    verifier_error: Some(verifier_error),
                    duals: outcome.constraint_duals.clone(),
                    active_constraints: outcome.active_constraints.clone(),
                    message: None,
                };
                CycleOutput {
                    commands: outcome.values.clone(),
                    outcome,
                    audit,
                }
            }
            Err(fail) => {
                let commands = self.fallback.fallback(snapshot, ReasonCode::VerifyNg);
                let mut fb_outcome = outcome.clone();
                fb_outcome.status = SolveStatus::Fallback;
                fb_outcome.reason_code = ReasonCode::VerifyNg;
                let audit = AuditRecord {
                    snapshot_id: outcome.snapshot_id.clone(),
                    config_hash: outcome.config_hash.clone(),
                    schema_version: outcome.schema_version.clone(),
                    execution_path: ExecutionPath::Fallback,
                    status: SolveStatus::Fallback,
                    reason_code: ReasonCode::VerifyNg,
                    iterations: outcome.iterations,
                    solve_time_ms: outcome.solve_time_ms,
                    verifier_error: Some(fail.max_error),
                    duals: outcome.constraint_duals.clone(),
                    active_constraints: outcome.active_constraints.clone(),
                    message: Some(fail.message),
                };
                CycleOutput {
                    commands,
                    outcome: fb_outcome,
                    audit,
                }
            }
        }
    }
}
