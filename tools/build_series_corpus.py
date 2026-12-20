"""Convert arbitrary aligned timestamped CSV series into generic OptimizationSnapshot JSONs.

Uses strictly causal (past-only) rolling returns, empirical correlations, and dimensionless
scaling. Contains zero domain-specific identifiers or constants.
"""

from __future__ import annotations

import argparse
import csv
from datetime import datetime
import json
import math
from pathlib import Path
from typing import Any


def parse_timestamp(raw: str) -> datetime:
    """Parse common timestamp formats including DD.MM.YYYY HH:MM:SS.fff and ISO-8601."""
    text = raw.strip()
    for fmt in ("%d.%m.%Y %H:%M:%S.%f", "%d.%m.%Y %H:%M:%S", "%Y-%m-%d %H:%M:%S", "%Y-%m-%dT%H:%M:%S"):
        try:
            return datetime.strptime(text, fmt)
        except ValueError:
            continue
    return datetime.fromisoformat(text)


def load_series_csv(
    path: Path,
    time_col: str,
    value_col: str,
    start_year: int | None,
    end_year: int | None,
) -> dict[datetime, float]:
    """Load one timestamped series filtered optionally by inclusive year bounds."""
    out: dict[datetime, float] = {}
    with path.open("r", encoding="utf-8", newline="") as fh:
        reader = csv.DictReader(fh)
        for row in reader:
            raw_ts = row.get(time_col)
            raw_val = row.get(value_col)
            if raw_ts is None or raw_val is None:
                continue
            ts = parse_timestamp(raw_ts)
            if start_year is not None and ts.year < start_year:
                continue
            if end_year is not None and ts.year > end_year:
                continue
            val = float(raw_val)
            if math.isfinite(val) and val > 0.0:
                out[ts] = val
    return out


def mean_std(values: list[float]) -> tuple[float, float]:
    n = len(values)
    if n == 0:
        return 0.0, 0.0
    mu = sum(values) / n
    if n == 1:
        return mu, 0.0
    var = sum((x - mu) * (x - mu) for x in values) / (n - 1)
    return mu, math.sqrt(max(var, 0.0))


def build_snapshots(
    aligned_ts: list[datetime],
    series_values: list[list[float]],
    window: int,
    stride: int,
    max_snapshots: int,
    period_tag: str,
    ridge: float = 0.05,
    soft_band: float = 0.60,
) -> list[dict[str, Any]]:
    """Build dimensionless single-slice QP snapshots using strictly past-only windows."""
    n_assets = len(series_values)
    n_rows = len(aligned_ts)
    if n_assets < 2 or n_rows <= window + 2:
        return []

    log_rets: list[list[float]] = []
    for s in series_values:
        r = [math.log(s[i] / s[i - 1]) for i in range(1, n_rows)]
        log_rets.append(r)

    ret_len = n_rows - 1
    snapshots: list[dict[str, Any]] = []
    for end_idx in range(window, ret_len, stride):
        if len(snapshots) >= max_snapshots:
            break
        start_idx = end_idx - window
        slices = [log_rets[a][start_idx:end_idx] for a in range(n_assets)]
        stats = [mean_std(sl) for sl in slices]
        vols = [st[1] for st in stats]
        valid_vols = [v for v in vols if v > 1e-12]
        if len(valid_vols) != n_assets:
            continue

        avg_vol = sum(valid_vols) / n_assets
        # Standardized returns (dimensionless) for empirical correlation matrix.
        z_slices = [[(x - stats[a][0]) / vols[a] for x in slices[a]] for a in range(n_assets)]

        variables: list[dict[str, Any]] = []
        for a in range(n_assets):
            # Causal signal: normalized trailing mean return scaled to [-2, 2].
            signal = (stats[a][0] / vols[a]) * math.sqrt(window)
            clipped_sig = max(-2.0, min(2.0, signal))
            variables.append(
                {
                    "id": f"u_{a}",
                    "lower": -0.5,
                    "upper": 0.5,
                    "x_ref": 0.0,
                    "linear_cost": round(-clipped_sig, 8),
                    "cost_group": "signal_linear",
                    "change_penalty_group": "change_quad",
                    "stage": 1,
                }
            )

        quad_terms: list[dict[str, Any]] = []
        for i in range(n_assets):
            for j in range(i, n_assets):
                cov_ij = sum(z_slices[i][k] * z_slices[j][k] for k in range(window)) / (window - 1)
                if i == j:
                    val = cov_ij + ridge
                else:
                    val = max(-0.99, min(0.99, cov_ij))
                quad_terms.append(
                    {
                        "var_i": f"u_{i}",
                        "var_j": f"u_{j}",
                        "value": round(val, 8),
                        "cost_group": "cov_quad",
                        "stage": 1,
                    }
                )

        # Normalized volatility-weighted soft constraint exercises slack under uneven regimes.
        vol_ratios = [round(max(0.25, min(4.0, vols[a] / avg_vol)), 6) for a in range(n_assets)]
        constraints: list[dict[str, Any]] = [
            {
                "id": "net_balance",
                "lower": -0.20,
                "upper": 0.20,
                "entries": [{"var_id": f"u_{a}", "value": 1.0} for a in range(n_assets)],
                "is_soft": False,
                "slack_group_upper": None,
                "slack_group_lower": None,
                "stage": 1,
            },
            {
                "id": "vol_weighted_soft_band",
                "lower": -soft_band,
                "upper": soft_band,
                "entries": [{"var_id": f"u_{a}", "value": vol_ratios[a]} for a in range(n_assets)],
                "is_soft": True,
                "slack_group_upper": "band_slack_upper",
                "slack_group_lower": "band_slack_lower",
                "stage": 1,
            },
        ]

        ts_label = aligned_ts[end_idx].strftime("%Y%m%d_%H%M")
        snapshots.append(
            {
                "schema_version": "0.1",
                "snapshot_id": f"{period_tag}_{len(snapshots):04d}_{ts_label}",
                "problem_class": "qp",
                "metadata": {
                    "structure_pattern": "empirical_series_qp",
                    "period_tag": period_tag,
                    "window": window,
                    "n_assets": n_assets,
                },
                "variables": variables,
                "quad_terms": quad_terms,
                "constraints": constraints,
            }
        )
    return snapshots


def parse_args() -> argparse.Namespace:
    parser = argparse.ArgumentParser(description="Build generic OptimizationSnapshot corpus from CSV series.")
    parser.add_argument("csv_paths", nargs="+", type=Path, help="Input CSV files (at least 2).")
    parser.add_argument("--out-dir", required=True, type=Path, help="Output directory for JSON snapshots.")
    parser.add_argument("--time-col", default="Gmt time", help="Timestamp column name.")
    parser.add_argument("--value-col", default="Close", help="Positive numeric value column name.")
    parser.add_argument("--start-year", type=int, default=None, help="Inclusive start year filter.")
    parser.add_argument("--end-year", type=int, default=None, help="Inclusive end year filter.")
    parser.add_argument("--window", type=int, default=96, help="Causal rolling window length.")
    parser.add_argument("--stride", type=int, default=96, help="Step size between emitted snapshots.")
    parser.add_argument("--max-snapshots", type=int, default=200, help="Maximum snapshots to emit.")
    parser.add_argument("--period-tag", default="series", help="Prefix tag for snapshot IDs.")
    return parser.parse_args()


def main() -> int:
    args = parse_args()
    if len(args.csv_paths) < 2:
        raise SystemExit("at least 2 CSV series files are required")

    loaded = [load_series_csv(p, args.time_col, args.value_col, args.start_year, args.end_year) for p in args.csv_paths]
    common_ts = sorted(set.intersection(*(set(d.keys()) for d in loaded)))
    series_values = [[d[ts] for ts in common_ts] for d in loaded]
    snapshots = build_snapshots(
        aligned_ts=common_ts,
        series_values=series_values,
        window=args.window,
        stride=args.stride,
        max_snapshots=args.max_snapshots,
        period_tag=args.period_tag,
    )

    args.out_dir.mkdir(parents=True, exist_ok=True)
    for snap in snapshots:
        out_path = args.out_dir / f"{snap['snapshot_id']}.json"
        out_path.write_text(json.dumps(snap, indent=2) + "\n", encoding="utf-8")

    print(f"aligned_rows={len(common_ts)} emitted_snapshots={len(snapshots)} out_dir={args.out_dir}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
