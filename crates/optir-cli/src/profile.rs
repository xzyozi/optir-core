use std::collections::BTreeMap;
use std::path::Path;

use optir_core::{OptimizationSnapshot, SolveConfig};
use serde::Deserialize;

use crate::codec::load_config_file;

const SUPPORTED_PROFILE_SCHEMA_VERSION: &str = "0.1";

#[derive(Debug, Clone)]
pub struct LoadedProfile {
    pub config: SolveConfig,
    pub constraints: BTreeMap<String, ConstraintOverride>,
    pub profile_hash: Option<String>,
}

/// Generic external TOML profile for tuning parameters and constraint overrides.
///
/// Scoped strictly to generic tunable items; unknown keys are rejected so this
/// format is not misused as a general constants-management store.
#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct TomlProfile {
    pub schema_version: Option<String>,
    pub weights: WeightsSection,
    pub group_weights: BTreeMap<String, f64>,
    pub ramp_limits: BTreeMap<String, f64>,
    pub solver: SolverSection,
    pub constraints: BTreeMap<String, ConstraintOverride>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct WeightsSection {
    pub default_change_penalty: Option<f64>,
    pub default_slack_weight: Option<f64>,
    pub slack_quad_weight: Option<f64>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SolverSection {
    pub max_stage: Option<u32>,
    pub stage_abs_tol: Option<f64>,
    pub stage_rel_tol: Option<f64>,
    pub budget_ms: Option<u64>,
    pub deterministic_mode: Option<bool>,
    pub max_iters: Option<u32>,
    pub tol_gap_abs: Option<f64>,
    pub tol_gap_rel: Option<f64>,
    pub tol_feas: Option<f64>,
    pub active_primal_tol: Option<f64>,
    pub active_dual_tol: Option<f64>,
    pub verify_primal_tol: Option<f64>,
    pub scale_ratio_warn_threshold: Option<f64>,
    pub weight_ratio_warn_threshold: Option<f64>,
    pub min_linear_cost_for_ratio: Option<f64>,
    pub min_diag_quad_warn_threshold: Option<f64>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ConstraintOverride {
    pub enabled: Option<bool>,
    pub lower: Option<f64>,
    pub upper: Option<f64>,
    pub is_soft: Option<bool>,
    pub stage: Option<u32>,
    pub slack_group_upper: Option<String>,
    pub slack_group_lower: Option<String>,
}

impl LoadedProfile {
    pub fn default_empty() -> Self {
        Self {
            config: SolveConfig::default(),
            constraints: BTreeMap::new(),
            profile_hash: None,
        }
    }
}

/// Loads either a `.toml` generic constraint/tuning profile or a legacy `.json` config file.
pub fn load_profile_file(path: &Path) -> Result<LoadedProfile, String> {
    let is_toml = path
        .extension()
        .and_then(|s| s.to_str())
        .map(|s| s.eq_ignore_ascii_case("toml"))
        .unwrap_or(false);

    if !is_toml {
        let config = load_config_file(path)?;
        return Ok(LoadedProfile {
            config,
            constraints: BTreeMap::new(),
            profile_hash: None,
        });
    }

    let text = std::fs::read_to_string(path)
        .map_err(|e| format!("failed to read TOML profile {}: {e}", path.display()))?;
    let dto: TomlProfile = toml::from_str(&text)
        .map_err(|e| format!("failed to parse TOML profile {}: {e}", path.display()))?;

    let version = dto
        .schema_version
        .as_deref()
        .unwrap_or(SUPPORTED_PROFILE_SCHEMA_VERSION);
    if version != SUPPORTED_PROFILE_SCHEMA_VERSION {
        return Err(format!(
            "unsupported TOML profile schema_version {version:?} in {}; expected {SUPPORTED_PROFILE_SCHEMA_VERSION:?}",
            path.display()
        ));
    }

    for (id, ov) in &dto.constraints {
        if let Some(lo) = ov.lower {
            if lo.is_nan() {
                return Err(format!("NaN lower override for constraint {id:?}"));
            }
        }
        if let Some(hi) = ov.upper {
            if hi.is_nan() {
                return Err(format!("NaN upper override for constraint {id:?}"));
            }
        }
    }

    let config = build_solve_config(&dto);
    let profile_hash = Some(compute_profile_hash(version, &config, &dto.constraints));

    Ok(LoadedProfile {
        config,
        constraints: dto.constraints,
        profile_hash,
    })
}

/// Applies matching generic constraint overrides to an in-memory snapshot copy.
///
/// IDs not present in the snapshot are ignored so one profile can span a batch corpus.
pub fn apply_constraint_overrides(
    snapshot: &OptimizationSnapshot,
    overrides: &BTreeMap<String, ConstraintOverride>,
) -> OptimizationSnapshot {
    if overrides.is_empty() {
        return snapshot.clone();
    }

    let mut next = snapshot.clone();
    let mut updated = Vec::with_capacity(next.constraints.len());
    for mut c in next.constraints {
        if let Some(ov) = overrides.get(&c.id) {
            if ov.enabled == Some(false) {
                continue;
            }
            if let Some(lo) = ov.lower {
                c.lower = lo;
            }
            if let Some(hi) = ov.upper {
                c.upper = hi;
            }
            if let Some(is_soft) = ov.is_soft {
                c.is_soft = is_soft;
            }
            if let Some(stage) = ov.stage {
                c.stage = stage;
            }
            if let Some(ref sg_u) = ov.slack_group_upper {
                c.slack_group_upper = Some(sg_u.clone());
            }
            if let Some(ref sg_l) = ov.slack_group_lower {
                c.slack_group_lower = Some(sg_l.clone());
            }
        }
        updated.push(c);
    }
    next.constraints = updated;
    next
}

fn build_solve_config(dto: &TomlProfile) -> SolveConfig {
    let mut cfg = SolveConfig {
        group_weights: dto.group_weights.clone(),
        ramp_limits: dto.ramp_limits.clone(),
        ..SolveConfig::default()
    };
    if let Some(v) = dto.weights.default_change_penalty {
        cfg.default_change_penalty = v;
    }
    if let Some(v) = dto.weights.default_slack_weight {
        cfg.default_slack_weight = v;
    }
    if let Some(v) = dto.weights.slack_quad_weight {
        cfg.slack_quad_weight = v;
    }
    cfg.max_stage = dto.solver.max_stage;
    if let Some(v) = dto.solver.stage_abs_tol {
        cfg.stage_abs_tol = v;
    }
    if let Some(v) = dto.solver.stage_rel_tol {
        cfg.stage_rel_tol = v;
    }
    if let Some(v) = dto.solver.budget_ms {
        cfg.budget_ms = v;
    }
    if let Some(v) = dto.solver.deterministic_mode {
        cfg.deterministic_mode = v;
    }
    if let Some(v) = dto.solver.max_iters {
        cfg.max_iters = v;
    }
    if let Some(v) = dto.solver.tol_gap_abs {
        cfg.tol_gap_abs = v;
    }
    if let Some(v) = dto.solver.tol_gap_rel {
        cfg.tol_gap_rel = v;
    }
    if let Some(v) = dto.solver.tol_feas {
        cfg.tol_feas = v;
    }
    if let Some(v) = dto.solver.active_primal_tol {
        cfg.active_primal_tol = v;
    }
    if let Some(v) = dto.solver.active_dual_tol {
        cfg.active_dual_tol = v;
    }
    if let Some(v) = dto.solver.verify_primal_tol {
        cfg.verify_primal_tol = v;
    }
    if let Some(v) = dto.solver.scale_ratio_warn_threshold {
        cfg.scale_ratio_warn_threshold = v;
    }
    if let Some(v) = dto.solver.weight_ratio_warn_threshold {
        cfg.weight_ratio_warn_threshold = v;
    }
    if let Some(v) = dto.solver.min_linear_cost_for_ratio {
        cfg.min_linear_cost_for_ratio = v;
    }
    if let Some(v) = dto.solver.min_diag_quad_warn_threshold {
        cfg.min_diag_quad_warn_threshold = v;
    }
    cfg
}

fn compute_profile_hash(
    schema_version: &str,
    config: &SolveConfig,
    constraints: &BTreeMap<String, ConstraintOverride>,
) -> String {
    let mut h: u64 = 0xcbf29ce484222325;
    let feed_bytes = |hash: &mut u64, bytes: &[u8]| {
        for &b in bytes {
            *hash ^= u64::from(b);
            *hash = hash.wrapping_mul(0x100000001b3);
        }
    };
    let feed_opt_f64 = |hash: &mut u64, val: Option<f64>| match val {
        Some(v) => {
            feed_bytes(hash, &[1]);
            let norm = if v == 0.0 { 0.0_f64 } else { v };
            feed_bytes(hash, &norm.to_bits().to_le_bytes());
        }
        None => feed_bytes(hash, &[0]),
    };
    let feed_opt_bool = |hash: &mut u64, val: Option<bool>| match val {
        Some(b) => feed_bytes(hash, &[1, u8::from(b)]),
        None => feed_bytes(hash, &[0]),
    };
    let feed_opt_u32 = |hash: &mut u64, val: Option<u32>| match val {
        Some(n) => {
            feed_bytes(hash, &[1]);
            feed_bytes(hash, &n.to_le_bytes());
        }
        None => feed_bytes(hash, &[0]),
    };
    let feed_opt_str = |hash: &mut u64, val: Option<&str>| match val {
        Some(s) => {
            feed_bytes(hash, &[1]);
            feed_bytes(hash, s.as_bytes());
            feed_bytes(hash, &[0]);
        }
        None => feed_bytes(hash, &[0]),
    };

    feed_bytes(&mut h, schema_version.as_bytes());
    feed_bytes(&mut h, &[0]);
    feed_bytes(&mut h, config.canonical_hash().as_bytes());
    feed_bytes(&mut h, &(constraints.len() as u64).to_le_bytes());
    for (id, ov) in constraints {
        feed_bytes(&mut h, id.as_bytes());
        feed_bytes(&mut h, &[0]);
        feed_opt_bool(&mut h, ov.enabled);
        feed_opt_f64(&mut h, ov.lower);
        feed_opt_f64(&mut h, ov.upper);
        feed_opt_bool(&mut h, ov.is_soft);
        feed_opt_u32(&mut h, ov.stage);
        feed_opt_str(&mut h, ov.slack_group_upper.as_deref());
        feed_opt_str(&mut h, ov.slack_group_lower.as_deref());
    }

    format!("{h:016x}")
}
