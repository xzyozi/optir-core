from __future__ import annotations

import json
import math
from pathlib import Path
from typing import Any

SAMPLES_ROOT = Path(__file__).resolve().parent.parent / "samples" / "step1"
PATTERN_DIRS = ("allocation_qp", "sequential_ctrl")
EXPECTED_FILES = (
    "01_nominal.json",
    "02_active_bound.json",
    "03_soft_violation.json",
    "04_infeasible_or_invalid.json",
)
FORBIDDEN_DOMAIN_KEYS = {
    "voltage",
    "bus",
    "branch",
    "feeder",
    "tap",
    "ticker",
    "symbol",
    "currency",
    "portfolio",
}


def _load_sample(pattern: str, filename: str) -> dict[str, Any]:
    path = SAMPLES_ROOT / pattern / filename
    assert path.exists(), f"Missing Step 1 sample: {path}"
    return json.loads(path.read_text(encoding="utf-8"))


def _collect_all_keys(obj: Any) -> set[str]:
    keys: set[str] = set()
    if isinstance(obj, dict):
        for k, v in obj.items():
            keys.add(str(k).lower())
            keys.update(_collect_all_keys(v))
    elif isinstance(obj, list):
        for item in obj:
            keys.update(_collect_all_keys(item))
    return keys


def test_step1_sample_inventory_is_complete() -> None:
    for pattern in PATTERN_DIRS:
        for filename in EXPECTED_FILES:
            data = _load_sample(pattern, filename)
            assert data["schema_version"] == "0.1"
            assert data["problem_class"] in {"lp", "qp"}
            assert isinstance(data["snapshot_id"], str) and data["snapshot_id"]
            assert len(data["variables"]) >= 2
            assert len(data["constraints"]) >= 1


def test_step1_samples_contain_no_domain_specific_flags_or_units() -> None:
    for pattern in PATTERN_DIRS:
        for filename in EXPECTED_FILES:
            data = _load_sample(pattern, filename)
            keys = _collect_all_keys(data)
            overlap = keys & FORBIDDEN_DOMAIN_KEYS
            assert not overlap, f"Domain-specific key leaked into IR ({pattern}/{filename}): {overlap}"


def test_step1_variable_and_constraint_references_are_consistent() -> None:
    for pattern in PATTERN_DIRS:
        for filename in EXPECTED_FILES:
            data = _load_sample(pattern, filename)
            var_ids = [v["id"] for v in data["variables"]]
            assert len(var_ids) == len(set(var_ids)), f"Duplicate var id in {pattern}/{filename}"
            var_set = set(var_ids)

            con_ids = [c["id"] for c in data["constraints"]]
            assert len(con_ids) == len(set(con_ids)), f"Duplicate constraint id in {pattern}/{filename}"

            for q in data["quad_terms"]:
                assert q["var_i"] in var_set
                assert q["var_j"] in var_set
                assert math.isfinite(q["value"])

            for c in data["constraints"]:
                for entry in c["entries"]:
                    assert entry["var_id"] in var_set
                    assert math.isfinite(entry["value"])


def test_step1_valid_samples_are_well_scaled_and_consistent() -> None:
    for pattern in PATTERN_DIRS:
        for filename in EXPECTED_FILES[:3]:
            data = _load_sample(pattern, filename)
            nonzero_abs: list[float] = []
            for v in data["variables"]:
                assert math.isfinite(v["lower"]) and math.isfinite(v["upper"])
                assert v["lower"] <= v["upper"]
                if abs(v["linear_cost"]) > 0:
                    nonzero_abs.append(abs(v["linear_cost"]))
            for c in data["constraints"]:
                assert math.isfinite(c["lower"]) and math.isfinite(c["upper"])
                assert c["lower"] <= c["upper"]
                for entry in c["entries"]:
                    if abs(entry["value"]) > 0:
                        nonzero_abs.append(abs(entry["value"]))

            ratio = max(nonzero_abs) / min(nonzero_abs)
            assert ratio <= 1e4, f"Unexpectedly large scale ratio in valid sample {pattern}/{filename}: {ratio}"


def test_step1_soft_violation_and_off_diagonal_scenarios_exist() -> None:
    alloc_nominal = _load_sample("allocation_qp", "01_nominal.json")
    assert any(q["var_i"] != q["var_j"] for q in alloc_nominal["quad_terms"]), (
        "allocation_qp should exercise off-diagonal quadratic covariance terms"
    )

    for pattern in PATTERN_DIRS:
        soft_sample = _load_sample(pattern, "03_soft_violation.json")
        soft_cons = [c for c in soft_sample["constraints"] if c["is_soft"]]
        assert len(soft_cons) >= 1
        assert soft_cons[0]["slack_group_upper"] is not None
        assert soft_cons[0]["slack_group_lower"] is not None


def test_step1_abnormal_samples_trigger_expected_diagnostic_conditions() -> None:
    alloc_bad = _load_sample("allocation_qp", "04_infeasible_or_invalid.json")
    assert any(v["lower"] > v["upper"] for v in alloc_bad["variables"])

    seq_bad = _load_sample("sequential_ctrl", "04_infeasible_or_invalid.json")
    entries = [abs(e["value"]) for c in seq_bad["constraints"] for e in c["entries"] if e["value"] != 0]
    assert max(entries) / min(entries) >= 1e9
