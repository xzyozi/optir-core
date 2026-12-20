use std::collections::{BTreeMap, BTreeSet};
use std::time::Instant;

use clarabel::algebra::CscMatrix;
use clarabel::solver::{
    DefaultSettings, DefaultSolver, IPSolver, NonnegativeConeT, SecondOrderConeT, SolverStatus,
    SupportedConeT, ZeroConeT,
};

use crate::config::SolveConfig;
use crate::diagnostics::{diagnose_snapshot, effective_var_bounds};
use crate::ir::{
    ActiveConstraint, ActiveKind, ConstraintSlack, DiagnosticWarning, DiagnosticsReport,
    OptimizationSnapshot, ProblemClass, ReasonCode, SolveOutcome, SolveStatus, StageObjective,
};

/// Solver port trait decoupling caller/core from concrete LP/QP backends.
pub trait OptimizationSolver {
    fn solve(&self, snapshot: &OptimizationSnapshot, config: &SolveConfig) -> SolveOutcome;
}

/// Deterministic Rust Clarabel conic interior-point backend for single-slice LP/QP.
#[derive(Debug, Default, Clone, Copy)]
pub struct ClarabelSolver;

impl OptimizationSolver for ClarabelSolver {
    fn solve(&self, snapshot: &OptimizationSnapshot, config: &SolveConfig) -> SolveOutcome {
        let start = Instant::now();
        let config_hash = config.canonical_hash();

        let mut diag = match diagnose_snapshot(snapshot, config) {
            Ok(report) => report,
            Err(fail) => {
                let mut report = fail.report;
                report.warnings.push(DiagnosticWarning {
                    code: "DIAGNOSTIC_REJECTED".to_string(),
                    message: fail.message,
                    metric: 0.0,
                });
                return fallback_outcome(
                    snapshot,
                    config_hash,
                    fail.reason_code,
                    report,
                    0,
                    start.elapsed().as_secs_f64() * 1000.0,
                );
            }
        };

        let n_vars = snapshot.variables.len();
        let mut var_idx: BTreeMap<&str, usize> = BTreeMap::new();
        for (idx, v) in snapshot.variables.iter().enumerate() {
            var_idx.insert(v.id.as_str(), idx);
        }

        // Allocate soft-constraint slack pairs (U_c, L_c) for each soft constraint.
        let mut soft_map: BTreeMap<usize, (usize, usize)> = BTreeMap::new();
        let mut next_col = n_vars;
        for (c_idx, c) in snapshot.constraints.iter().enumerate() {
            if c.is_soft {
                soft_map.insert(c_idx, (next_col, next_col + 1));
                next_col += 2;
            }
        }
        let total_cols = next_col;

        let stages = collect_stages(snapshot, config.max_stage);
        let base_constraints = build_base_rows(snapshot, config, &var_idx, &soft_map);

        let mut stage_locks: Vec<StageLock> = Vec::new();
        let mut objective_by_stage: Vec<StageObjective> = Vec::with_capacity(stages.len());
        let mut total_iters: u32 = 0;
        let mut last_solution: Option<(Vec<f64>, Vec<f64>)> = None;

        for &stage in &stages {
            if !config.deterministic_mode {
                let elapsed_ms = start.elapsed().as_secs_f64() * 1000.0;
                if elapsed_ms >= config.budget_ms as f64 {
                    return fallback_outcome(
                        snapshot,
                        config_hash,
                        ReasonCode::Timeout,
                        diag,
                        total_iters,
                        elapsed_ms,
                    );
                }
            }

            let stage_obj =
                build_stage_objective(snapshot, config, &var_idx, &soft_map, total_cols, stage);
            let (a_mat, b_vec, cones) =
                assemble_constraints(&base_constraints, &stage_locks, total_cols);

            let p_mat = build_csc_upper_p(total_cols, &stage_obj.p_entries);
            let settings = build_clarabel_settings(config, &start);

            let mut solver =
                match DefaultSolver::new(&p_mat, &stage_obj.q, &a_mat, &b_vec, &cones, settings) {
                    Ok(s) => s,
                    Err(_) => {
                        return fallback_outcome(
                            snapshot,
                            config_hash,
                            ReasonCode::Numerical,
                            diag,
                            total_iters,
                            start.elapsed().as_secs_f64() * 1000.0,
                        );
                    }
                };

            solver.solve();
            total_iters = total_iters.saturating_add(solver.solution.iterations);

            match map_clarabel_status(solver.solution.status) {
                Ok(()) => {}
                Err(reason) => {
                    return fallback_outcome(
                        snapshot,
                        config_hash,
                        reason,
                        diag,
                        total_iters,
                        start.elapsed().as_secs_f64() * 1000.0,
                    );
                }
            }

            let stage_val = stage_obj.evaluate(&solver.solution.x);
            objective_by_stage.push(StageObjective {
                stage,
                objective: stage_val,
            });

            if stage != *stages.last().unwrap_or(&stage) {
                let eps = config
                    .stage_abs_tol
                    .max(config.stage_rel_tol * stage_val.abs());
                let rhs = stage_val + eps - stage_obj.constant;
                if let Some(lock) =
                    StageLock::from_objective(&stage_obj, rhs, &solver.solution.x, &mut diag)
                {
                    stage_locks.push(lock);
                }
            }

            last_solution = Some((solver.solution.x.clone(), solver.solution.z.clone()));
        }

        let (x_sol, z_sol) = match last_solution {
            Some(pair) => pair,
            None => {
                return fallback_outcome(
                    snapshot,
                    config_hash,
                    ReasonCode::InvalidInput,
                    diag,
                    total_iters,
                    start.elapsed().as_secs_f64() * 1000.0,
                );
            }
        };

        // First-layer mathematical verification inside core (N-03).
        let max_primal_res = compute_primal_residual(snapshot, config, &var_idx, &soft_map, &x_sol);
        diag.primal_residual = max_primal_res;
        if !max_primal_res.is_finite() || max_primal_res > config.verify_primal_tol {
            diag.warnings.push(DiagnosticWarning {
                code: "CORE_VERIFY_RESIDUAL".to_string(),
                message: format!(
                    "core self-verification residual {max_primal_res:.3e} exceeds verify_primal_tol {:.3e}",
                    config.verify_primal_tol
                ),
                metric: max_primal_res,
            });
            return fallback_outcome(
                snapshot,
                config_hash,
                ReasonCode::VerifyNg,
                diag,
                total_iters,
                start.elapsed().as_secs_f64() * 1000.0,
            );
        }

        build_optimal_outcome(
            snapshot,
            config,
            config_hash,
            diag,
            &base_constraints.row_mapping,
            &soft_map,
            &x_sol,
            &z_sol,
            objective_by_stage,
            total_iters,
            start.elapsed().as_secs_f64() * 1000.0,
        )
    }
}

struct StageObjectiveData {
    p_entries: BTreeMap<(usize, usize), f64>,
    q: Vec<f64>,
    constant: f64,
}

impl StageObjectiveData {
    fn evaluate(&self, y: &[f64]) -> f64 {
        let mut val = self.constant;
        for (i, &qi) in self.q.iter().enumerate() {
            val += qi * y[i];
        }
        for (&(i, j), &pij) in &self.p_entries {
            if i == j {
                val += 0.5 * pij * y[i] * y[i];
            } else {
                val += pij * y[i] * y[j];
            }
        }
        val
    }
}

struct LinearRow {
    entries: Vec<(usize, f64)>,
    rhs: f64,
}

enum RowTag {
    ConstraintEqual(usize),
    ConstraintUpper(usize),
    ConstraintLower(usize),
    VarEqual(usize),
    VarUpper(usize),
    VarLower(usize),
    SlackNonneg,
}

struct RowMapping {
    zero_tags: Vec<RowTag>,
    nonneg_tags: Vec<RowTag>,
}

struct BaseRows {
    zero_rows: Vec<LinearRow>,
    nonneg_rows: Vec<LinearRow>,
    row_mapping: RowMapping,
}

enum StageLock {
    Linear(LinearRow),
    SocpDiag {
        /// Rows in Clarabel SecondOrderConeT(2 + diag_terms.len())
        rows: Vec<LinearRow>,
    },
}

impl StageLock {
    fn from_objective(
        obj: &StageObjectiveData,
        rhs: f64,
        x_star: &[f64],
        diag: &mut DiagnosticsReport,
    ) -> Option<Self> {
        let mut has_offdiag = false;
        let mut diag_terms: Vec<(usize, f64)> = Vec::new();
        for (&(i, j), &pij) in &obj.p_entries {
            if pij.abs() == 0.0 {
                continue;
            }
            if i == j && pij > 0.0 {
                diag_terms.push((i, pij));
            } else if i != j {
                has_offdiag = true;
            }
        }

        if has_offdiag {
            // Linearize smooth quadratic gradient at x_star when off-diagonal coupling exists across stages.
            diag.warnings.push(DiagnosticWarning {
                code: "STAGE_OFFDIAG_LINEARIZED".to_string(),
                message: "off-diagonal quadratic objective in prior stage locked via tangent bound"
                    .to_string(),
                metric: 1.0,
            });
            let mut grad = obj.q.clone();
            for (&(i, j), &pij) in &obj.p_entries {
                if i == j {
                    grad[i] += pij * x_star[i];
                } else {
                    grad[i] += pij * x_star[j];
                    grad[j] += pij * x_star[i];
                }
            }
            let grad_dot_x: f64 = grad.iter().zip(x_star.iter()).map(|(g, x)| g * x).sum();
            let eps = (rhs
                - obj
                    .q
                    .iter()
                    .zip(x_star.iter())
                    .map(|(q, x)| q * x)
                    .sum::<f64>())
            .max(1e-7);
            let entries: Vec<(usize, f64)> = grad
                .into_iter()
                .enumerate()
                .filter(|(_, v)| v.abs() > 0.0)
                .collect();
            return Some(StageLock::Linear(LinearRow {
                entries,
                rhs: grad_dot_x + eps,
            }));
        }

        if diag_terms.is_empty() {
            let entries: Vec<(usize, f64)> = obj
                .q
                .iter()
                .copied()
                .enumerate()
                .filter(|(_, v)| v.abs() > 0.0)
                .collect();
            if entries.is_empty() {
                return None;
            }
            return Some(StageLock::Linear(LinearRow { entries, rhs }));
        }

        // Exact SOCP epigraph for 0.5 * sum(d_i y_i^2) + q^T y <= rhs:
        // s_0 = 1 + rhs - q^T y, s_1 = 1 - rhs + q^T y, s_{2+k} = sqrt(2 * d_k) * y_k
        let q_pos: Vec<(usize, f64)> = obj
            .q
            .iter()
            .copied()
            .enumerate()
            .filter(|(_, v)| v.abs() > 0.0)
            .collect();
        let q_neg: Vec<(usize, f64)> = q_pos.iter().map(|&(i, v)| (i, -v)).collect();
        let mut rows = Vec::with_capacity(2 + diag_terms.len());
        rows.push(LinearRow {
            entries: q_pos,
            rhs: 1.0 + rhs,
        });
        rows.push(LinearRow {
            entries: q_neg,
            rhs: 1.0 - rhs,
        });
        for (idx, d_ii) in diag_terms {
            rows.push(LinearRow {
                entries: vec![(idx, -(2.0 * d_ii).sqrt())],
                rhs: 0.0,
            });
        }
        Some(StageLock::SocpDiag { rows })
    }
}

fn collect_stages(snapshot: &OptimizationSnapshot, max_stage: Option<u32>) -> Vec<u32> {
    let mut set = BTreeSet::new();
    for v in &snapshot.variables {
        set.insert(v.stage);
    }
    for q in &snapshot.quad_terms {
        set.insert(q.stage);
    }
    for c in &snapshot.constraints {
        set.insert(c.stage);
    }
    let filtered: Vec<u32> = set
        .into_iter()
        .filter(|&s| match max_stage {
            Some(m) => s <= m,
            None => true,
        })
        .collect();
    if filtered.is_empty() {
        vec![1]
    } else {
        filtered
    }
}

fn build_stage_objective(
    snapshot: &OptimizationSnapshot,
    config: &SolveConfig,
    var_idx: &BTreeMap<&str, usize>,
    soft_map: &BTreeMap<usize, (usize, usize)>,
    total_cols: usize,
    stage: u32,
) -> StageObjectiveData {
    let mut p_entries: BTreeMap<(usize, usize), f64> = BTreeMap::new();
    let mut q = vec![0.0_f64; total_cols];
    let mut constant = 0.0_f64;

    for (idx, v) in snapshot.variables.iter().enumerate() {
        if v.stage == stage {
            let scale = config.group_weight(v.cost_group.as_deref(), 1.0);
            q[idx] += v.linear_cost * scale;

            if let Some(chg_grp) = v.change_penalty_group.as_deref() {
                let w_chg = config.group_weight(Some(chg_grp), config.default_change_penalty);
                if w_chg > 0.0 && snapshot.problem_class == ProblemClass::Qp {
                    // 0.5 * w_chg * (x - x_ref)^2 = 0.5 * w_chg * x^2 - w_chg * x_ref * x + 0.5 * w_chg * x_ref^2
                    *p_entries.entry((idx, idx)).or_insert(0.0) += w_chg;
                    q[idx] -= w_chg * v.x_ref;
                    constant += 0.5 * w_chg * v.x_ref * v.x_ref;
                }
            }
        }
    }

    if snapshot.problem_class == ProblemClass::Qp {
        for qt in &snapshot.quad_terms {
            if qt.stage != stage {
                continue;
            }
            let i = var_idx[qt.var_i.as_str()];
            let j = var_idx[qt.var_j.as_str()];
            let (r, c) = if i <= j { (i, j) } else { (j, i) };
            let scale = config.group_weight(qt.cost_group.as_deref(), 1.0);
            let val = qt.value * scale;
            if val.abs() > 0.0 {
                *p_entries.entry((r, c)).or_insert(0.0) += val;
            }
        }
    }

    for (c_idx, c) in snapshot.constraints.iter().enumerate() {
        if !c.is_soft || c.stage != stage {
            continue;
        }
        if let Some(&(u_col, l_col)) = soft_map.get(&c_idx) {
            let wu =
                config.group_weight(c.slack_group_upper.as_deref(), config.default_slack_weight);
            let wl =
                config.group_weight(c.slack_group_lower.as_deref(), config.default_slack_weight);
            q[u_col] += wu;
            q[l_col] += wl;
            if config.slack_quad_weight > 0.0 {
                // 0.5 * (2 * slack_quad_weight) * (U^2 + L^2) = slack_quad_weight * (U^2 + L^2)
                let pq = 2.0 * config.slack_quad_weight;
                *p_entries.entry((u_col, u_col)).or_insert(0.0) += pq;
                *p_entries.entry((l_col, l_col)).or_insert(0.0) += pq;
            }
        }
    }

    StageObjectiveData {
        p_entries,
        q,
        constant,
    }
}

fn build_base_rows(
    snapshot: &OptimizationSnapshot,
    config: &SolveConfig,
    var_idx: &BTreeMap<&str, usize>,
    soft_map: &BTreeMap<usize, (usize, usize)>,
) -> BaseRows {
    let mut zero_rows = Vec::new();
    let mut zero_tags = Vec::new();
    let mut nonneg_rows = Vec::new();
    let mut nonneg_tags = Vec::new();

    for (c_idx, c) in snapshot.constraints.iter().enumerate() {
        let mut base_entries: Vec<(usize, f64)> = c
            .entries
            .iter()
            .filter(|e| e.value.abs() > 0.0)
            .map(|e| (var_idx[e.var_id.as_str()], e.value))
            .collect();
        base_entries.sort_by_key(|&(col, _)| col);

        if !c.is_soft {
            if (c.upper - c.lower).abs() == 0.0 && c.lower.is_finite() {
                zero_rows.push(LinearRow {
                    entries: base_entries,
                    rhs: c.lower,
                });
                zero_tags.push(RowTag::ConstraintEqual(c_idx));
            } else {
                if c.upper.is_finite() {
                    nonneg_rows.push(LinearRow {
                        entries: base_entries.clone(),
                        rhs: c.upper,
                    });
                    nonneg_tags.push(RowTag::ConstraintUpper(c_idx));
                }
                if c.lower.is_finite() {
                    let neg_entries = base_entries.iter().map(|&(col, val)| (col, -val)).collect();
                    nonneg_rows.push(LinearRow {
                        entries: neg_entries,
                        rhs: -c.lower,
                    });
                    nonneg_tags.push(RowTag::ConstraintLower(c_idx));
                }
            }
        } else if let Some(&(u_col, l_col)) = soft_map.get(&c_idx) {
            if c.upper.is_finite() {
                let mut row_entries = base_entries.clone();
                row_entries.push((u_col, -1.0));
                nonneg_rows.push(LinearRow {
                    entries: row_entries,
                    rhs: c.upper,
                });
                nonneg_tags.push(RowTag::ConstraintUpper(c_idx));
            }
            if c.lower.is_finite() {
                let mut row_entries: Vec<(usize, f64)> =
                    base_entries.iter().map(|&(col, val)| (col, -val)).collect();
                row_entries.push((l_col, -1.0));
                nonneg_rows.push(LinearRow {
                    entries: row_entries,
                    rhs: -c.lower,
                });
                nonneg_tags.push(RowTag::ConstraintLower(c_idx));
            }
            // U >= 0 and L >= 0 (-U <= 0, -L <= 0)
            nonneg_rows.push(LinearRow {
                entries: vec![(u_col, -1.0)],
                rhs: 0.0,
            });
            nonneg_tags.push(RowTag::SlackNonneg);
            nonneg_rows.push(LinearRow {
                entries: vec![(l_col, -1.0)],
                rhs: 0.0,
            });
            nonneg_tags.push(RowTag::SlackNonneg);
        }
    }

    for (v_idx, v) in snapshot.variables.iter().enumerate() {
        let (eff_lo, eff_hi) = effective_var_bounds(
            &v.id,
            v.change_penalty_group.as_deref(),
            v.lower,
            v.upper,
            v.x_ref,
            config,
        );
        if (eff_hi - eff_lo).abs() == 0.0 && eff_lo.is_finite() {
            zero_rows.push(LinearRow {
                entries: vec![(v_idx, 1.0)],
                rhs: eff_lo,
            });
            zero_tags.push(RowTag::VarEqual(v_idx));
        } else {
            if eff_hi.is_finite() {
                nonneg_rows.push(LinearRow {
                    entries: vec![(v_idx, 1.0)],
                    rhs: eff_hi,
                });
                nonneg_tags.push(RowTag::VarUpper(v_idx));
            }
            if eff_lo.is_finite() {
                nonneg_rows.push(LinearRow {
                    entries: vec![(v_idx, -1.0)],
                    rhs: -eff_lo,
                });
                nonneg_tags.push(RowTag::VarLower(v_idx));
            }
        }
    }

    BaseRows {
        zero_rows,
        nonneg_rows,
        row_mapping: RowMapping {
            zero_tags,
            nonneg_tags,
        },
    }
}

fn assemble_constraints(
    base: &BaseRows,
    locks: &[StageLock],
    total_cols: usize,
) -> (CscMatrix<f64>, Vec<f64>, Vec<SupportedConeT<f64>>) {
    let mut rows_i: Vec<usize> = Vec::new();
    let mut cols_j: Vec<usize> = Vec::new();
    let mut vals: Vec<f64> = Vec::new();
    let mut b_vec: Vec<f64> = Vec::new();
    let mut cones: Vec<SupportedConeT<f64>> = Vec::new();
    let mut row_idx = 0_usize;

    let mut push_row = |row: &LinearRow| {
        for &(col, val) in &row.entries {
            if val.abs() > 0.0 {
                rows_i.push(row_idx);
                cols_j.push(col);
                vals.push(val);
            }
        }
        b_vec.push(row.rhs);
        row_idx += 1;
    };

    if !base.zero_rows.is_empty() {
        cones.push(ZeroConeT(base.zero_rows.len()));
        for r in &base.zero_rows {
            push_row(r);
        }
    }

    let mut linear_lock_count = 0_usize;
    for lock in locks {
        if matches!(lock, StageLock::Linear(_)) {
            linear_lock_count += 1;
        }
    }

    let nonneg_count = base.nonneg_rows.len() + linear_lock_count;
    if nonneg_count > 0 {
        cones.push(NonnegativeConeT(nonneg_count));
        for r in &base.nonneg_rows {
            push_row(r);
        }
        for lock in locks {
            if let StageLock::Linear(r) = lock {
                push_row(r);
            }
        }
    }

    for lock in locks {
        if let StageLock::SocpDiag { rows } = lock {
            cones.push(SecondOrderConeT(rows.len()));
            for r in rows {
                push_row(r);
            }
        }
    }

    let a_mat = CscMatrix::new_from_triplets(row_idx, total_cols, rows_i, cols_j, vals);
    (a_mat, b_vec, cones)
}

fn build_csc_upper_p(
    total_cols: usize,
    p_entries: &BTreeMap<(usize, usize), f64>,
) -> CscMatrix<f64> {
    let mut rows_i = Vec::with_capacity(p_entries.len());
    let mut cols_j = Vec::with_capacity(p_entries.len());
    let mut vals = Vec::with_capacity(p_entries.len());
    for (&(r, c), &v) in p_entries {
        if v.abs() > 0.0 {
            rows_i.push(r);
            cols_j.push(c);
            vals.push(v);
        }
    }
    CscMatrix::new_from_triplets(total_cols, total_cols, rows_i, cols_j, vals)
}

fn build_clarabel_settings(config: &SolveConfig, start: &Instant) -> DefaultSettings<f64> {
    let time_limit = if config.deterministic_mode {
        f64::INFINITY
    } else {
        let elapsed_s = start.elapsed().as_secs_f64();
        (config.budget_ms as f64 / 1000.0 - elapsed_s).max(1e-6)
    };
    DefaultSettings::<f64> {
        verbose: false,
        max_iter: config.max_iters,
        max_threads: 1,
        direct_solve_method: "qdldl".to_string(),
        tol_gap_abs: config.tol_gap_abs,
        tol_gap_rel: config.tol_gap_rel,
        tol_feas: config.tol_feas,
        time_limit,
        ..Default::default()
    }
}

fn map_clarabel_status(status: SolverStatus) -> Result<(), ReasonCode> {
    match status {
        SolverStatus::Solved | SolverStatus::AlmostSolved => Ok(()),
        SolverStatus::PrimalInfeasible | SolverStatus::AlmostPrimalInfeasible => {
            Err(ReasonCode::Infeasible)
        }
        SolverStatus::DualInfeasible | SolverStatus::AlmostDualInfeasible => {
            Err(ReasonCode::Numerical)
        }
        SolverStatus::MaxIterations => Err(ReasonCode::MaxIter),
        SolverStatus::MaxTime => Err(ReasonCode::Timeout),
        SolverStatus::NumericalError
        | SolverStatus::InsufficientProgress
        | SolverStatus::Unsolved
        | SolverStatus::CallbackTerminated => Err(ReasonCode::Numerical),
    }
}

fn compute_primal_residual(
    snapshot: &OptimizationSnapshot,
    config: &SolveConfig,
    var_idx: &BTreeMap<&str, usize>,
    soft_map: &BTreeMap<usize, (usize, usize)>,
    x_sol: &[f64],
) -> f64 {
    let mut max_res = 0.0_f64;

    for (v_idx, v) in snapshot.variables.iter().enumerate() {
        let val = x_sol[v_idx];
        if !val.is_finite() {
            return f64::INFINITY;
        }
        let (eff_lo, eff_hi) = effective_var_bounds(
            &v.id,
            v.change_penalty_group.as_deref(),
            v.lower,
            v.upper,
            v.x_ref,
            config,
        );
        if eff_lo.is_finite() {
            max_res = max_res.max(eff_lo - val);
        }
        if eff_hi.is_finite() {
            max_res = max_res.max(val - eff_hi);
        }
    }

    for (c_idx, c) in snapshot.constraints.iter().enumerate() {
        let lhs: f64 = c
            .entries
            .iter()
            .map(|e| e.value * x_sol[var_idx[e.var_id.as_str()]])
            .sum();
        if !lhs.is_finite() {
            return f64::INFINITY;
        }
        let (u_val, l_val) = if let Some(&(u_col, l_col)) = soft_map.get(&c_idx) {
            (x_sol[u_col].max(0.0), x_sol[l_col].max(0.0))
        } else {
            (0.0, 0.0)
        };
        if c.upper.is_finite() {
            max_res = max_res.max((lhs - u_val) - c.upper);
        }
        if c.lower.is_finite() {
            max_res = max_res.max(c.lower - (lhs + l_val));
        }
    }

    max_res
}

#[allow(clippy::too_many_arguments)]
fn build_optimal_outcome(
    snapshot: &OptimizationSnapshot,
    config: &SolveConfig,
    config_hash: String,
    diagnostics: DiagnosticsReport,
    row_mapping: &RowMapping,
    soft_map: &BTreeMap<usize, (usize, usize)>,
    x_sol: &[f64],
    z_sol: &[f64],
    objective_by_stage: Vec<StageObjective>,
    iterations: u32,
    solve_time_ms: f64,
) -> SolveOutcome {
    let mut values = BTreeMap::new();
    let mut var_idx = BTreeMap::new();
    for (idx, v) in snapshot.variables.iter().enumerate() {
        values.insert(v.id.clone(), x_sol[idx]);
        var_idx.insert(v.id.as_str(), idx);
    }

    let mut constraint_duals: BTreeMap<String, f64> = snapshot
        .constraints
        .iter()
        .map(|c| (c.id.clone(), 0.0))
        .collect();
    let mut lower_bound_duals: BTreeMap<String, f64> = snapshot
        .variables
        .iter()
        .map(|v| (v.id.clone(), 0.0))
        .collect();
    let mut upper_bound_duals: BTreeMap<String, f64> = snapshot
        .variables
        .iter()
        .map(|v| (v.id.clone(), 0.0))
        .collect();

    let mut z_cursor = 0_usize;
    for tag in &row_mapping.zero_tags {
        let z = z_sol[z_cursor];
        z_cursor += 1;
        match *tag {
            RowTag::ConstraintEqual(c_idx) => {
                *constraint_duals
                    .get_mut(&snapshot.constraints[c_idx].id)
                    .unwrap() += z;
            }
            RowTag::VarEqual(v_idx) => {
                let id = &snapshot.variables[v_idx].id;
                if z >= 0.0 {
                    *upper_bound_duals.get_mut(id).unwrap() += z;
                } else {
                    *lower_bound_duals.get_mut(id).unwrap() += -z;
                }
            }
            _ => {}
        }
    }
    for tag in &row_mapping.nonneg_tags {
        let z = z_sol[z_cursor];
        z_cursor += 1;
        match *tag {
            RowTag::ConstraintUpper(c_idx) => {
                *constraint_duals
                    .get_mut(&snapshot.constraints[c_idx].id)
                    .unwrap() += z;
            }
            RowTag::ConstraintLower(c_idx) => {
                *constraint_duals
                    .get_mut(&snapshot.constraints[c_idx].id)
                    .unwrap() -= z;
            }
            RowTag::VarUpper(v_idx) => {
                *upper_bound_duals
                    .get_mut(&snapshot.variables[v_idx].id)
                    .unwrap() += z;
            }
            RowTag::VarLower(v_idx) => {
                *lower_bound_duals
                    .get_mut(&snapshot.variables[v_idx].id)
                    .unwrap() += z;
            }
            _ => {}
        }
    }

    let mut slacks = BTreeMap::new();
    let mut active_constraints = Vec::new();
    for (c_idx, c) in snapshot.constraints.iter().enumerate() {
        let lhs: f64 = c
            .entries
            .iter()
            .map(|e| e.value * x_sol[var_idx[e.var_id.as_str()]])
            .sum();
        let dual = constraint_duals[&c.id];

        let (u_val, l_val) = if let Some(&(u_col, l_col)) = soft_map.get(&c_idx) {
            let u = x_sol[u_col].max(0.0);
            let l = x_sol[l_col].max(0.0);
            let clean_u = if u > config.active_primal_tol { u } else { 0.0 };
            let clean_l = if l > config.active_primal_tol { l } else { 0.0 };
            slacks.insert(
                c.id.clone(),
                ConstraintSlack {
                    upper: clean_u,
                    lower: clean_l,
                },
            );
            (clean_u, clean_l)
        } else {
            (0.0, 0.0)
        };

        if c.is_soft && u_val > config.active_primal_tol {
            active_constraints.push(ActiveConstraint {
                id: c.id.clone(),
                kind: ActiveKind::SoftUpperViolated,
                dual,
            });
        } else if c.is_soft && l_val > config.active_primal_tol {
            active_constraints.push(ActiveConstraint {
                id: c.id.clone(),
                kind: ActiveKind::SoftLowerViolated,
                dual,
            });
        } else if (c.upper - c.lower).abs() == 0.0 && c.lower.is_finite() {
            active_constraints.push(ActiveConstraint {
                id: c.id.clone(),
                kind: ActiveKind::Equal,
                dual,
            });
        } else if c.upper.is_finite()
            && ((c.upper - lhs).abs() <= config.active_primal_tol || dual > config.active_dual_tol)
        {
            active_constraints.push(ActiveConstraint {
                id: c.id.clone(),
                kind: ActiveKind::Upper,
                dual,
            });
        } else if c.lower.is_finite()
            && ((lhs - c.lower).abs() <= config.active_primal_tol || dual < -config.active_dual_tol)
        {
            active_constraints.push(ActiveConstraint {
                id: c.id.clone(),
                kind: ActiveKind::Lower,
                dual,
            });
        }
    }

    SolveOutcome {
        snapshot_id: snapshot.snapshot_id.clone(),
        schema_version: snapshot.schema_version.clone(),
        config_hash,
        status: SolveStatus::Optimal,
        reason_code: ReasonCode::Optimal,
        values,
        objective_by_stage,
        constraint_duals,
        lower_bound_duals,
        upper_bound_duals,
        slacks,
        active_constraints,
        diagnostics,
        iterations,
        solve_time_ms,
    }
}

fn fallback_outcome(
    snapshot: &OptimizationSnapshot,
    config_hash: String,
    reason_code: ReasonCode,
    diagnostics: DiagnosticsReport,
    iterations: u32,
    solve_time_ms: f64,
) -> SolveOutcome {
    SolveOutcome {
        snapshot_id: snapshot.snapshot_id.clone(),
        schema_version: snapshot.schema_version.clone(),
        config_hash,
        status: SolveStatus::Fallback,
        reason_code,
        values: BTreeMap::new(),
        objective_by_stage: Vec::new(),
        constraint_duals: BTreeMap::new(),
        lower_bound_duals: BTreeMap::new(),
        upper_bound_duals: BTreeMap::new(),
        slacks: BTreeMap::new(),
        active_constraints: Vec::new(),
        diagnostics,
        iterations,
        solve_time_ms,
    }
}
