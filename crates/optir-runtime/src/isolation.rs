use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use optir_core::{
    DiagnosticWarning, DiagnosticsReport, OptimizationSnapshot, OptimizationSolver, ReasonCode,
    SolveConfig, SolveOutcome, SolveStatus,
};

use crate::ipc::{IpcRequest, IpcResponse, WireConfig, WireSnapshot};

/// Isolated child-process solver communicating strictly over in-memory stdin/stdout pipes (`A-02`).
///
/// No temporary files are written to disk. Wall-clock timeouts terminate the child process and
/// return a deterministic `Fallback` (`ReasonCode::Timeout`) without affecting the parent.
#[derive(Debug, Clone)]
pub struct IsolatedProcessSolver {
    worker_bin: PathBuf,
    worker_args: Vec<String>,
    ipc_grace_ms: u64,
}

impl IsolatedProcessSolver {
    pub fn new(worker_bin: PathBuf) -> Self {
        Self {
            worker_bin,
            worker_args: Vec::new(),
            ipc_grace_ms: 250,
        }
    }

    pub fn with_args(worker_bin: PathBuf, worker_args: Vec<String>, ipc_grace_ms: u64) -> Self {
        Self {
            worker_bin,
            worker_args,
            ipc_grace_ms,
        }
    }
}

impl OptimizationSolver for IsolatedProcessSolver {
    fn solve(&self, snapshot: &OptimizationSnapshot, config: &SolveConfig) -> SolveOutcome {
        let start = Instant::now();
        let config_hash = config.canonical_hash();

        let req = IpcRequest {
            snapshot: WireSnapshot::from(snapshot),
            config: WireConfig::from(config),
        };
        let payload = match serde_json::to_vec(&req) {
            Ok(bytes) => bytes,
            Err(e) => {
                return fallback_outcome(
                    snapshot,
                    config_hash,
                    ReasonCode::Numerical,
                    format!("IPC request serialization failed: {e}"),
                    start.elapsed().as_secs_f64() * 1000.0,
                );
            }
        };

        let mut child = match Command::new(&self.worker_bin)
            .args(&self.worker_args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
        {
            Ok(c) => c,
            Err(e) => {
                return fallback_outcome(
                    snapshot,
                    config_hash,
                    ReasonCode::Numerical,
                    format!(
                        "failed to spawn isolated worker {}: {e}",
                        self.worker_bin.display()
                    ),
                    start.elapsed().as_secs_f64() * 1000.0,
                );
            }
        };

        if let Some(mut stdin) = child.stdin.take() {
            let _ = stdin.write_all(&payload);
            // Drop stdin immediately so the worker sees EOF.
        }

        // Drain stdout on a short-lived reader thread to avoid pipe deadlock on large payloads.
        let stdout_handle = child.stdout.take().map(|mut stdout| {
            thread::spawn(move || {
                let mut buf = Vec::new();
                let res = stdout.read_to_end(&mut buf);
                res.map(|_| buf)
            })
        });

        let timeout = if config.deterministic_mode {
            None
        } else {
            Some(Duration::from_millis(
                config.budget_ms.saturating_add(self.ipc_grace_ms),
            ))
        };

        let exit_status = loop {
            match child.try_wait() {
                Ok(Some(status)) => break Ok(status),
                Ok(None) => {
                    if let Some(limit) = timeout {
                        if start.elapsed() >= limit {
                            let _ = child.kill();
                            let _ = child.wait();
                            // Do not join stdout_handle on timeout: a runaway grandchild inheriting
                            // stdout could hold the pipe open past the deadline and stall the parent.
                            drop(stdout_handle);
                            return fallback_outcome(
                                snapshot,
                                config_hash,
                                ReasonCode::Timeout,
                                format!(
                                    "isolated worker exceeded wall-clock timeout ({} ms)",
                                    limit.as_millis()
                                ),
                                start.elapsed().as_secs_f64() * 1000.0,
                            );
                        }
                    }
                    thread::sleep(Duration::from_millis(1));
                }
                Err(e) => {
                    let _ = child.kill();
                    let _ = child.wait();
                    break Err(format!("wait failed on isolated worker: {e}"));
                }
            }
        };

        let status = match exit_status {
            Ok(s) => s,
            Err(msg) => {
                return fallback_outcome(
                    snapshot,
                    config_hash,
                    ReasonCode::Numerical,
                    msg,
                    start.elapsed().as_secs_f64() * 1000.0,
                );
            }
        };

        let stdout_bytes = match stdout_handle {
            Some(handle) => match handle.join() {
                Ok(Ok(bytes)) => bytes,
                Ok(Err(e)) => {
                    return fallback_outcome(
                        snapshot,
                        config_hash,
                        ReasonCode::Numerical,
                        format!("failed to read worker stdout pipe: {e}"),
                        start.elapsed().as_secs_f64() * 1000.0,
                    );
                }
                Err(_) => {
                    return fallback_outcome(
                        snapshot,
                        config_hash,
                        ReasonCode::Numerical,
                        "IPC stdout reader thread panicked".to_string(),
                        start.elapsed().as_secs_f64() * 1000.0,
                    );
                }
            },
            None => Vec::new(),
        };

        if !status.success() {
            return fallback_outcome(
                snapshot,
                config_hash,
                ReasonCode::Numerical,
                format!("isolated worker exited abnormally: {status}"),
                start.elapsed().as_secs_f64() * 1000.0,
            );
        }

        let resp: IpcResponse = match serde_json::from_slice(&stdout_bytes) {
            Ok(r) => r,
            Err(e) => {
                return fallback_outcome(
                    snapshot,
                    config_hash,
                    ReasonCode::Numerical,
                    format!("IPC response decode failed: {e}"),
                    start.elapsed().as_secs_f64() * 1000.0,
                );
            }
        };

        match SolveOutcome::try_from(resp.outcome) {
            Ok(outcome) => outcome,
            Err(msg) => fallback_outcome(
                snapshot,
                config_hash,
                ReasonCode::Numerical,
                msg,
                start.elapsed().as_secs_f64() * 1000.0,
            ),
        }
    }
}

fn fallback_outcome(
    snapshot: &OptimizationSnapshot,
    config_hash: String,
    reason_code: ReasonCode,
    message: String,
    solve_time_ms: f64,
) -> SolveOutcome {
    let diagnostics = DiagnosticsReport {
        warnings: vec![DiagnosticWarning {
            code: "ISOLATED_WORKER_FAILURE".to_string(),
            message,
            metric: solve_time_ms,
        }],
        ..DiagnosticsReport::default()
    };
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
        iterations: 0,
        solve_time_ms,
    }
}
