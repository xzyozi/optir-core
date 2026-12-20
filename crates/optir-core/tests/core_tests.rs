use std::collections::BTreeMap;

use optir_core::{
    ClarabelSolver, ConstraintSpec, OptimizationSnapshot, OptimizationSolver, ProblemClass,
    QuadTerm, ReasonCode, SolveConfig, SolveStatus, SparseEntry, VariableSpec,
};

fn simple_qp_snapshot() -> OptimizationSnapshot {
    OptimizationSnapshot {
        schema_version: "0.1".to_string(),
        snapshot_id: "unit_simple_qp".to_string(),
        problem_class: ProblemClass::Qp,
        variables: vec![
            VariableSpec {
                id: "u0".to_string(),
                lower: -1.0,
                upper: 1.0,
                x_ref: 0.0,
                linear_cost: -1.0,
                cost_group: Some("lin".to_string()),
                change_penalty_group: Some("chg".to_string()),
                stage: 1,
            },
            VariableSpec {
                id: "u1".to_string(),
                lower: -1.0,
                upper: 1.0,
                x_ref: 0.0,
                linear_cost: -0.5,
                cost_group: Some("lin".to_string()),
                change_penalty_group: Some("chg".to_string()),
                stage: 1,
            },
        ],
        quad_terms: vec![
            QuadTerm {
                var_i: "u0".to_string(),
                var_j: "u0".to_string(),
                value: 2.0,
                cost_group: None,
                stage: 1,
            },
            QuadTerm {
                var_i: "u1".to_string(),
                var_j: "u1".to_string(),
                value: 2.0,
                cost_group: None,
                stage: 1,
            },
            QuadTerm {
                var_i: "u0".to_string(),
                var_j: "u1".to_string(),
                value: 0.4,
                cost_group: None,
                stage: 1,
            },
        ],
        constraints: vec![ConstraintSpec {
            id: "sum_cap".to_string(),
            lower: -1.0,
            upper: 0.5,
            entries: vec![
                SparseEntry {
                    var_id: "u0".to_string(),
                    value: 1.0,
                },
                SparseEntry {
                    var_id: "u1".to_string(),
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

#[test]
fn rejects_non_finite_and_unsupported_schema() {
    let solver = ClarabelSolver;
    let cfg = SolveConfig::default();

    let mut bad_schema = simple_qp_snapshot();
    bad_schema.schema_version = "99.0".to_string();
    let out_schema = solver.solve(&bad_schema, &cfg);
    assert_eq!(out_schema.status, SolveStatus::Fallback);
    assert_eq!(out_schema.reason_code, ReasonCode::UnsupportedSchema);

    let mut bad_nan = simple_qp_snapshot();
    bad_nan.variables[0].linear_cost = f64::NAN;
    let out_nan = solver.solve(&bad_nan, &cfg);
    assert_eq!(out_nan.status, SolveStatus::Fallback);
    assert_eq!(out_nan.reason_code, ReasonCode::InvalidInput);
}

#[test]
fn deterministic_mode_is_bitwise_reproducible() {
    let solver = ClarabelSolver;
    let snap = simple_qp_snapshot();
    let mut cfg = SolveConfig {
        deterministic_mode: true,
        ..SolveConfig::default()
    };
    cfg.group_weights.insert("chg".to_string(), 0.25);

    let a = solver.solve(&snap, &cfg);
    let b = solver.solve(&snap, &cfg);
    assert_eq!(a.status, SolveStatus::Optimal);
    assert_eq!(a.values, b.values);
    assert_eq!(a.constraint_duals, b.constraint_duals);
    assert_eq!(a.config_hash, b.config_hash);
}

#[test]
fn external_config_changes_behavior_without_modifying_snapshot() {
    let solver = ClarabelSolver;
    let snap = simple_qp_snapshot();

    let base_cfg = SolveConfig::default();
    let out_base = solver.solve(&snap, &base_cfg);
    assert_eq!(out_base.status, SolveStatus::Optimal);

    let mut damped_cfg = SolveConfig {
        default_change_penalty: 10.0,
        ..SolveConfig::default()
    };
    damped_cfg.ramp_limits.insert("chg".to_string(), 0.10);
    let out_damped = solver.solve(&snap, &damped_cfg);
    assert_eq!(out_damped.status, SolveStatus::Optimal);
    assert!(out_damped.values["u0"].abs() <= 0.10 + 1e-6);
    assert_ne!(out_base.config_hash, out_damped.config_hash);
}

#[test]
fn soft_constraint_splits_upper_and_lower_slack() {
    let solver = ClarabelSolver;
    let snap = OptimizationSnapshot {
        schema_version: "0.1".to_string(),
        snapshot_id: "soft_test".to_string(),
        problem_class: ProblemClass::Qp,
        variables: vec![VariableSpec {
            id: "x".to_string(),
            lower: 1.5,
            upper: 2.0,
            x_ref: 0.0,
            linear_cost: 1.0,
            cost_group: None,
            change_penalty_group: None,
            stage: 1,
        }],
        quad_terms: vec![],
        constraints: vec![ConstraintSpec {
            id: "soft_band".to_string(),
            lower: 0.0,
            upper: 1.0,
            entries: vec![SparseEntry {
                var_id: "x".to_string(),
                value: 1.0,
            }],
            is_soft: true,
            slack_group_upper: Some("s_up".to_string()),
            slack_group_lower: Some("s_lo".to_string()),
            stage: 1,
        }],
    };
    let out = solver.solve(&snap, &SolveConfig::default());
    assert_eq!(out.status, SolveStatus::Optimal);
    assert!((out.values["x"] - 1.5).abs() < 1e-5);
    assert!((out.slacks["soft_band"].upper - 0.5).abs() < 1e-5);
    assert!(out.slacks["soft_band"].lower.abs() < 1e-6);
}

#[test]
fn lexicographic_stages_preserve_priority_over_secondary_cost() {
    let solver = ClarabelSolver;
    // Stage 1: minimize primary_effort (x0), subject to x0 + x1 >= 1.0.
    // Stage 2: minimize secondary cost (10 * x1), while preserving Stage 1 optimal x0 == 0.
    let snap = OptimizationSnapshot {
        schema_version: "0.1".to_string(),
        snapshot_id: "lex_test".to_string(),
        problem_class: ProblemClass::Lp,
        variables: vec![
            VariableSpec {
                id: "x0".to_string(),
                lower: 0.0,
                upper: 2.0,
                x_ref: 0.0,
                linear_cost: 1.0,
                cost_group: None,
                change_penalty_group: None,
                stage: 1,
            },
            VariableSpec {
                id: "x1".to_string(),
                lower: 0.0,
                upper: 2.0,
                x_ref: 0.0,
                linear_cost: 10.0,
                cost_group: None,
                change_penalty_group: None,
                stage: 2,
            },
        ],
        quad_terms: vec![],
        constraints: vec![ConstraintSpec {
            id: "demand".to_string(),
            lower: 1.0,
            upper: 2.0,
            entries: vec![
                SparseEntry {
                    var_id: "x0".to_string(),
                    value: 1.0,
                },
                SparseEntry {
                    var_id: "x1".to_string(),
                    value: 1.0,
                },
            ],
            is_soft: false,
            slack_group_upper: None,
            slack_group_lower: None,
            stage: 1,
        }],
    };
    let out = solver.solve(&snap, &SolveConfig::default());
    assert_eq!(out.status, SolveStatus::Optimal);
    assert_eq!(out.objective_by_stage.len(), 2);
    assert!(
        out.values["x0"].abs() < 1e-4,
        "Stage 1 must keep x0 near 0: {:?}",
        out.values
    );
    assert!((out.values["x1"] - 1.0).abs() < 1e-4);
}

#[test]
fn max_iter_limit_triggers_deterministic_fallback() {
    let solver = ClarabelSolver;
    let snap = simple_qp_snapshot();
    let cfg = SolveConfig {
        max_iters: 1,
        deterministic_mode: true,
        group_weights: BTreeMap::new(),
        ..SolveConfig::default()
    };
    let out = solver.solve(&snap, &cfg);
    assert_eq!(out.status, SolveStatus::Fallback);
    assert_eq!(out.reason_code, ReasonCode::MaxIter);
}

#[test]
fn budget_ms_zero_triggers_timeout_fallback() {
    let solver = ClarabelSolver;
    let snap = simple_qp_snapshot();
    let cfg = SolveConfig {
        deterministic_mode: false,
        budget_ms: 0,
        ..SolveConfig::default()
    };
    let out = solver.solve(&snap, &cfg);
    assert_eq!(out.status, SolveStatus::Fallback);
    assert_eq!(out.reason_code, ReasonCode::Timeout);
}

#[test]
fn lexicographic_slack_locks_with_default_tol_for_linear_and_quad_stage1() {
    let solver = ClarabelSolver;
    let snap = OptimizationSnapshot {
        schema_version: "0.1".to_string(),
        snapshot_id: "lex_slack_lock".to_string(),
        problem_class: ProblemClass::Qp,
        variables: vec![
            VariableSpec {
                id: "x0".to_string(),
                lower: 0.0,
                upper: 2.0,
                x_ref: 0.0,
                linear_cost: 0.0,
                cost_group: None,
                change_penalty_group: None,
                stage: 2,
            },
            VariableSpec {
                id: "x1".to_string(),
                lower: 0.0,
                upper: 0.4,
                x_ref: 0.0,
                linear_cost: 1.0,
                cost_group: None,
                change_penalty_group: None,
                stage: 2,
            },
        ],
        quad_terms: vec![
            QuadTerm {
                var_i: "x0".to_string(),
                var_j: "x0".to_string(),
                value: 1.0,
                cost_group: None,
                stage: 2,
            },
            QuadTerm {
                var_i: "x1".to_string(),
                var_j: "x1".to_string(),
                value: 1.0,
                cost_group: None,
                stage: 2,
            },
        ],
        constraints: vec![
            ConstraintSpec {
                id: "hard_sum".to_string(),
                lower: 1.2,
                upper: 2.0,
                entries: vec![
                    SparseEntry {
                        var_id: "x0".to_string(),
                        value: 1.0,
                    },
                    SparseEntry {
                        var_id: "x1".to_string(),
                        value: 1.0,
                    },
                ],
                is_soft: false,
                slack_group_upper: None,
                slack_group_lower: None,
                stage: 1,
            },
            ConstraintSpec {
                id: "soft_cap_x0".to_string(),
                lower: 0.0,
                upper: 0.3,
                entries: vec![SparseEntry {
                    var_id: "x0".to_string(),
                    value: 1.0,
                }],
                is_soft: true,
                slack_group_upper: None,
                slack_group_lower: None,
                stage: 1,
            },
        ],
    };

    for slack_quad_weight in [0.0, 100.0] {
        let cfg = SolveConfig {
            deterministic_mode: true,
            default_slack_weight: 10.0,
            slack_quad_weight,
            ..SolveConfig::default()
        };
        let out = solver.solve(&snap, &cfg);
        assert_eq!(out.status, SolveStatus::Optimal);
        assert!((out.slacks["soft_cap_x0"].upper - 0.5).abs() < 1e-4);
    }
}

#[test]
fn tiny_linear_signal_does_not_trigger_weight_ratio_noise() {
    let solver = ClarabelSolver;
    let mut quiet = simple_qp_snapshot();
    quiet.variables[0].linear_cost = -0.0005;
    // Near-zero off-diagonal correlation must not trigger LARGE_WEIGHT_RATIO (#19).
    quiet.quad_terms[2].value = 0.0005;
    quiet.constraints[0].is_soft = true;
    let cfg = SolveConfig {
        deterministic_mode: true,
        default_slack_weight: 50.0,
        ..SolveConfig::default()
    };
    let out_quiet = solver.solve(&quiet, &cfg);
    assert_eq!(out_quiet.status, SolveStatus::Optimal);
    assert!(
        !out_quiet
            .diagnostics
            .warnings
            .iter()
            .any(|w| w.code == "LARGE_WEIGHT_RATIO"),
        "quiet linear signal should not emit LARGE_WEIGHT_RATIO: {:?}",
        out_quiet.diagnostics.warnings
    );

    // Genuine extreme ratio between normal-scale weights must still warn.
    let mut extreme = simple_qp_snapshot();
    extreme.variables[0].linear_cost = -1.0;
    extreme.variables[1].linear_cost = -1e5;
    let out_extreme = solver.solve(&extreme, &cfg);
    assert!(out_extreme
        .diagnostics
        .warnings
        .iter()
        .any(|w| w.code == "LARGE_WEIGHT_RATIO"));
}
