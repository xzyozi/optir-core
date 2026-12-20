use optir_core::{
    ConstraintSpec, OptimizationSnapshot, OptimizationSolver, ProblemClass, QuadTerm, SolveConfig,
    SolveOutcome, SolveStatus, SparseEntry, VariableSpec,
};

use crate::cycle::{
    ControlCycleRunner, CycleOutput, ExecutionPath, HoldRefFallback, OutcomeVerifier, VerifyFailure,
};

/// Generic verification adapter pattern 1: multi-variable allocation QP (`AC-02`).
pub struct AllocationAdapter {
    pub gross_limit: f64,
    pub verify_tol: f64,
}

impl Default for AllocationAdapter {
    fn default() -> Self {
        Self {
            gross_limit: 0.60,
            verify_tol: 1e-5,
        }
    }
}

impl AllocationAdapter {
    pub fn build_snapshot(&self, snapshot_id: &str) -> OptimizationSnapshot {
        OptimizationSnapshot {
            schema_version: "0.1".to_string(),
            snapshot_id: snapshot_id.to_string(),
            problem_class: ProblemClass::Qp,
            variables: vec![
                VariableSpec {
                    id: "delta_u0".to_string(),
                    lower: -0.20,
                    upper: 0.20,
                    x_ref: 0.0,
                    linear_cost: -0.08,
                    cost_group: Some("lin".to_string()),
                    change_penalty_group: Some("chg".to_string()),
                    stage: 1,
                },
                VariableSpec {
                    id: "delta_u1".to_string(),
                    lower: -0.20,
                    upper: 0.20,
                    x_ref: 0.0,
                    linear_cost: -0.05,
                    cost_group: Some("lin".to_string()),
                    change_penalty_group: Some("chg".to_string()),
                    stage: 1,
                },
                VariableSpec {
                    id: "delta_u2".to_string(),
                    lower: -0.15,
                    upper: 0.15,
                    x_ref: 0.0,
                    linear_cost: -0.03,
                    cost_group: Some("lin".to_string()),
                    change_penalty_group: Some("chg".to_string()),
                    stage: 1,
                },
            ],
            quad_terms: vec![
                QuadTerm {
                    var_i: "delta_u0".to_string(),
                    var_j: "delta_u0".to_string(),
                    value: 0.40,
                    cost_group: None,
                    stage: 1,
                },
                QuadTerm {
                    var_i: "delta_u1".to_string(),
                    var_j: "delta_u1".to_string(),
                    value: 0.30,
                    cost_group: None,
                    stage: 1,
                },
                QuadTerm {
                    var_i: "delta_u2".to_string(),
                    var_j: "delta_u2".to_string(),
                    value: 0.20,
                    cost_group: None,
                    stage: 1,
                },
                QuadTerm {
                    var_i: "delta_u0".to_string(),
                    var_j: "delta_u1".to_string(),
                    value: 0.08,
                    cost_group: None,
                    stage: 1,
                },
            ],
            constraints: vec![ConstraintSpec {
                id: "net_balance".to_string(),
                lower: -0.05,
                upper: 0.05,
                entries: vec![
                    SparseEntry {
                        var_id: "delta_u0".to_string(),
                        value: 1.0,
                    },
                    SparseEntry {
                        var_id: "delta_u1".to_string(),
                        value: 1.0,
                    },
                    SparseEntry {
                        var_id: "delta_u2".to_string(),
                        value: 1.0,
                    },
                ],
                is_soft: false,
                slack_group_upper: None,
                slack_group_lower: None,
                stage: 1,
            }],
        }
    }

    pub fn run_cycle(
        &self,
        solver: &dyn OptimizationSolver,
        snapshot: &OptimizationSnapshot,
        config: &SolveConfig,
    ) -> CycleOutput {
        let fb = HoldRefFallback;
        let runner = ControlCycleRunner::new(solver, self, &fb);
        runner.execute(snapshot, config)
    }
}

impl OutcomeVerifier for AllocationAdapter {
    fn verify(
        &self,
        _snapshot: &OptimizationSnapshot,
        outcome: &SolveOutcome,
    ) -> Result<f64, VerifyFailure> {
        let gross: f64 = outcome.values.values().map(|v| v.abs()).sum();
        let excess = (gross - self.gross_limit).max(0.0);
        if excess > self.verify_tol {
            Err(VerifyFailure {
                max_error: excess,
                message: format!(
                    "gross allocation {gross:.6} exceeds limit {:.6}",
                    self.gross_limit
                ),
            })
        } else {
            Ok(excess)
        }
    }
}

/// Generic verification adapter pattern 2: sequential control with weak nonlinear outer
/// `Verifier -> Linearizer` relinearization loop (`S-01` / `AC-02`).
pub struct SequentialCtrlAdapter {
    pub target_obs: f64,
    pub nonlinear_coeff: f64,
    pub max_relinearize_iters: usize,
    pub verify_tol: f64,
}

impl Default for SequentialCtrlAdapter {
    fn default() -> Self {
        Self {
            target_obs: 0.25,
            // Negative curvature (concave) forces iter 1 linearization to undershoot the true
            // nonlinear constraint, genuinely exercising the Verifier -> Relinearize loop.
            nonlinear_coeff: -0.35,
            max_relinearize_iters: 5,
            verify_tol: 1e-4,
        }
    }
}

impl SequentialCtrlAdapter {
    /// Builds a linearized single-slice snapshot around operating point `x0_hat`.
    /// Nonlinear relation: `y(x0, x1) = x0 + 0.5 * x1 + c * x0^2 >= target_obs`.
    pub fn linearize(&self, snapshot_id: &str, x0_hat: f64) -> OptimizationSnapshot {
        let slope0 = 1.0 + 2.0 * self.nonlinear_coeff * x0_hat;
        let offset = -self.nonlinear_coeff * x0_hat * x0_hat;
        let rhs_lo = self.target_obs - offset;

        OptimizationSnapshot {
            schema_version: "0.1".to_string(),
            snapshot_id: snapshot_id.to_string(),
            problem_class: ProblemClass::Qp,
            variables: vec![
                VariableSpec {
                    id: "ctrl_primary".to_string(),
                    lower: 0.0,
                    upper: 0.60,
                    x_ref: 0.0,
                    linear_cost: 0.1,
                    cost_group: None,
                    change_penalty_group: Some("chg".to_string()),
                    stage: 1,
                },
                VariableSpec {
                    id: "ctrl_secondary".to_string(),
                    lower: 0.0,
                    upper: 0.10,
                    x_ref: 0.0,
                    linear_cost: 1.0,
                    cost_group: None,
                    change_penalty_group: Some("chg".to_string()),
                    stage: 2,
                },
            ],
            quad_terms: vec![
                QuadTerm {
                    var_i: "ctrl_primary".to_string(),
                    var_j: "ctrl_primary".to_string(),
                    value: 0.2,
                    cost_group: None,
                    stage: 1,
                },
                QuadTerm {
                    var_i: "ctrl_secondary".to_string(),
                    var_j: "ctrl_secondary".to_string(),
                    value: 0.5,
                    cost_group: None,
                    stage: 2,
                },
            ],
            constraints: vec![ConstraintSpec {
                id: "lin_obs_floor".to_string(),
                lower: rhs_lo,
                upper: 2.0,
                entries: vec![
                    SparseEntry {
                        var_id: "ctrl_primary".to_string(),
                        value: slope0,
                    },
                    SparseEntry {
                        var_id: "ctrl_secondary".to_string(),
                        value: 0.5,
                    },
                ],
                is_soft: false,
                slack_group_upper: None,
                slack_group_lower: None,
                stage: 1,
            }],
        }
    }

    pub fn run_cycle(
        &self,
        solver: &dyn OptimizationSolver,
        snapshot_id: &str,
        config: &SolveConfig,
    ) -> (CycleOutput, usize) {
        let fb = HoldRefFallback;
        let runner = ControlCycleRunner::new(solver, self, &fb);
        let mut x0_hat = 0.0;
        let mut last: Option<CycleOutput> = None;

        for iter in 1..=self.max_relinearize_iters {
            let snap = self.linearize(snapshot_id, x0_hat);
            let path = if iter == 1 {
                ExecutionPath::Normal
            } else {
                ExecutionPath::Relinearize
            };
            let out = runner.execute_with_path(&snap, config, path);
            if out.audit.status == SolveStatus::Optimal {
                return (out, iter);
            }
            if let Some(&x0_next) = out.outcome.values.get("ctrl_primary") {
                x0_hat = x0_next;
            }
            last = Some(out);
        }

        (
            last.expect("max_relinearize_iters >= 1"),
            self.max_relinearize_iters,
        )
    }
}

impl OutcomeVerifier for SequentialCtrlAdapter {
    fn verify(
        &self,
        _snapshot: &OptimizationSnapshot,
        outcome: &SolveOutcome,
    ) -> Result<f64, VerifyFailure> {
        let x0 = outcome.values.get("ctrl_primary").copied().unwrap_or(0.0);
        let x1 = outcome.values.get("ctrl_secondary").copied().unwrap_or(0.0);
        let y_actual = x0 + 0.5 * x1 + self.nonlinear_coeff * x0 * x0;
        let violation = (self.target_obs - y_actual).max(0.0);
        if violation > self.verify_tol {
            Err(VerifyFailure {
                max_error: violation,
                message: format!(
                    "nonlinear output {y_actual:.6} below target {:.6} (violation={violation:.6})",
                    self.target_obs
                ),
            })
        } else {
            Ok(violation)
        }
    }
}
