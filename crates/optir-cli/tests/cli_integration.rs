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
