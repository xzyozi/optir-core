"""Zero-dependency Python ctypes wrapper for the optir-ffi C ABI cdylib."""

from __future__ import annotations

import ctypes
import json
import math
import os
from pathlib import Path
import sys
from typing import Any


class OptirFfiError(RuntimeError):
    """Raised when the optir-ffi library cannot be loaded or rejects a request."""


class _OptirBuffer(ctypes.Structure):
    _fields_ = [
        ("ptr", ctypes.POINTER(ctypes.c_uint8)),
        ("len", ctypes.c_size_t),
        ("cap", ctypes.c_size_t),
        ("status", ctypes.c_int32),
    ]


def _lib_filename() -> str:
    if sys.platform == "darwin":
        return "liboptir_ffi.dylib"
    if sys.platform == "win32":
        return "optir_ffi.dll"
    return "liboptir_ffi.so"


def find_library(repo_root: Path | None = None) -> Path:
    """Locate the compiled optir_ffi shared library.

    Resolution order:
      1. ``OPTIR_FFI_LIB`` environment variable (must exist when set).
      2. Co-located inside the ``optir_py`` package directory.
      3. ``target/{release,debug}/<lib>`` under ``repo_root`` (or repository root).
    """
    filename = _lib_filename()
    env_override = os.environ.get("OPTIR_FFI_LIB")
    if env_override:
        env_path = Path(env_override)
        if not env_path.exists():
            raise OptirFfiError(f"OPTIR_FFI_LIB points to missing file: {env_path}")
        return env_path

    pkg_candidate = Path(__file__).resolve().parent / filename
    if pkg_candidate.exists():
        return pkg_candidate

    root = repo_root if repo_root is not None else Path(__file__).resolve().parent.parent
    for profile in ("release", "debug"):
        candidate = root / "target" / profile / filename
        if candidate.exists():
            return candidate
    raise OptirFfiError(
        f"Could not find {filename} (checked OPTIR_FFI_LIB, {pkg_candidate.parent}, and {root / 'target'}); "
        "build with `cargo build --release -p optir-ffi`"
    )


def default_config_dict(**overrides: Any) -> dict[str, Any]:
    """Return a full WireConfig dictionary matching optir-core SolveConfig::default()."""
    cfg: dict[str, Any] = {
        "group_weights": {},
        "ramp_limits": {},
        "default_change_penalty": 0.0,
        "default_slack_weight": 100.0,
        "slack_quad_weight": 100.0,
        "max_stage": None,
        "stage_abs_tol": 1e-6,
        "stage_rel_tol": 1e-5,
        "budget_ms": 50,
        "deterministic_mode": False,
        "max_iters": 200,
        "tol_gap_abs": 1e-8,
        "tol_gap_rel": 1e-8,
        "tol_feas": 1e-8,
        "active_primal_tol": 1e-6,
        "active_dual_tol": 1e-6,
        "verify_primal_tol": 1e-5,
        "scale_ratio_warn_threshold": 1e5,
        "weight_ratio_warn_threshold": 1e4,
        "min_linear_cost_for_ratio": 1e-3,
        "min_diag_quad_warn_threshold": 1e-8,
    }
    cfg.update(overrides)
    return cfg


def _encode_bound(value: Any, *, is_upper: bool) -> float | None:
    """Encode finite bounds as float and unbounded sides (None / +/-inf) as JSON null."""
    if value is None:
        return None
    val = float(value)
    if math.isinf(val):
        if is_upper and val > 0:
            return None
        if not is_upper and val < 0:
            return None
        side = "upper" if is_upper else "lower"
        raise OptirFfiError(f"invalid infinite {side} bound: {val}")
    if math.isnan(val):
        side = "upper" if is_upper else "lower"
        raise OptirFfiError(f"NaN is not allowed for {side} bound")
    return val


def _normalize_snapshot(snapshot: dict[str, Any]) -> dict[str, Any]:
    """Normalize optional fields from Step 1 JSON dicts to strict WireSnapshot shape."""
    return {
        "schema_version": snapshot["schema_version"],
        "snapshot_id": snapshot["snapshot_id"],
        "problem_class": snapshot["problem_class"],
        "variables": [
            {
                "id": v["id"],
                "lower": _encode_bound(v["lower"], is_upper=False),
                "upper": _encode_bound(v["upper"], is_upper=True),
                "x_ref": float(v.get("x_ref", 0.0)),
                "linear_cost": float(v.get("linear_cost", 0.0)),
                "cost_group": v.get("cost_group"),
                "change_penalty_group": v.get("change_penalty_group"),
                "stage": int(v.get("stage", 1)),
            }
            for v in snapshot.get("variables", [])
        ],
        "quad_terms": [
            {
                "var_i": q["var_i"],
                "var_j": q["var_j"],
                "value": float(q["value"]),
                "cost_group": q.get("cost_group"),
                "stage": int(q.get("stage", 1)),
            }
            for q in snapshot.get("quad_terms", [])
        ],
        "constraints": [
            {
                "id": c["id"],
                "lower": _encode_bound(c["lower"], is_upper=False),
                "upper": _encode_bound(c["upper"], is_upper=True),
                "entries": [{"var_id": e["var_id"], "value": float(e["value"])} for e in c["entries"]],
                "is_soft": bool(c.get("is_soft", False)),
                "slack_group_upper": c.get("slack_group_upper"),
                "slack_group_lower": c.get("slack_group_lower"),
                "stage": int(c.get("stage", 1)),
            }
            for c in snapshot.get("constraints", [])
        ],
    }


class OptirClient:
    """In-process Python client calling optir-core through the optir-ffi C ABI."""

    def __init__(self, library_path: Path | None = None) -> None:
        path = library_path if library_path is not None else find_library()
        self._lib = ctypes.CDLL(str(path))
        self._lib.optir_solve_buffer.argtypes = [ctypes.POINTER(ctypes.c_uint8), ctypes.c_size_t]
        self._lib.optir_solve_buffer.restype = _OptirBuffer
        self._lib.optir_free_buffer.argtypes = [_OptirBuffer]
        self._lib.optir_free_buffer.restype = None

    def solve(self, snapshot: dict[str, Any], config: dict[str, Any] | None = None) -> dict[str, Any]:
        """Solve one OptimizationSnapshot dict in memory and return the SolveOutcome dict."""
        req_cfg = config if config is not None else default_config_dict()
        payload = json.dumps(
            {
                "snapshot": _normalize_snapshot(snapshot),
                "config": req_cfg,
            },
            allow_nan=False,
        ).encode("utf-8")

        arr = (ctypes.c_uint8 * len(payload)).from_buffer_copy(payload)
        buf = self._lib.optir_solve_buffer(arr, len(payload))
        try:
            raw = ctypes.string_at(buf.ptr, buf.len) if buf.len > 0 else b""
            text = raw.decode("utf-8")
            if buf.status != 0:
                raise OptirFfiError(text)
            parsed: dict[str, Any] = json.loads(text)
            outcome: dict[str, Any] = parsed["outcome"]
            return outcome
        finally:
            self._lib.optir_free_buffer(buf)
