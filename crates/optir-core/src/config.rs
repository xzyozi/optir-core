use std::collections::BTreeMap;

/// Externalized tuning and solver configuration (F-01).
#[derive(Debug, Clone, PartialEq)]
pub struct SolveConfig {
    /// Multiplier overrides keyed by logical group name (`cost_group`, `change_penalty_group`, `slack_group_*`).
    pub group_weights: BTreeMap<String, f64>,
    /// Optional symmetric ramp limit `|x - x_ref| <= ramp` keyed by `change_penalty_group` or variable id.
    pub ramp_limits: BTreeMap<String, f64>,
    /// Default quadratic change-penalty weight on `(x - x_ref)^2` when `change_penalty_group` is set without override.
    pub default_change_penalty: f64,
    /// Default linear penalty weight on soft constraint slacks `U` and `L`.
    pub default_slack_weight: f64,
    /// Quadratic penalty weight on `U^2 + L^2` for smooth soft constraint relaxation.
    pub slack_quad_weight: f64,
    /// Optional maximum lexicographic stage to evaluate.
    pub max_stage: Option<u32>,
    /// Absolute tolerance when locking prior stage objective in lexicographic mode (F-04).
    pub stage_abs_tol: f64,
    /// Relative tolerance when locking prior stage objective in lexicographic mode (F-04).
    pub stage_rel_tol: f64,
    /// Wall-clock budget in milliseconds (ignored when `deterministic_mode` is true).
    pub budget_ms: u64,
    /// Disables wall-clock time limits so replay depends only on iteration count & deterministic solver steps.
    pub deterministic_mode: bool,
    /// Maximum interior-point iterations per stage.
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

impl Default for SolveConfig {
    fn default() -> Self {
        Self {
            group_weights: BTreeMap::new(),
            ramp_limits: BTreeMap::new(),
            default_change_penalty: 0.0,
            default_slack_weight: 100.0,
            slack_quad_weight: 100.0,
            max_stage: None,
            stage_abs_tol: 1e-6,
            stage_rel_tol: 1e-5,
            budget_ms: 50,
            deterministic_mode: false,
            max_iters: 200,
            tol_gap_abs: 1e-8,
            tol_gap_rel: 1e-8,
            tol_feas: 1e-8,
            active_primal_tol: 1e-6,
            active_dual_tol: 1e-6,
            verify_primal_tol: 1e-5,
            scale_ratio_warn_threshold: 1e5,
            weight_ratio_warn_threshold: 1e4,
            min_linear_cost_for_ratio: 1e-3,
            min_diag_quad_warn_threshold: 1e-8,
        }
    }
}

impl SolveConfig {
    /// Resolves a logical group weight multiplier, defaulting to `default_val` if absent.
    pub fn group_weight(&self, group: Option<&str>, default_val: f64) -> f64 {
        match group {
            Some(name) => self.group_weights.get(name).copied().unwrap_or(default_val),
            None => default_val,
        }
    }

    /// Computes a deterministic canonical FNV-1a 64-bit hash over all config fields (N-04).
    pub fn canonical_hash(&self) -> String {
        let mut h: u64 = 0xcbf29ce484222325;
        let feed_bytes = |hash: &mut u64, bytes: &[u8]| {
            for &b in bytes {
                *hash ^= u64::from(b);
                *hash = hash.wrapping_mul(0x100000001b3);
            }
        };
        let feed_f64 = |hash: &mut u64, val: f64| {
            let norm = if val == 0.0 { 0.0_f64 } else { val };
            feed_bytes(hash, &norm.to_bits().to_le_bytes());
        };

        feed_bytes(&mut h, &(self.group_weights.len() as u64).to_le_bytes());
        for (k, v) in &self.group_weights {
            feed_bytes(&mut h, k.as_bytes());
            feed_bytes(&mut h, &[0]);
            feed_f64(&mut h, *v);
        }
        feed_bytes(&mut h, &(self.ramp_limits.len() as u64).to_le_bytes());
        for (k, v) in &self.ramp_limits {
            feed_bytes(&mut h, k.as_bytes());
            feed_bytes(&mut h, &[0]);
            feed_f64(&mut h, *v);
        }
        feed_f64(&mut h, self.default_change_penalty);
        feed_f64(&mut h, self.default_slack_weight);
        feed_f64(&mut h, self.slack_quad_weight);
        feed_bytes(&mut h, &[u8::from(self.max_stage.is_some())]);
        feed_bytes(&mut h, &self.max_stage.unwrap_or(0).to_le_bytes());
        feed_f64(&mut h, self.stage_abs_tol);
        feed_f64(&mut h, self.stage_rel_tol);
        feed_bytes(&mut h, &self.budget_ms.to_le_bytes());
        feed_bytes(&mut h, &[u8::from(self.deterministic_mode)]);
        feed_bytes(&mut h, &self.max_iters.to_le_bytes());
        feed_f64(&mut h, self.tol_gap_abs);
        feed_f64(&mut h, self.tol_gap_rel);
        feed_f64(&mut h, self.tol_feas);
        feed_f64(&mut h, self.active_primal_tol);
        feed_f64(&mut h, self.active_dual_tol);
        feed_f64(&mut h, self.verify_primal_tol);
        feed_f64(&mut h, self.scale_ratio_warn_threshold);
        feed_f64(&mut h, self.weight_ratio_warn_threshold);
        feed_f64(&mut h, self.min_linear_cost_for_ratio);
        feed_f64(&mut h, self.min_diag_quad_warn_threshold);

        format!("{h:016x}")
    }
}
