from __future__ import annotations

import json
import math
import os
from pathlib import Path

import pytest

from optir_py import OptirClient, OptirFfiError, default_config_dict, find_library

REPO_ROOT = Path(__file__).resolve().parent.parent


def _get_client() -> OptirClient:
    try:
        return OptirClient(find_library(REPO_ROOT))
    except OptirFfiError as exc:
        if os.environ.get("OPTIR_REQUIRE_FFI") == "1":
            raise AssertionError(f"OPTIR_REQUIRE_FFI=1 but optir_ffi library unavailable: {exc}") from exc
        pytest.skip(f"optir_ffi shared library not built: {exc}")


def test_python_in_memory_binding_solves_and_is_deterministic() -> None:
    client = _get_client()
    sample = json.loads(
        (REPO_ROOT / "samples" / "step1" / "allocation_qp" / "01_nominal.json").read_text(encoding="utf-8")
    )
    cfg = default_config_dict(deterministic_mode=True, default_change_penalty=0.5)

    out_a = client.solve(sample, cfg)
    out_b = client.solve(sample, cfg)

    assert out_a["status"] == "OPTIMAL"
    assert out_a["reason_code"] == "OPTIMAL"
    assert out_a["values"] == out_b["values"]
    assert out_a["constraint_duals"] == out_b["constraint_duals"]
    assert out_a["config_hash"] == out_b["config_hash"]


def test_python_in_memory_binding_handles_invalid_bounds() -> None:
    client = _get_client()
    sample = json.loads(
        (REPO_ROOT / "samples" / "step1" / "allocation_qp" / "04_infeasible_or_invalid.json").read_text(
            encoding="utf-8"
        )
    )
    out = client.solve(sample, default_config_dict(deterministic_mode=True))
    assert out["status"] == "FALLBACK"
    assert out["reason_code"] == "INVALID_BOUNDS"


def test_find_library_respects_env_override(monkeypatch: pytest.MonkeyPatch, tmp_path: Path) -> None:
    fake_lib = tmp_path / "custom_optir_ffi.so"
    fake_lib.write_bytes(b"")
    monkeypatch.setenv("OPTIR_FFI_LIB", str(fake_lib))
    assert find_library(REPO_ROOT) == fake_lib

    missing_lib = tmp_path / "missing_optir_ffi.so"
    monkeypatch.setenv("OPTIR_FFI_LIB", str(missing_lib))
    with pytest.raises(OptirFfiError, match="missing file"):
        find_library(REPO_ROOT)


def test_python_in_memory_binding_supports_unbounded_bounds() -> None:
    client = _get_client()
    base = {
        "schema_version": "0.1",
        "snapshot_id": "py_unbounded",
        "problem_class": "qp",
        "variables": [{"id": "x", "lower": -math.inf, "upper": math.inf, "linear_cost": -2.0}],
        "quad_terms": [{"var_i": "x", "var_j": "x", "value": 2.0}],
        "constraints": [
            {"id": "cap", "lower": None, "upper": 0.5, "entries": [{"var_id": "x", "value": 1.0}]},
        ],
    }
    out = client.solve(base, default_config_dict(deterministic_mode=True))
    assert out["status"] == "OPTIMAL"
    assert abs(out["values"]["x"] - 0.5) < 1e-5

    # Also verify invalid infinite sides and NaN are rejected cleanly before JSON serialization.
    bad_lower = {
        **base,
        "variables": [{"id": "x", "lower": math.inf, "upper": 1.0, "linear_cost": 0.0}],
    }
    with pytest.raises(OptirFfiError, match="invalid infinite lower bound"):
        client.solve(bad_lower)

    bad_upper = {
        **base,
        "variables": [{"id": "x", "lower": 0.0, "upper": -math.inf, "linear_cost": 0.0}],
    }
    with pytest.raises(OptirFfiError, match="invalid infinite upper bound"):
        client.solve(bad_upper)

    bad_nan = {
        **base,
        "variables": [{"id": "x", "lower": math.nan, "upper": 1.0, "linear_cost": 0.0}],
    }
    with pytest.raises(OptirFfiError, match="NaN is not allowed"):
        client.solve(bad_nan)
