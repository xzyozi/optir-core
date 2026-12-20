use std::panic::{catch_unwind, AssertUnwindSafe};
use std::slice;

use optir_core::{ClarabelSolver, OptimizationSnapshot, OptimizationSolver, SolveConfig};
use optir_runtime::ipc::{IpcRequest, IpcResponse, WireOutcome};

/// Owned UTF-8 JSON byte buffer crossing the C ABI boundary.
///
/// Must be released via [`optir_free_buffer`].
#[repr(C)]
pub struct OptirBuffer {
    pub ptr: *mut u8,
    pub len: usize,
    pub cap: usize,
    /// `0` when the buffer holds an `IpcResponse`, non-zero when it holds a UTF-8 error message.
    pub status: i32,
}

impl OptirBuffer {
    fn from_bytes(bytes: Vec<u8>, status: i32) -> Self {
        let mut boxed = bytes;
        let len = boxed.len();
        let cap = boxed.capacity();
        let ptr = boxed.as_mut_ptr();
        std::mem::forget(boxed);
        Self {
            ptr,
            len,
            cap,
            status,
        }
    }

    fn err(msg: String) -> Self {
        Self::from_bytes(msg.into_bytes(), 1)
    }
}

/// Solves an in-memory `IpcRequest` UTF-8 JSON buffer with zero disk I/O or subprocess spawn.
///
/// # Safety
/// `req_ptr` must be valid for reads of `req_len` bytes when `req_len > 0`.
#[no_mangle]
pub unsafe extern "C" fn optir_solve_buffer(req_ptr: *const u8, req_len: usize) -> OptirBuffer {
    let result = catch_unwind(AssertUnwindSafe(|| {
        if req_ptr.is_null() || req_len == 0 {
            return OptirBuffer::err("null or empty request buffer".to_string());
        }
        let bytes = slice::from_raw_parts(req_ptr, req_len);
        let req: IpcRequest = match serde_json::from_slice(bytes) {
            Ok(r) => r,
            Err(e) => return OptirBuffer::err(format!("invalid request JSON: {e}")),
        };
        let snapshot = match OptimizationSnapshot::try_from(req.snapshot) {
            Ok(s) => s,
            Err(msg) => return OptirBuffer::err(msg),
        };
        let config = SolveConfig::from(req.config);
        let solver = ClarabelSolver;
        let outcome = solver.solve(&snapshot, &config);
        let resp = IpcResponse {
            outcome: WireOutcome::from(&outcome),
        };
        match serde_json::to_vec(&resp) {
            Ok(out) => OptirBuffer::from_bytes(out, 0),
            Err(e) => OptirBuffer::err(format!("failed to encode response JSON: {e}")),
        }
    }));

    match result {
        Ok(buf) => buf,
        Err(_) => OptirBuffer::err("panic trapped at optir-ffi boundary".to_string()),
    }
}

/// Releases an [`OptirBuffer`] previously returned by [`optir_solve_buffer`].
///
/// # Safety
/// `buf` must either be zeroed/null or come unmodified from [`optir_solve_buffer`] exactly once.
#[no_mangle]
pub unsafe extern "C" fn optir_free_buffer(buf: OptirBuffer) {
    if !buf.ptr.is_null() && buf.cap > 0 {
        drop(Vec::from_raw_parts(buf.ptr, buf.len, buf.cap));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use optir_core::{ConstraintSpec, ProblemClass, SparseEntry, VariableSpec};
    use optir_runtime::ipc::{WireConfig, WireSnapshot};

    #[test]
    fn solve_buffer_round_trips_and_handles_null_safely() {
        let snap = OptimizationSnapshot {
            schema_version: "0.1".to_string(),
            snapshot_id: "ffi_smoke".to_string(),
            problem_class: ProblemClass::Lp,
            variables: vec![VariableSpec {
                id: "x0".to_string(),
                lower: 0.0,
                upper: 2.0,
                x_ref: 0.0,
                linear_cost: -1.0,
                cost_group: None,
                change_penalty_group: None,
                stage: 1,
            }],
            quad_terms: vec![],
            constraints: vec![ConstraintSpec {
                id: "cap".to_string(),
                lower: 0.0,
                upper: 0.75,
                entries: vec![SparseEntry {
                    var_id: "x0".to_string(),
                    value: 1.0,
                }],
                is_soft: false,
                slack_group_upper: None,
                slack_group_lower: None,
                stage: 1,
            }],
        };
        let req = IpcRequest {
            snapshot: WireSnapshot::from(&snap),
            config: WireConfig::from(&SolveConfig {
                deterministic_mode: true,
                ..SolveConfig::default()
            }),
        };
        let bytes = serde_json::to_vec(&req).unwrap();

        unsafe {
            let null_buf = optir_solve_buffer(std::ptr::null(), 0);
            assert_ne!(null_buf.status, 0);
            optir_free_buffer(null_buf);

            let ok_buf = optir_solve_buffer(bytes.as_ptr(), bytes.len());
            assert_eq!(ok_buf.status, 0);
            let out_slice = slice::from_raw_parts(ok_buf.ptr, ok_buf.len);
            let resp: IpcResponse = serde_json::from_slice(out_slice).unwrap();
            assert_eq!(resp.outcome.status, "OPTIMAL");
            assert!((resp.outcome.values["x0"] - 0.75).abs() < 1e-6);
            optir_free_buffer(ok_buf);
        }
    }
}
