use std::path::PathBuf;

use optir_core::{
    ClarabelSolver, ConstraintSpec, OptimizationSnapshot, OptimizationSolver, ProblemClass,
    QuadTerm, ReasonCode, SolveConfig, SolveOutcome, SolveStatus, SparseEntry, VariableSpec,
};
use optir_runtime::{
    AllocationAdapter, ControlCycleRunner, ExecutionPath, HoldRefFallback, IsolatedProcessSolver,
    OutcomeVerifier, SequentialCtrlAdapter, VerifyFailure,
};

struct AlwaysFailVerifier;

impl OutcomeVerifier for AlwaysFailVerifier {
    fn verify(
        &self,
        _snapshot: &OptimizationSnapshot,
        _outcome: &SolveOutcome,
    ) -> Result<f64, VerifyFailure> {
        Err(VerifyFailure {
            max_error: 0.123,
            message: "injected VERIFY_NG fault".to_string(),
        })
    }
}

fn worker_bin() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_optir-worker"))
}

#[test]
fn in_process_and_isolated_process_produce_equivalent_outcomes() {
    let adapter = AllocationAdapter::default();
    let snap = adapter.build_snapshot("alloc_parity");
    let cfg = SolveConfig {
        deterministic_mode: true,
        ..SolveConfig::default()
    };

    let in_proc = ClarabelSolver;
    let isolated = IsolatedProcessSolver::new(worker_bin());

    let out_a = in_proc.solve(&snap, &cfg);
    let out_b = isolated.solve(&snap, &cfg);

    assert_eq!(out_a.status, SolveStatus::Optimal);
    assert_eq!(out_b.status, SolveStatus::Optimal);
    assert_eq!(out_a.config_hash, out_b.config_hash);
    assert_eq!(out_a.iterations, out_b.iterations);
    for (k, va) in &out_a.values {
        let vb = out_b.values[k];
        assert!(
            (va - vb).abs() < 1e-12,
            "mismatch on {k}: in_proc={va}, isolated={vb}"
        );
    }
}

#[test]
fn isolated_process_enforces_wall_clock_timeout_without_crashing_parent() {
    let adapter = AllocationAdapter::default();
    let snap = adapter.build_snapshot("timeout_fault");
    let cfg = SolveConfig {
        deterministic_mode: false,
        budget_ms: 20,
        ..SolveConfig::default()
    };

    // Simulate a hung worker process over the same stdin/stdout pipe IPC boundary.
    let hung_solver = IsolatedProcessSolver::with_args(
        PathBuf::from("/bin/sh"),
        vec!["-c".to_string(), "sleep 5".to_string()],
        30,
    );
    let out = hung_solver.solve(&snap, &cfg);
    assert_eq!(out.status, SolveStatus::Fallback);
    assert_eq!(out.reason_code, ReasonCode::Timeout);
    assert!(out.solve_time_ms < 2000.0);
}

#[test]
fn isolated_process_survives_worker_crash() {
    let adapter = AllocationAdapter::default();
    let snap = adapter.build_snapshot("crash_fault");
    let cfg = SolveConfig {
        deterministic_mode: false,
        budget_ms: 50,
        ..SolveConfig::default()
    };

    let crash_solver = IsolatedProcessSolver::with_args(
        PathBuf::from("/bin/sh"),
        vec!["-c".to_string(), "exit 42".to_string()],
        200,
    );
    let out = crash_solver.solve(&snap, &cfg);
    assert_eq!(out.status, SolveStatus::Fallback);
    assert_eq!(out.reason_code, ReasonCode::Numerical);
}

#[test]
fn verifier_ng_cannot_bypass_and_triggers_deterministic_fallback() {
    let adapter = AllocationAdapter::default();
    let snap = adapter.build_snapshot("verify_ng_inject");
    let cfg = SolveConfig {
        deterministic_mode: true,
        ..SolveConfig::default()
    };

    let solver = ClarabelSolver;
    let verifier = AlwaysFailVerifier;
    let fallback = HoldRefFallback;
    let runner = ControlCycleRunner::new(&solver, &verifier, &fallback);
    let cycle = runner.execute(&snap, &cfg);

    assert_eq!(cycle.outcome.status, SolveStatus::Fallback);
    assert_eq!(cycle.outcome.reason_code, ReasonCode::VerifyNg);
    assert_eq!(cycle.audit.execution_path, ExecutionPath::Fallback);
    assert_eq!(cycle.audit.reason_code, ReasonCode::VerifyNg);
    assert_eq!(cycle.audit.verifier_error, Some(0.123));
    for v in &snap.variables {
        assert_eq!(cycle.commands[&v.id], v.x_ref);
    }
}

#[test]
fn two_generic_adapters_pass_with_zero_core_diff() {
    let solver = IsolatedProcessSolver::new(worker_bin());
    let cfg = SolveConfig {
        deterministic_mode: true,
        ..SolveConfig::default()
    };

    // Pattern 1: multi-variable allocation QP
    let alloc = AllocationAdapter::default();
    let alloc_snap = alloc.build_snapshot("alloc_cycle");
    let alloc_out = alloc.run_cycle(&solver, &alloc_snap, &cfg);
    assert_eq!(alloc_out.audit.status, SolveStatus::Optimal);
    assert_eq!(alloc_out.audit.execution_path, ExecutionPath::Normal);
    assert!(!alloc_out.audit.config_hash.is_empty());
    assert_eq!(alloc_out.audit.schema_version, "0.1");
    assert!(alloc_out.audit.verifier_error.is_some());

    // Pattern 2: sequential control with weak nonlinear outer relinearization
    let seq = SequentialCtrlAdapter::default();
    let (seq_out, iters) = seq.run_cycle(&solver, "seq_relinearize", &cfg);
    assert_eq!(seq_out.audit.status, SolveStatus::Optimal);
    assert!(
        iters >= 2,
        "expected negative curvature to trigger relinearization loop, got iters={iters}"
    );
    assert_eq!(seq_out.audit.execution_path, ExecutionPath::Relinearize);
    assert!(seq_out.audit.verifier_error.unwrap() <= seq.verify_tol);
}

#[test]
fn ipc_round_trips_unbounded_infinity_bounds() {
    let solver = IsolatedProcessSolver::new(worker_bin());
    let cfg = SolveConfig {
        deterministic_mode: true,
        ..SolveConfig::default()
    };
    let snap = OptimizationSnapshot {
        schema_version: "0.1".to_string(),
        snapshot_id: "ipc_unbounded".to_string(),
        problem_class: ProblemClass::Qp,
        variables: vec![VariableSpec {
            id: "x".to_string(),
            lower: f64::NEG_INFINITY,
            upper: f64::INFINITY,
            x_ref: 0.0,
            linear_cost: -2.0,
            cost_group: None,
            change_penalty_group: None,
            stage: 1,
        }],
        quad_terms: vec![QuadTerm {
            var_i: "x".to_string(),
            var_j: "x".to_string(),
            value: 2.0,
            cost_group: None,
            stage: 1,
        }],
        constraints: vec![ConstraintSpec {
            id: "one_sided".to_string(),
            lower: f64::NEG_INFINITY,
            upper: 0.5,
            entries: vec![SparseEntry {
                var_id: "x".to_string(),
                value: 1.0,
            }],
            is_soft: false,
            slack_group_upper: None,
            slack_group_lower: None,
            stage: 1,
        }],
    };
    let out = solver.solve(&snap, &cfg);
    assert_eq!(out.status, SolveStatus::Optimal);
    assert!((out.values["x"] - 0.5).abs() < 1e-5);
}
