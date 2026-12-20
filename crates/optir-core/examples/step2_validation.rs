use std::collections::BTreeMap;

use optir_core::{
    ActiveKind, ClarabelSolver, ConstraintSpec, OptimizationSnapshot, OptimizationSolver,
    ProblemClass, QuadTerm, ReasonCode, SolveConfig, SolveStatus, SparseEntry, VariableSpec,
};

struct SplitMix64(u64);

impl SplitMix64 {
    fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e3779b97f4a7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
        z ^ (z >> 31)
    }

    fn next_f64(&mut self) -> f64 {
        // Uniform in [0, 1)
        (self.next_u64() >> 11) as f64 / (1u64 << 53) as f64
    }

    fn range(&mut self, lo: f64, hi: f64) -> f64 {
        lo + (hi - lo) * self.next_f64()
    }
}

fn percentile(vals: &mut [f64], p: f64) -> f64 {
    vals.sort_by(|a, b| a.total_cmp(b));
    let idx = ((vals.len() - 1) as f64 * p).round() as usize;
    vals[idx.min(vals.len() - 1)]
}

fn exp1_active_constraint_sweep() {
    println!("## Experiment 1: active_constraints threshold sweep (#8)");
    let solver = ClarabelSolver;
    // x0 >= 0.5 is binding (dual != 0).
    // x0 + x1 <= 1.5 with x0=0.5, x1=1.0 is redundant boundary (primal gap ~0, dual ~0)
    // soft_band: x0 <= 0.2 is soft violated (U ~ 0.3)
    // loose_band: x0 + x1 <= 5.0 is inactive
    let snap = OptimizationSnapshot {
        schema_version: "0.1".to_string(),
        snapshot_id: "exp1_active_degenerate".to_string(),
        problem_class: ProblemClass::Qp,
        variables: vec![
            VariableSpec {
                id: "x0".to_string(),
                lower: 0.0,
                upper: 2.0,
                x_ref: 0.0,
                linear_cost: 2.0,
                cost_group: None,
                change_penalty_group: None,
                stage: 1,
            },
            VariableSpec {
                id: "x1".to_string(),
                lower: 0.0,
                upper: 1.0,
                x_ref: 0.0,
                linear_cost: -1.0,
                cost_group: None,
                change_penalty_group: None,
                stage: 1,
            },
        ],
        quad_terms: vec![
            QuadTerm {
                var_i: "x0".to_string(),
                var_j: "x0".to_string(),
                value: 1.0,
                cost_group: None,
                stage: 1,
            },
            QuadTerm {
                var_i: "x1".to_string(),
                var_j: "x1".to_string(),
                value: 0.5,
                cost_group: None,
                stage: 1,
            },
        ],
        constraints: vec![
            ConstraintSpec {
                id: "binding_lower".to_string(),
                lower: 0.5,
                upper: 2.0,
                entries: vec![SparseEntry {
                    var_id: "x0".to_string(),
                    value: 1.0,
                }],
                is_soft: false,
                slack_group_upper: None,
                slack_group_lower: None,
                stage: 1,
            },
            ConstraintSpec {
                id: "redundant_touch".to_string(),
                lower: 0.0,
                upper: 1.5,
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
                id: "soft_violated".to_string(),
                lower: 0.0,
                upper: 0.2,
                entries: vec![SparseEntry {
                    var_id: "x0".to_string(),
                    value: 1.0,
                }],
                is_soft: true,
                slack_group_upper: None,
                slack_group_lower: None,
                stage: 1,
            },
            ConstraintSpec {
                id: "inactive_loose".to_string(),
                lower: 0.0,
                upper: 5.0,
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
        ],
    };

    let base_out = solver.solve(
        &snap,
        &SolveConfig {
            deterministic_mode: true,
            default_slack_weight: 1.0,
            slack_quad_weight: 0.0,
            ..SolveConfig::default()
        },
    );
    println!("### Case 1A: Degenerate primal vertex (IPM analytic center dual split)");
    println!("Raw duals: {:?}", base_out.constraint_duals);
    println!("Raw slacks: {:?}", base_out.slacks);
    println!("| active_primal_tol | active_dual_tol | active_ids (kind) |");
    println!("| ---: | ---: | :--- |");
    for tol in [1e-10, 1e-8, 1e-6, 1e-4] {
        let cfg = SolveConfig {
            deterministic_mode: true,
            default_slack_weight: 1.0,
            slack_quad_weight: 0.0,
            active_primal_tol: tol,
            active_dual_tol: tol,
            ..SolveConfig::default()
        };
        let out = solver.solve(&snap, &cfg);
        let summary: Vec<String> = out
            .active_constraints
            .iter()
            .map(|a| format!("{}({:?})", a.id, a.kind))
            .collect();
        println!("| {tol:.0e} | {tol:.0e} | {} |", summary.join(", "));
    }

    // Case 1B: Non-degenerate touching constraint with truly zero dual.
    // x0 fixed by binding_lower x0 >= 0.5 (d/dx0 > 0); x1 has unconstrained min at x1 = 1.0
    // (linear_cost = -0.5, q = 0.5 => grad = -0.5 + 0.5*1.0 = 0), x1 upper = 2.0 (inactive).
    // x0 + x1 <= 1.5 touches at (0.5, 1.0) with zero marginal value (dual ~ 0).
    let mut snap_zero_dual = snap.clone();
    snap_zero_dual.snapshot_id = "exp1_zero_dual_touch".to_string();
    snap_zero_dual.variables[1].upper = 2.0;
    snap_zero_dual.variables[1].linear_cost = -0.5;
    snap_zero_dual
        .constraints
        .retain(|c| c.id != "soft_violated");

    let zd_base = solver.solve(
        &snap_zero_dual,
        &SolveConfig {
            deterministic_mode: true,
            ..SolveConfig::default()
        },
    );
    println!("\n### Case 1B: Non-degenerate zero-dual touching constraint");
    println!(
        "Values: {:?}, Raw duals: {:?}",
        zd_base.values, zd_base.constraint_duals
    );
    println!("| active_primal_tol | active_dual_tol | active_ids (kind) |");
    println!("| ---: | ---: | :--- |");
    for tol in [1e-10, 1e-8, 1e-6, 1e-4] {
        let cfg = SolveConfig {
            deterministic_mode: true,
            active_primal_tol: tol,
            active_dual_tol: tol,
            ..SolveConfig::default()
        };
        let out = solver.solve(&snap_zero_dual, &cfg);
        let summary: Vec<String> = out
            .active_constraints
            .iter()
            .map(|a| format!("{}({:?})", a.id, a.kind))
            .collect();
        println!("| {tol:.0e} | {tol:.0e} | {} |", summary.join(", "));
    }
    println!();
    let _ = ActiveKind::Lower;
}

fn exp2_lexicographic_eps_sweep() {
    println!("## Experiment 2: lexicographic eps_lex & slack_quad_weight sweep (#9)");
    let solver = ClarabelSolver;

    // Case A: Stage 1 is quadratic (diagonal QP: slack_quad_weight > 0), Stage 2 is secondary cost.
    let snap_quad_s1 = OptimizationSnapshot {
        schema_version: "0.1".to_string(),
        snapshot_id: "exp2_quad_stage1".to_string(),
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

    println!("### Case A: Stage 1 has quadratic slack penalty (slack_quad_weight=100.0)");
    println!("| stage_abs_tol | stage_rel_tol | status | reason | s1_obj | s2_obj | slack_u | iters | primal_res |");
    println!("| ---: | ---: | :--- | :--- | ---: | ---: | ---: | ---: | ---: |");
    for (abs_t, rel_t) in [
        (0.0, 0.0),
        (1e-10, 1e-10),
        (1e-8, 1e-8),
        (1e-6, 1e-5),
        (1e-4, 1e-4),
    ] {
        let cfg = SolveConfig {
            deterministic_mode: true,
            stage_abs_tol: abs_t,
            stage_rel_tol: rel_t,
            default_slack_weight: 10.0,
            slack_quad_weight: 100.0,
            ..SolveConfig::default()
        };
        let out = solver.solve(&snap_quad_s1, &cfg);
        let s1 = out
            .objective_by_stage
            .first()
            .map_or(f64::NAN, |s| s.objective);
        let s2 = out
            .objective_by_stage
            .get(1)
            .map_or(f64::NAN, |s| s.objective);
        let su = out.slacks.get("soft_cap_x0").map_or(f64::NAN, |s| s.upper);
        println!(
            "| {abs_t:.0e} | {rel_t:.0e} | {:?} | {:?} | {:.6} | {:.6} | {:.6} | {} | {:.2e} |",
            out.status,
            out.reason_code,
            s1,
            s2,
            su,
            out.iterations,
            out.diagnostics.primal_residual
        );
    }

    println!("\n### Case B: Stage 1 linear-only slack penalty (slack_quad_weight=0.0)");
    println!("| stage_abs_tol | stage_rel_tol | status | reason | s1_obj | s2_obj | slack_u | iters | primal_res |");
    println!("| ---: | ---: | :--- | :--- | ---: | ---: | ---: | ---: | ---: |");
    for (abs_t, rel_t) in [
        (0.0, 0.0),
        (1e-10, 1e-10),
        (1e-8, 1e-8),
        (1e-6, 1e-5),
        (1e-4, 1e-4),
    ] {
        let cfg = SolveConfig {
            deterministic_mode: true,
            stage_abs_tol: abs_t,
            stage_rel_tol: rel_t,
            default_slack_weight: 10.0,
            slack_quad_weight: 0.0,
            ..SolveConfig::default()
        };
        let out = solver.solve(&snap_quad_s1, &cfg);
        let s1 = out
            .objective_by_stage
            .first()
            .map_or(f64::NAN, |s| s.objective);
        let s2 = out
            .objective_by_stage
            .get(1)
            .map_or(f64::NAN, |s| s.objective);
        let su = out.slacks.get("soft_cap_x0").map_or(f64::NAN, |s| s.upper);
        println!(
            "| {abs_t:.0e} | {rel_t:.0e} | {:?} | {:?} | {:.6} | {:.6} | {:.6} | {} | {:.2e} |",
            out.status,
            out.reason_code,
            s1,
            s2,
            su,
            out.iterations,
            out.diagnostics.primal_residual
        );
    }

    // Case C: Off-diagonal QP in Stage 1 (triggers STAGE_OFFDIAG_LINEARIZED).
    let snap_offdiag = OptimizationSnapshot {
        schema_version: "0.1".to_string(),
        snapshot_id: "exp2_offdiag_stage1".to_string(),
        problem_class: ProblemClass::Qp,
        variables: vec![
            VariableSpec {
                id: "x0".to_string(),
                lower: 0.0,
                upper: 2.0,
                x_ref: 0.0,
                linear_cost: -1.0,
                cost_group: None,
                change_penalty_group: None,
                stage: 1,
            },
            VariableSpec {
                id: "x1".to_string(),
                lower: 0.0,
                upper: 2.0,
                x_ref: 0.0,
                linear_cost: -1.0,
                cost_group: None,
                change_penalty_group: None,
                stage: 1,
            },
            VariableSpec {
                id: "x2".to_string(),
                lower: 0.0,
                upper: 2.0,
                x_ref: 0.0,
                linear_cost: 0.5,
                cost_group: None,
                change_penalty_group: None,
                stage: 2,
            },
        ],
        quad_terms: vec![
            QuadTerm {
                var_i: "x0".to_string(),
                var_j: "x0".to_string(),
                value: 2.0,
                cost_group: None,
                stage: 1,
            },
            QuadTerm {
                var_i: "x1".to_string(),
                var_j: "x1".to_string(),
                value: 2.0,
                cost_group: None,
                stage: 1,
            },
            QuadTerm {
                var_i: "x0".to_string(),
                var_j: "x1".to_string(),
                value: 1.0,
                cost_group: None,
                stage: 1,
            },
            QuadTerm {
                var_i: "x2".to_string(),
                var_j: "x2".to_string(),
                value: 1.0,
                cost_group: None,
                stage: 2,
            },
        ],
        constraints: vec![ConstraintSpec {
            id: "link".to_string(),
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
                SparseEntry {
                    var_id: "x2".to_string(),
                    value: 1.0,
                },
            ],
            is_soft: false,
            slack_group_upper: None,
            slack_group_lower: None,
            stage: 1,
        }],
    };
    println!("\n### Case C: Stage 1 off-diagonal QP (tangent linearization fallback)");
    println!("| stage_abs_tol | stage_rel_tol | status | reason | s1_obj | s1_after_s2 | s2_obj | x0 | x1 | warnings |");
    println!("| ---: | ---: | :--- | :--- | ---: | ---: | ---: | ---: | ---: | :--- |");
    for (abs_t, rel_t) in [(0.0, 0.0), (1e-8, 1e-8), (1e-6, 1e-5), (1e-4, 1e-4)] {
        let cfg = SolveConfig {
            deterministic_mode: true,
            stage_abs_tol: abs_t,
            stage_rel_tol: rel_t,
            ..SolveConfig::default()
        };
        let out = solver.solve(&snap_offdiag, &cfg);
        let s1 = out
            .objective_by_stage
            .first()
            .map_or(f64::NAN, |s| s.objective);
        let s2 = out
            .objective_by_stage
            .get(1)
            .map_or(f64::NAN, |s| s.objective);
        let x0 = out.values.get("x0").copied().unwrap_or(f64::NAN);
        let x1 = out.values.get("x1").copied().unwrap_or(f64::NAN);
        // Re-evaluate Stage 1 objective: -x0 - x1 + x0^2 + x1^2 + x0*x1
        let s1_after = -x0 - x1 + x0 * x0 + x1 * x1 + x0 * x1;
        let warns: Vec<&str> = out
            .diagnostics
            .warnings
            .iter()
            .map(|w| w.code.as_str())
            .collect();
        println!(
            "| {abs_t:.0e} | {rel_t:.0e} | {:?} | {:?} | {:.6} | {:.6} | {:.6} | {:.4} | {:.4} | {} |",
            out.status,
            out.reason_code,
            s1,
            s1_after,
            s2,
            x0,
            x1,
            warns.join(",")
        );
    }
    println!();
}

fn exp3_numerical_conditioning_sweep() {
    println!("## Experiment 3: numerical conditioning sweep (#10)");
    let solver = ClarabelSolver;

    println!("### 3A: Constraint coefficient range sweep");
    println!("| coeff_ratio | status | reason | iters | primal_res | warnings |");
    println!("| ---: | :--- | :--- | ---: | ---: | :--- |");
    for exp in [0, 2, 4, 5, 6, 8, 10, 12] {
        let scale = 10f64.powi(exp);
        let small = 1.0 / scale.sqrt();
        let big = scale.sqrt();
        let snap = OptimizationSnapshot {
            schema_version: "0.1".to_string(),
            snapshot_id: format!("cond_coeff_1e{exp}"),
            problem_class: ProblemClass::Qp,
            variables: vec![
                VariableSpec {
                    id: "u0".to_string(),
                    lower: -1.0,
                    upper: 1.0,
                    x_ref: 0.0,
                    linear_cost: -1.0,
                    cost_group: None,
                    change_penalty_group: None,
                    stage: 1,
                },
                VariableSpec {
                    id: "u1".to_string(),
                    lower: -1.0,
                    upper: 1.0,
                    x_ref: 0.0,
                    linear_cost: -0.5,
                    cost_group: None,
                    change_penalty_group: None,
                    stage: 1,
                },
            ],
            quad_terms: vec![
                QuadTerm {
                    var_i: "u0".to_string(),
                    var_j: "u0".to_string(),
                    value: 1.0,
                    cost_group: None,
                    stage: 1,
                },
                QuadTerm {
                    var_i: "u1".to_string(),
                    var_j: "u1".to_string(),
                    value: 1.0,
                    cost_group: None,
                    stage: 1,
                },
            ],
            constraints: vec![
                ConstraintSpec {
                    id: "c_big".to_string(),
                    lower: -big,
                    upper: 0.5 * big,
                    entries: vec![
                        SparseEntry {
                            var_id: "u0".to_string(),
                            value: big,
                        },
                        SparseEntry {
                            var_id: "u1".to_string(),
                            value: small,
                        },
                    ],
                    is_soft: false,
                    slack_group_upper: None,
                    slack_group_lower: None,
                    stage: 1,
                },
                ConstraintSpec {
                    id: "c_small".to_string(),
                    lower: -small,
                    upper: 0.8 * small,
                    entries: vec![SparseEntry {
                        var_id: "u1".to_string(),
                        value: small,
                    }],
                    is_soft: false,
                    slack_group_upper: None,
                    slack_group_lower: None,
                    stage: 1,
                },
            ],
        };
        let out = solver.solve(
            &snap,
            &SolveConfig {
                deterministic_mode: true,
                ..SolveConfig::default()
            },
        );
        let warns: Vec<&str> = out
            .diagnostics
            .warnings
            .iter()
            .map(|w| w.code.as_str())
            .collect();
        println!(
            "| 1e{exp} | {:?} | {:?} | {} | {:.2e} | {} |",
            out.status,
            out.reason_code,
            out.iterations,
            out.diagnostics.primal_residual,
            warns.join(",")
        );
    }

    println!("\n### 3B: Objective weight ratio sweep");
    println!("| weight_ratio | status | reason | iters | primal_res | warnings |");
    println!("| ---: | :--- | :--- | ---: | ---: | :--- |");
    for exp in [0, 2, 4, 5, 6, 8, 10] {
        let w = 10f64.powi(exp);
        let snap = OptimizationSnapshot {
            schema_version: "0.1".to_string(),
            snapshot_id: format!("cond_weight_1e{exp}"),
            problem_class: ProblemClass::Qp,
            variables: vec![
                VariableSpec {
                    id: "u0".to_string(),
                    lower: -1.0,
                    upper: 1.0,
                    x_ref: 0.0,
                    linear_cost: -1.0,
                    cost_group: None,
                    change_penalty_group: None,
                    stage: 1,
                },
                VariableSpec {
                    id: "u1".to_string(),
                    lower: -1.0,
                    upper: 1.0,
                    x_ref: 0.0,
                    linear_cost: -w,
                    cost_group: None,
                    change_penalty_group: None,
                    stage: 1,
                },
            ],
            quad_terms: vec![
                QuadTerm {
                    var_i: "u0".to_string(),
                    var_j: "u0".to_string(),
                    value: 1.0,
                    cost_group: None,
                    stage: 1,
                },
                QuadTerm {
                    var_i: "u1".to_string(),
                    var_j: "u1".to_string(),
                    value: w,
                    cost_group: None,
                    stage: 1,
                },
            ],
            constraints: vec![ConstraintSpec {
                id: "sum_c".to_string(),
                lower: -1.0,
                upper: 0.6,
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
        };
        let out = solver.solve(
            &snap,
            &SolveConfig {
                deterministic_mode: true,
                ..SolveConfig::default()
            },
        );
        let warns: Vec<&str> = out
            .diagnostics
            .warnings
            .iter()
            .map(|w| w.code.as_str())
            .collect();
        println!(
            "| 1e{exp} | {:?} | {:?} | {} | {:.2e} | {} |",
            out.status,
            out.reason_code,
            out.iterations,
            out.diagnostics.primal_residual,
            warns.join(",")
        );
    }

    println!("\n### 3C: Near-collinear constraint matrix (non-equilibratable)");
    println!("| delta | status | reason | iters | primal_res | u0 | u1 |");
    println!("| ---: | :--- | :--- | ---: | ---: | ---: | ---: |");
    for exp in [2, 4, 6, 8, 10, 12] {
        let delta = 10f64.powi(-exp);
        let snap = OptimizationSnapshot {
            schema_version: "0.1".to_string(),
            snapshot_id: format!("cond_collinear_1e-{exp}"),
            problem_class: ProblemClass::Lp,
            variables: vec![
                VariableSpec {
                    id: "u0".to_string(),
                    lower: -10.0,
                    upper: 10.0,
                    x_ref: 0.0,
                    linear_cost: -1.0,
                    cost_group: None,
                    change_penalty_group: None,
                    stage: 1,
                },
                VariableSpec {
                    id: "u1".to_string(),
                    lower: -10.0,
                    upper: 10.0,
                    x_ref: 0.0,
                    linear_cost: -1.0,
                    cost_group: None,
                    change_penalty_group: None,
                    stage: 1,
                },
            ],
            quad_terms: vec![],
            constraints: vec![
                ConstraintSpec {
                    id: "r1".to_string(),
                    lower: 1.0,
                    upper: 1.0,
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
                },
                ConstraintSpec {
                    id: "r2".to_string(),
                    lower: 1.0 + delta * 0.5,
                    upper: 1.0 + delta * 0.5,
                    entries: vec![
                        SparseEntry {
                            var_id: "u0".to_string(),
                            value: 1.0,
                        },
                        SparseEntry {
                            var_id: "u1".to_string(),
                            value: 1.0 + delta,
                        },
                    ],
                    is_soft: false,
                    slack_group_upper: None,
                    slack_group_lower: None,
                    stage: 1,
                },
            ],
        };
        let out = solver.solve(
            &snap,
            &SolveConfig {
                deterministic_mode: true,
                ..SolveConfig::default()
            },
        );
        let u0 = out.values.get("u0").copied().unwrap_or(f64::NAN);
        let u1 = out.values.get("u1").copied().unwrap_or(f64::NAN);
        println!(
            "| 1e-{exp} | {:?} | {:?} | {} | {:.2e} | {:.4} | {:.4} |",
            out.status, out.reason_code, out.iterations, out.diagnostics.primal_residual, u0, u1
        );
    }

    println!("\n### 3D: Tiny diagonal quadratic term sweep");
    println!("| diag_q | status | reason | iters | primal_res | warnings |");
    println!("| ---: | :--- | :--- | ---: | ---: | :--- |");
    for exp in [2, 4, 6, 8, 10, 12] {
        let qv = 10f64.powi(-exp);
        let snap = OptimizationSnapshot {
            schema_version: "0.1".to_string(),
            snapshot_id: format!("cond_tiny_q_1e-{exp}"),
            problem_class: ProblemClass::Qp,
            variables: vec![
                VariableSpec {
                    id: "u0".to_string(),
                    lower: -1.0,
                    upper: 1.0,
                    x_ref: 0.0,
                    linear_cost: -1.0,
                    cost_group: None,
                    change_penalty_group: None,
                    stage: 1,
                },
                VariableSpec {
                    id: "u1".to_string(),
                    lower: -1.0,
                    upper: 1.0,
                    x_ref: 0.0,
                    linear_cost: 0.0,
                    cost_group: None,
                    change_penalty_group: None,
                    stage: 1,
                },
            ],
            quad_terms: vec![
                QuadTerm {
                    var_i: "u0".to_string(),
                    var_j: "u0".to_string(),
                    value: qv,
                    cost_group: None,
                    stage: 1,
                },
                QuadTerm {
                    var_i: "u1".to_string(),
                    var_j: "u1".to_string(),
                    value: 1.0,
                    cost_group: None,
                    stage: 1,
                },
            ],
            constraints: vec![ConstraintSpec {
                id: "sum_c".to_string(),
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
        };
        let out = solver.solve(
            &snap,
            &SolveConfig {
                deterministic_mode: true,
                ..SolveConfig::default()
            },
        );
        let warns: Vec<&str> = out
            .diagnostics
            .warnings
            .iter()
            .map(|w| w.code.as_str())
            .collect();
        println!(
            "| 1e-{exp} | {:?} | {:?} | {} | {:.2e} | {} |",
            out.status,
            out.reason_code,
            out.iterations,
            out.diagnostics.primal_residual,
            warns.join(",")
        );
    }
    println!();
}

fn build_banded_qp(n: usize, seed: u64) -> OptimizationSnapshot {
    let mut rng = SplitMix64(seed);
    let variables: Vec<VariableSpec> = (0..n)
        .map(|i| VariableSpec {
            id: format!("x{i}"),
            lower: -0.5,
            upper: 0.5,
            x_ref: 0.0,
            linear_cost: rng.range(-0.3, 0.3),
            cost_group: Some("lin".to_string()),
            change_penalty_group: Some("chg".to_string()),
            stage: 1,
        })
        .collect();

    // Diagonally dominant symmetric banded PSD quadratic matrix
    let mut quad_terms = Vec::with_capacity(n * 2);
    for i in 0..n {
        quad_terms.push(QuadTerm {
            var_i: format!("x{i}"),
            var_j: format!("x{i}"),
            value: rng.range(1.0, 2.0),
            cost_group: Some("quad".to_string()),
            stage: 1,
        });
        if i + 1 < n {
            quad_terms.push(QuadTerm {
                var_i: format!("x{i}"),
                var_j: format!("x{}", i + 1),
                value: rng.range(-0.15, 0.15),
                cost_group: Some("quad".to_string()),
                stage: 1,
            });
        }
    }

    // Balance constraint + sparse group constraints (including 2 soft constraints)
    let mut constraints = Vec::new();
    constraints.push(ConstraintSpec {
        id: "global_balance".to_string(),
        lower: -0.1,
        upper: 0.1,
        entries: (0..n)
            .map(|i| SparseEntry {
                var_id: format!("x{i}"),
                value: 1.0,
            })
            .collect(),
        is_soft: false,
        slack_group_upper: None,
        slack_group_lower: None,
        stage: 1,
    });

    let group_count = (n / 5).max(2);
    for g in 0..group_count {
        let mut entries = Vec::new();
        for k in 0..5 {
            let idx = (g * 5 + k) % n;
            entries.push(SparseEntry {
                var_id: format!("x{idx}"),
                value: rng.range(0.5, 1.5),
            });
        }
        let is_soft = g < 2;
        constraints.push(ConstraintSpec {
            id: format!("grp_{g}"),
            lower: -0.8,
            upper: 0.8,
            entries,
            is_soft,
            slack_group_upper: if is_soft {
                Some("s_up".to_string())
            } else {
                None
            },
            slack_group_lower: if is_soft {
                Some("s_lo".to_string())
            } else {
                None
            },
            stage: 1,
        });
    }

    OptimizationSnapshot {
        schema_version: "0.1".to_string(),
        snapshot_id: format!("bench_n{n}_s{seed}"),
        problem_class: ProblemClass::Qp,
        variables,
        quad_terms,
        constraints,
    }
}

fn exp4_scale_and_determinism_benchmark() {
    println!("## Experiment 4: scale benchmark, determinism, and budget_ms check (#11)");
    let solver = ClarabelSolver;
    let cfg = SolveConfig {
        deterministic_mode: true,
        default_change_penalty: 0.5,
        default_slack_weight: 50.0,
        slack_quad_weight: 50.0,
        group_weights: BTreeMap::new(),
        ..SolveConfig::default()
    };

    println!("| n_vars | n_cons | trials | ok | p50_ms | p95_ms | p99_ms | avg_iters | max_res | bitwise_det |");
    println!("| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | :---: |");
    for n in [10, 50, 100, 200, 500, 1000] {
        let trials = 20;
        let mut times = Vec::with_capacity(trials);
        let mut ok_count = 0usize;
        let mut sum_iters = 0u64;
        let mut max_res = 0.0f64;
        let mut n_cons = 0usize;
        let mut all_det = true;

        for t in 0..trials {
            let snap = build_banded_qp(n, 1000 + t as u64);
            n_cons = snap.constraints.len();
            let out_a = solver.solve(&snap, &cfg);
            if t == 0 {
                let out_b = solver.solve(&snap, &cfg);
                if out_a.values != out_b.values
                    || out_a.constraint_duals != out_b.constraint_duals
                    || out_a.iterations != out_b.iterations
                {
                    all_det = false;
                }
            }
            if out_a.status == SolveStatus::Optimal {
                ok_count += 1;
            }
            times.push(out_a.solve_time_ms);
            sum_iters += u64::from(out_a.iterations);
            max_res = max_res.max(out_a.diagnostics.primal_residual);
        }

        let p50 = percentile(&mut times.clone(), 0.50);
        let p95 = percentile(&mut times.clone(), 0.95);
        let p99 = percentile(&mut times, 0.99);
        let avg_it = sum_iters as f64 / trials as f64;
        println!(
            "| {n} | {n_cons} | {trials} | {ok_count}/{trials} | {p50:.3} | {p95:.3} | {p99:.3} | {avg_it:.1} | {max_res:.2e} | {} |",
            if all_det { "YES" } else { "NO" }
        );
    }

    // Wall-clock budget_ms=0 check (N-02)
    let snap = build_banded_qp(100, 9999);
    let timeout_out = solver.solve(
        &snap,
        &SolveConfig {
            deterministic_mode: false,
            budget_ms: 0,
            ..SolveConfig::default()
        },
    );
    println!(
        "\nWall-clock budget_ms=0 test: status={:?}, reason_code={:?} (expected Fallback / Timeout={})",
        timeout_out.status,
        timeout_out.reason_code,
        timeout_out.reason_code == ReasonCode::Timeout
    );
}

fn main() {
    exp1_active_constraint_sweep();
    exp2_lexicographic_eps_sweep();
    exp3_numerical_conditioning_sweep();
    exp4_scale_and_determinism_benchmark();
}
