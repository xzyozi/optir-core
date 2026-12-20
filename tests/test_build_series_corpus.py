from __future__ import annotations

from datetime import datetime, timedelta
import math
from pathlib import Path
import sys

sys.path.insert(0, str(Path(__file__).resolve().parent.parent))

from tools.build_series_corpus import build_snapshots


def test_build_snapshots_is_domain_agnostic_and_well_scaled() -> None:
    base = datetime(2023, 1, 1, 0, 0)
    n = 40
    ts = [base + timedelta(minutes=15 * i) for i in range(n)]
    s0 = [100.0 * math.exp(0.001 * i + 0.01 * math.sin(i * 0.4)) for i in range(n)]
    s1 = [50.0 * math.exp(-0.0005 * i + 0.008 * math.cos(i * 0.3)) for i in range(n)]

    snaps = build_snapshots(
        aligned_ts=ts,
        series_values=[s0, s1],
        window=16,
        stride=8,
        max_snapshots=10,
        period_tag="synthetic",
    )
    assert len(snaps) == 3
    for snap in snaps:
        assert snap["schema_version"] == "0.1"
        assert snap["problem_class"] == "qp"
        assert [v["id"] for v in snap["variables"]] == ["u_0", "u_1"]
        assert any(q["var_i"] != q["var_j"] for q in snap["quad_terms"])
        assert any(c["is_soft"] for c in snap["constraints"])
        for v in snap["variables"]:
            assert math.isfinite(v["linear_cost"])
            assert -2.0 <= v["linear_cost"] <= 2.0
