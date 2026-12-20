use std::io::{self, Read, Write};
use std::process::ExitCode;

use optir_core::{ClarabelSolver, OptimizationSnapshot, OptimizationSolver, SolveConfig};
use optir_runtime::ipc::{IpcRequest, IpcResponse, WireOutcome};

fn main() -> ExitCode {
    match run_worker() {
        Ok(()) => ExitCode::SUCCESS,
        Err(msg) => {
            eprintln!("optir-worker error: {msg}");
            ExitCode::from(1)
        }
    }
}

fn run_worker() -> Result<(), String> {
    let mut input = Vec::new();
    io::stdin()
        .read_to_end(&mut input)
        .map_err(|e| format!("failed to read stdin pipe: {e}"))?;

    let req: IpcRequest =
        serde_json::from_slice(&input).map_err(|e| format!("failed to decode IPC request: {e}"))?;
    let snapshot = OptimizationSnapshot::try_from(req.snapshot)?;
    let config = SolveConfig::from(req.config);

    let solver = ClarabelSolver;
    let outcome = solver.solve(&snapshot, &config);
    let resp = IpcResponse {
        outcome: WireOutcome::from(&outcome),
    };
    let output =
        serde_json::to_vec(&resp).map_err(|e| format!("failed to encode IPC response: {e}"))?;

    let mut stdout = io::stdout();
    stdout
        .write_all(&output)
        .map_err(|e| format!("failed to write stdout pipe: {e}"))?;
    stdout
        .flush()
        .map_err(|e| format!("failed to flush stdout pipe: {e}"))?;
    Ok(())
}
