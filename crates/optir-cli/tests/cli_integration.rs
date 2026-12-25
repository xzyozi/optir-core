use std::path::PathBuf;
use std::process::Command;

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("crates dir")
        .parent()
        .expect("repo root")
        .to_path_buf()
}

fn run_cli(args: &[&str]) -> serde_json::Value {
    let bin = env!("CARGO_BIN_EXE_optir-cli");
    let output = Command::new(bin)
        .args(args)
        .output()
        .expect("failed to execute optir-cli");
    assert!(
        output.status.success(),
        "optir-cli failed: stderr={}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).expect("optir-cli stdout must be valid JSON")
}

#[test]
fn replay_solves_valid_samples_and_flags_abnormal_samples() {
    let samples = repo_root().join("samples").join("step1");

    for pattern in ["allocation_qp", "sequential_ctrl"] {
        for file in [
            "01_nominal.json",
            "02_active_bound.json",
            "03_soft_violation.json",
        ] {
            let path = samples.join(pattern).join(file);
            let out = run_cli(&["replay", path.to_str().unwrap()]);
            assert_eq!(
                out["status"], "OPTIMAL",
                "failed on {pattern}/{file}: {out}"
            );
            assert_eq!(out["reason_code"], "OPTIMAL");
            if file == "02_active_bound.json" {
                assert!(
                    !out["active_constraints"].as_array().unwrap().is_empty(),
                    "expected active_constraints on {pattern}/{file}: {out}"
                );
            }
            if file == "03_soft_violation.json" {
                let slacks = out["slacks"].as_object().unwrap();
                assert!(
                    !slacks.is_empty(),
                    "expected soft slacks on {pattern}/{file}"
                );
            }
        }
    }

    let alloc_bad = samples
        .join("allocation_qp")
        .join("04_infeasible_or_invalid.json");
    let out_alloc_bad = run_cli(&["replay", alloc_bad.to_str().unwrap()]);
    assert_eq!(out_alloc_bad["status"], "FALLBACK");
    assert_eq!(out_alloc_bad["reason_code"], "INVALID_BOUNDS");

    let seq_bad = samples
        .join("sequential_ctrl")
        .join("04_infeasible_or_invalid.json");
    let out_seq_bad = run_cli(&["replay", seq_bad.to_str().unwrap()]);
    assert_eq!(out_seq_bad["status"], "FALLBACK");
    assert!(
        !out_seq_bad["diagnostics"]["warnings"]
            .as_array()
            .unwrap()
            .is_empty(),
        "expected diagnostic scaling/weight warnings on sequential_ctrl/04: {out_seq_bad}"
    );
}

#[test]
fn ab_detects_regressions_when_candidate_degrades_weights() {
    let samples = repo_root().join("samples").join("step1");
    let tmp = std::env::temp_dir();
    let baseline_cfg = tmp.join("optir_ab_baseline.json");
    let bad_cfg = tmp.join("optir_ab_bad.json");

    std::fs::write(
        &baseline_cfg,
        r#"{"default_slack_weight": 500.0, "slack_quad_weight": 500.0, "default_change_penalty": 5.0}"#,
    )
    .unwrap();
    std::fs::write(
        &bad_cfg,
        r#"{"default_slack_weight": 0.01, "slack_quad_weight": 0.01, "default_change_penalty": 0.0}"#,
    )
    .unwrap();

    let report = run_cli(&[
        "ab",
        samples.to_str().unwrap(),
        "--baseline",
        baseline_cfg.to_str().unwrap(),
        "--candidate",
        bad_cfg.to_str().unwrap(),
    ]);
    assert_eq!(report["total_snapshots"], 8);
    assert!(
        !report["regressions"].as_array().unwrap().is_empty(),
        "expected regressions to be detected under bad candidate config: {report}"
    );

    let _ = std::fs::remove_file(baseline_cfg);
    let _ = std::fs::remove_file(bad_cfg);
}

#[test]
fn replay_applies_toml_profile_and_constraint_overrides() {
    let samples = repo_root().join("samples").join("step1");
    let seq_soft = samples
        .join("sequential_ctrl")
        .join("03_soft_violation.json");
    let profile_path = samples.join("example_profile.toml");

    let out = run_cli(&[
        "replay",
        seq_soft.to_str().unwrap(),
        "--config",
        profile_path.to_str().unwrap(),
    ]);
    assert_eq!(out["status"], "OPTIMAL");
    assert!(
        out["profile_hash"].as_str().is_some_and(|s| s.len() == 16),
        "expected 16-hex profile_hash: {out}"
    );
    // example_profile.toml relaxes obs_band_soft_0 upper from -0.10 to -0.08 -> slack becomes 0.0
    assert_eq!(out["slacks"]["obs_band_soft_0"]["upper"], 0.0);

    // Disable a hard constraint and tighten another via temporary TOML profile.
    let tmp = std::env::temp_dir().join("optir_override_disable.toml");
    std::fs::write(
        &tmp,
        r#"
schema_version = "0.1"

[constraints.hard_equipment_limit]
enabled = false

[constraints.obs_band_soft_0]
is_soft = true
upper = -0.12
"#,
    )
    .unwrap();
    let out_ov = run_cli(&[
        "replay",
        seq_soft.to_str().unwrap(),
        "--config",
        tmp.to_str().unwrap(),
    ]);
    let _ = std::fs::remove_file(tmp);
    assert_eq!(out_ov["status"], "OPTIMAL");
    assert!(
        out_ov["constraint_duals"]
            .as_object()
            .unwrap()
            .get("hard_equipment_limit")
            .is_none(),
        "disabled constraint must not appear in duals: {out_ov}"
    );
    assert!(
        out_ov["slacks"]["obs_band_soft_0"]["upper"]
            .as_f64()
            .unwrap()
            > 0.01,
        "tightened upper bound must produce positive slack: {out_ov}"
    );
}

#[test]
fn ab_supports_toml_profiles_and_reports_profile_hashes() {
    let samples = repo_root().join("samples").join("step1");
    let tmp = std::env::temp_dir();
    let base_toml = tmp.join("optir_ab_base.toml");
    let cand_toml = tmp.join("optir_ab_cand.toml");

    std::fs::write(
        &base_toml,
        r#"
schema_version = "0.1"

[weights]
default_slack_weight = 500.0
slack_quad_weight = 500.0
default_change_penalty = 5.0
"#,
    )
    .unwrap();
    std::fs::write(
        &cand_toml,
        r#"
schema_version = "0.1"

[weights]
default_slack_weight = 0.01
slack_quad_weight = 0.01
default_change_penalty = 0.0

[constraints.obs_band_soft_0]
upper = -0.14
"#,
    )
    .unwrap();

    let report = run_cli(&[
        "ab",
        samples.to_str().unwrap(),
        "--baseline",
        base_toml.to_str().unwrap(),
        "--candidate",
        cand_toml.to_str().unwrap(),
    ]);
    let _ = std::fs::remove_file(base_toml);
    let _ = std::fs::remove_file(cand_toml);

    assert_eq!(report["total_snapshots"], 8);
    assert_ne!(
        report["baseline_profile_hash"],
        report["candidate_profile_hash"]
    );
    assert!(!report["regressions"].as_array().unwrap().is_empty());
}

#[test]
fn replay_rejects_unknown_toml_fields_and_unsupported_schema() {
    let samples = repo_root().join("samples").join("step1");
    let seq_nom = samples.join("sequential_ctrl").join("01_nominal.json");
    let bin = env!("CARGO_BIN_EXE_optir-cli");
    let tmp = std::env::temp_dir();

    // Unknown field (e.g., attempting to stuff arbitrary constants into the profile) must fail.
    let bad_const = tmp.join("optir_bad_const.toml");
    std::fs::write(
        &bad_const,
        r#"
schema_version = "0.1"
gravity_constant = 9.81
"#,
    )
    .unwrap();
    let res_const = Command::new(bin)
        .args([
            "replay",
            seq_nom.to_str().unwrap(),
            "--config",
            bad_const.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    let _ = std::fs::remove_file(bad_const);
    assert!(!res_const.status.success());

    let bad_ver = tmp.join("optir_bad_ver.toml");
    std::fs::write(&bad_ver, "schema_version = \"99.0\"\n").unwrap();
    let res_ver = Command::new(bin)
        .args([
            "replay",
            seq_nom.to_str().unwrap(),
            "--config",
            bad_ver.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    let _ = std::fs::remove_file(bad_ver);
    assert!(!res_ver.status.success());
}

#[test]
fn replay_supports_null_as_unbounded_bounds() {
    let tmp = std::env::temp_dir().join("optir_unbounded_replay.json");
    std::fs::write(
        &tmp,
        r#"{
  "schema_version": "0.1",
  "snapshot_id": "cli_unbounded",
  "problem_class": "qp",
  "variables": [
    {"id": "x", "lower": null, "upper": null, "linear_cost": -2.0}
  ],
  "quad_terms": [
    {"var_i": "x", "var_j": "x", "value": 2.0}
  ],
  "constraints": [
    {"id": "cap", "lower": null, "upper": 0.5, "entries": [{"var_id": "x", "value": 1.0}]}
  ]
}"#,
    )
    .unwrap();
    let out = run_cli(&["replay", tmp.to_str().unwrap()]);
    let _ = std::fs::remove_file(tmp);
    assert_eq!(out["status"], "OPTIMAL");
    assert!((out["values"]["x"].as_f64().unwrap() - 0.5).abs() < 1e-5);
}
