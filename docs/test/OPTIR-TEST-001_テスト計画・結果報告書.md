---
title: "テスト計画・結果報告書"
document_type: "test_plan_report"
document_number: "OPTIR-TEST-001"
document_role: "evidence"
ssot_scope: "test_evidence"
status: "approved"
version: "0.4"
created_at: "2026-12-20"
updated_at: "2026-12-20"
author: "xzyozi"
owner: "xzyozi"
purpose: "Step 1 サンプル契約テストおよび Step 2 Rust コア・CLI 結合テストの検証計画、ケース対応、実測結果を記録するため"
related_documents:
  - "ドキュメントガバナンス（相対パス: ../README.md）"
  - "OPTIR-REQ-001 要件定義書（相対パス: ../features/OPTIR-REQ-001_汎用制約最適化コアMVP要件定義書.md）"
  - "OPTIR-DD-001 最適化コア詳細設計書（相対パス: ../design/OPTIR-DD-001_最適化コア詳細設計書.md）"
  - "OPTIR-ENV-001 環境・開発基盤仕様書（相対パス: ../setup/OPTIR-ENV-001_環境・開発基盤仕様書.md）"
---

# テスト計画・結果報告書
**optir-core MVP v0.1 Step 1–2 検証計画および実行結果**

---

## 1. 目的・対象範囲

- **目的**: Step 1（汎用サンプル 8 断面による表現可能性・スケール検証）および Step 2（Rust 最適化コア・リプレイ/A-B CLI の機能・非機能挙動）が要件と詳細設計の契約を満たすことを検証する。
- **テスト対象**:
  - `samples/step1/`（`allocation_qp` / `sequential_ctrl` 各 4 断面）
  - `crates/optir-core`（インメモリ診断・求解・自己検算・メタデータ生成）
  - `crates/optir-cli`（外部 JSON デコード、TOML プロファイル読込、`replay`、`ab` 比較）
  - `crates/optir-runtime`（第2層 `Verifier`・`Fallback` 強制境界、オンメモリパイプ隔離 `A-02`、汎用 2 パターン検証アダプタ `AC-02`）
- **対象外**: Step 3 で扱う外部アダプタ固有 `Verifier`（非線形物理検算等）結合および隔離プロセス IPC 境界。
- **関連文書**: [OPTIR-REQ-001](../features/OPTIR-REQ-001_汎用制約最適化コアMVP要件定義書.md)、[OPTIR-DD-001](../design/OPTIR-DD-001_最適化コア詳細設計書.md)、[OPTIR-ENV-001](../setup/OPTIR-ENV-001_環境・開発基盤仕様書.md)

## 2. テスト戦略・合格基準

- [x] 単体テスト（Rust `core_tests.rs`）
- [x] 結合テスト（Rust `cli_integration.rs`）
- [x] 回帰テスト / サンプル契約テスト（Python `pytest`）
- **選択理由**: コアの純粋インメモリ境界を `core_tests.rs` で検証し、外部 JSON 層および Step 1 コーパスとの往復を `cli_integration.rs` と `pytest` で分離検証するため。
- **合格基準**: [OPTIR-ENV-001](../setup/OPTIR-ENV-001_環境・開発基盤仕様書.md) の `QG-001`〜`QG-005` がすべてエラー 0 件・スキップなしで合格すること。
- **適用する品質ゲート**: `QG-001`, `QG-002`, `QG-003`, `QG-004`, `QG-005`, `QG-006`（[OPTIR-ENV-001 §4](../setup/OPTIR-ENV-001_環境・開発基盤仕様書.md#4-品質ゲート定義ssot)）。

### 2.1 テスト対象の Seam

| Seam / 公開インターフェース | 確認する振る舞い | テスト対象外の内部実装 |
| :--- | :--- | :--- |
| `ClarabelSolver::solve` | 診断拒否、決定性、設定追従、`W/U/L` スラック、多段階優先、反復上限退避 | Clarabel 内部 KKT 行列分解アルゴリズム |
| `optir-cli` (`replay` / `ab`) | Step 1 サンプル 8 断面の往復、異常警告出力、退縮ケース抽出 | 端末出力フォーマット装飾 |
| `samples/step1/` 契約 (`pytest`) | ドメイン固有キー非混入、参照整合性、無次元化スケール範囲 | 将来のアダプタ固有前処理 |

---

## 3. テストケース一覧と根拠対応

| テストID | 対応要件 (`TR` / `AC`) | 実装テストファイル・関数名 | 検証内容 |
| :--- | :--- | :--- | :--- |
| `TC-001` | `TR-001`, `AC-05` | `core_tests::rejects_non_finite_and_unsupported_schema` | `schema_version="99.0"` で `UnsupportedSchema`、`NaN` で `InvalidInput` を返す |
| `TC-002` | `TR-002`, `N-01` | `core_tests::deterministic_mode_is_bitwise_reproducible` | 2 回実行で解・双対・`config_hash` が完全一致する |
| `TC-003` | `TR-003`, `AC-01` | `core_tests::external_config_changes_behavior_without_modifying_snapshot` | スナップショット不変でランプ幅・変更ペナルティ設定変更が解とハッシュへ反映される |
| `TC-004` | `TR-004`, `F-05` | `core_tests::soft_constraint_splits_upper_and_lower_slack` | 上限超過時に `slacks.upper ≈ 0.5`、`slacks.lower ≈ 0.0` を得る |
| `TC-005` | `TR-005`, `F-04` | `core_tests::lexicographic_stages_preserve_priority_over_secondary_cost` | Stage 1 変数の最適値を維持したまま Stage 2 目的を最小化する |
| `TC-006` | `TR-006`, `AC-06` | `core_tests::max_iter_limit_triggers_deterministic_fallback` | `max_iters=1` 到達時に `Fallback`（`ReasonCode::MaxIter`）を返す |
| `TC-007` | `TR-007`, `AC-03` | `cli_integration::replay_solves_valid_samples_and_flags_abnormal_samples` | Step 1 全 8 断面を再実行し、正常系 6 件 `OPTIMAL`、異常系 2 件 `FALLBACK`＋警告を確認 |
| `TC-008` | `TR-008`, `AC-04` | `cli_integration::ab_detects_regressions_when_candidate_degrades_weights` | 意図的悪化設定で `regressions` が空でないことを機械的に検知する |
| `TC-009` | `N-06`, `A-01` | `tests/test_step1_ir_samples.py`（6 ケース）＋ `tests/test_sample.py`（1 ケース） | ドメイン固有キー非混入、参照整合性、スケール比、異常条件設定を検査 |
| `TC-010` | `TR-006`, `N-02`, `AC-06` | `core_tests::budget_ms_zero_triggers_timeout_fallback` | 非決定モードで `budget_ms=0` 指定時に `Fallback`（`ReasonCode::Timeout`）を返す |
| `TC-011` | `TR-005`, `F-04` | `core_tests::lexicographic_slack_locks_with_default_tol_for_linear_and_quad_stage1` | 非ゼロ最適スラック（`0.5`）を持つ Stage 1 で線形・二次とも既定 `ε_lex` にて安定収束することを確認 |
| `TC-012` | `A-02` | `runtime_integration::in_process_and_isolated_process_produce_equivalent_outcomes` | 同一プロセス実行とオンメモリパイプ隔離実行で解・反復・`config_hash` が一致（誤差 `< 1e-12`） |
| `TC-013` | `A-02`, `N-02`, `AC-06` | `runtime_integration::isolated_process_enforces_wall_clock_timeout_without_crashing_parent` | 応答停止ワーカーを壁時計上限で強制停止し、親プロセスへ波及せず `Fallback (Timeout)` を返す |
| `TC-014` | `A-02`, `N-02` | `runtime_integration::isolated_process_survives_worker_crash` | 異常終了ワーカー（exit 42）に対し親プロセスが安全に `Fallback (Numerical)` を返す |
| `TC-015` | `N-03`, `AC-06` | `runtime_integration::verifier_ng_cannot_bypass_and_triggers_deterministic_fallback` | ソルバが `Optimal` でも `Verifier` 強制 NG でバイパス不能とし `VerifyNg`＋`x_ref` 保持・監査ログを返す |
| `TC-016` | `AC-02`, `N-04`, `S-01` | `runtime_integration::two_generic_adapters_pass_with_zero_core_diff` | `optir-core` 無変更のまま汎用 2 パターン（配分 QP・弱非線形逐次再線形化制御）の往復・`Relinearize`・監査ログを確認 |
| `TC-017` | `A-01`, `F-02`, `F-07` | `tests/test_build_series_corpus.py::test_build_snapshots_is_domain_agnostic_and_well_scaled` | 汎用時系列 CSV 変換ツールがドメイン固有キー非混入・無次元化・因果ウィンドウを守って `OptimizationSnapshot` を生成する |
| `TC-018` | `F-03`, `#19` | `core_tests::tiny_linear_signal_does_not_trigger_weight_ratio_noise` | 極小一次信号・弱非対角相関項で `LARGE_WEIGHT_RATIO` 誤警告を抑止し、通常の過大重み比は引き続き警告する |
| `TC-019` | `#20` | `optir_ffi::tests::solve_buffer_round_trips_and_handles_null_safely` | C ABI `optir_solve_buffer` が RAM 上で正常往復し、null/空バッファを安全に拒否する |
| `TC-020` | `#20`, `N-01` | `tests/test_optir_py.py`（2 ケース） | Python `OptirClient`（`ctypes`）が `liboptir_ffi` 経由で決定的に最適解・`INVALID_BOUNDS` 退避を返す |
| `TC-021` | `QG-004` | `tests/test_optir_py.py::test_find_library_respects_env_override`＋`ci-python.yml` | `optir_py` をパッケージ直接インポートし、`OPTIR_FFI_LIB` 上書き・不在エラー拒否、および `OPTIR_REQUIRE_FFI=1` での実結合非スキップを検証 |

---

## 4. 実行結果と証跡（2026-12-20 実施）

- **実行環境**: macOS / `rustc 1.99.0` / `cargo 1.99.0` / Python 3.12.15（`uv` 環境）

| ゲートID | 実行コマンド | 結果 | 件数・補足 |
| :--- | :--- | :---: | :--- |
| `QG-001` | `cargo fmt --all --check` | 合格 | 差分 0 件 |
| `QG-002` | `cargo clippy --workspace --all-targets --locked -- -D warnings` | 合格 | 警告 0 件 |
| `QG-003` | `cargo test --workspace --locked` | 合格 | 20 passed / 0 failed（`optir-core` 9 件、`optir-cli` 5 件、`optir-runtime` 5 件、`optir-ffi` 1 件） |
| `QG-004` | `uv run --no-sync ruff` / `mypy` / `pytest -v` | 合格 | 静的解析・型検査 0 件、`pytest` 7 passed / 0 failed |
| `QG-005` | `python3 .github/scripts/validate_docs.py docs README.md` | 合格 | 検証 36 件 / エラー 0 件（新規・更新文書での警告 0 件） |

### 代表リプレイ実測値（Step 2 CLI）

- `samples/step1/allocation_qp/03_soft_violation.json`：`status = OPTIMAL`、反復 14 回、計算時間 `2.62 ms`、最大主残差 `5.69e-10`、`active_constraints = 2` 件
- `samples/step1/sequential_ctrl/03_soft_violation.json`：`status = OPTIMAL`、反復 15 回、計算時間 `2.71 ms`、最大主残差 `2.42e-12`、`slacks.obs_band_soft_0.upper = 0.0200`（`SOFT_UPPER_VIOLATED`）

---

## 5. Step 2 実証検証実験の結果（`step2_validation.rs` / 2026-12-20）

実行コマンド：`cargo run --release -p optir-core --example step2_validation`（Issues `#8`〜`#11` の未確定仮説を定量検証）。

### 5.1 実験1：`active_constraints` 閾値スイープ（`#8`）

| ケース | 非活性制約の双対 | 冗長・接触制約の双対 | `1e-10`〜`1e-4` での分類結果 |
| :--- | ---: | ---: | :--- |
| 1A: 縮退主頂点（内点法の解析中心で双対分配） | `-2.42e-11` | `0.25019` | すべてで `binding_lower`, `redundant_touch`, `soft_violated` を抽出 |
| 1B: 理論双対ゼロの接点制約（二次目的の内点最小） | `-4.38e-11` | `4.46e-5` | すべてで `binding_lower`, `redundant_touch` を抽出 |

- **知見**: 非活性制約（`~1e-11`）は既定値 `active_primal_tol = active_dual_tol = 1e-6` で確実に除外できる。一方、内点法（Clarabel）は縮退頂点では双対最適面の解析中心を返し、理論ゼロの二次接点でも停止基準 `tol_gap_abs = 1e-8` に対し `O(sqrt(tol_gap)) ≈ 4.46e-5` の双対残渣を残すため、限界感度の厳密判定にはフラグだけでなく `constraint_duals` の数値確認が必要である。

### 5.2 実験2：辞書式 `ε_lex`・`slack_quad_weight`・非対角二次項スイープ（`#9`）

非ゼロ最適スラック（`slack_u = 0.5`）を強制する 2 段階問題で測定した。

| ケース | `stage_abs_tol` / `stage_rel_tol` | `status` (`reason`) | Stage 1 目的値（事後再評価） | `slack_u` | 反復回数 | 警告 |
| :--- | ---: | :--- | ---: | ---: | ---: | :--- |
| A: 二次スラック（`100.0`, SOC 厳密拘束） | `0` / `0`〜`1e-8` / `1e-8` | `Optimal` | `30.000000` | `0.500000` | 20 | なし |
| A: 二次スラック（`100.0`, SOC 厳密拘束） | `1e-6` / `1e-5`（既定） | `Optimal` | `30.000000` | `0.500003` | 21 | なし |
| A: 二次スラック（`100.0`, SOC 厳密拘束） | `1e-4` / `1e-4` | `Optimal` | `30.000000` | `0.500027` | 21 | なし |
| B: 線形スラックのみ（`0.0`, 線形拘束） | `0` / `0`〜`1e-8` / `1e-8` | `Fallback` (`MaxIter`) | — | — | 206 | なし |
| B: 線形スラックのみ（`0.0`, 線形拘束） | `1e-6` / `1e-5`（既定） | `Optimal` | `5.000000` | `0.500005` | 13 | なし |
| B: 線形スラックのみ（`0.0`, 線形拘束） | `1e-4` / `1e-4` | `Optimal` | `5.000000` | `0.500050` | 13 | なし |
| C: 非対角 QP Stage 1（接平面線形化） | `0` / `0`〜`1e-4` / `1e-4` | `Optimal` | `-0.333333`（→ `0.292395`） | — | — | `STAGE_OFFDIAG_LINEARIZED` |

- **知見**: 線形 Stage 1 では `ε_lex <= 1e-8` で全件 `MaxIter` 退避となる一方、既定値 `stage_abs_tol = 1e-6`, `stage_rel_tol = 1e-5` は二次・線形双方で安定収束した。また、非対角 QP を Stage 1 に置くケースで最適点が実行可能領域内部（勾配ゼロ）にあると、接平面線形化では Stage 1 最適点を保持できず目的値が `-0.333333` から `+0.292395` へドリフトすること（ただし `STAGE_OFFDIAG_LINEARIZED` 警告が必ず発出されること）を実測確認した。非対角二次 Stage 1 の厳密保持には今後の Cholesky/PSD SOC エピグラフ対応が必要である。

### 5.3 実験3：数値条件数・スケーリングスイープ（`#10`）

- **3A（制約係数レンジ `1e0`〜`1e12`）・3B（重み倍率 `1e0`〜`1e10`）**: 対角スケーリング可能な 2 変数 QP では Clarabel の自動平衡化が効き全範囲で `Optimal`・`primal_res = 0.00e0` を維持。`LARGE_COEFF_RANGE`（`> 1e5`）および `LARGE_WEIGHT_RATIO`（`> 1e4`）は設計衛生警告として期待通り発出された。
- **3D（極小対角二次項 `1e-2`〜`1e-12`）**: `1e-6` 以上で `LARGE_WEIGHT_RATIO`、`1e-10` 以下で `TINY_QUAD_DIAG` が期待通り発出された。
- **3C（近共線制約 `a2 = [1, 1 + delta]`、真の解 `(u0, u1) = (0.5, 0.5)`）**:

| `delta` | `status` | `primal_res` | `u0` | `u1` |
| ---: | :--- | ---: | ---: | ---: |
| `1e-2`〜`1e-4` | `Optimal` | `2.22e-16` | `0.5000` | `0.5000` |
| `1e-6` | `Optimal` | `1.47e-13` | `0.5000` | `0.5000` |
| `1e-8` | `Optimal` | `2.23e-9` | `0.7130` | `0.2870` |
| `1e-10` | `Optimal` | `5.10e-13` | `0.5052` | `0.4948` |
| `1e-12` | `Optimal` | `0.00e0` | `0.5000` | `0.5000` |

- **知見**: 係数比 `max/min` が `1.01` 程度の近共線行列では、事前スケーリング比警告も残差検算（`2.23e-9`）も通過したまま解が最大 42% ずれる（`delta = 1e-8`）。行列条件数・ランク診断は将来の `F-03` 拡張候補とする。

### 5.4 実験4：規模別レイテンシ・決定性・`budget_ms` 打ち切り（`#11`）

帯状疎 QP に対する各 20 試行（計 120 試行、release ビルド、`deterministic_mode = true`）。

| `n_vars` | `n_cons` | 成功 | `p50_ms` | `p95_ms` | `p99_ms` | 平均反復 | 最大残差 | ビット完全一致 |
| ---: | ---: | :---: | ---: | ---: | ---: | ---: | ---: | :---: |
| 10 | 3 | 20/20 | 0.101 | 0.127 | 0.142 | 8.1 | `0.00e0` | YES |
| 50 | 11 | 20/20 | 0.380 | 0.430 | 0.461 | 8.2 | `0.00e0` | YES |
| 100 | 21 | 20/20 | 0.657 | 0.721 | 0.747 | 8.2 | `0.00e0` | YES |
| 200 | 41 | 20/20 | 1.115 | 1.240 | 1.264 | 8.2 | `0.00e0` | YES |
| 500 | 101 | 20/20 | 2.661 | 2.897 | 2.901 | 8.2 | `0.00e0` | YES |
| 1000 | 201 | 20/20 | 5.202 | 5.585 | 5.681 | 8.3 | `0.00e0` | YES |

- 全規模で反復回数ほぼ一定（`8.1`〜`8.3` 回）・計算時間は変数数に対し概ね線形に推移し、`n = 1000` でも既定 `budget_ms = 50` に対し約 9 倍の余裕がある。
- `deterministic_mode = false`, `budget_ms = 0` では `status = Fallback`, `reason_code = Timeout` へ決定的に退避した。

---

## 6. Step 3 検証完了および実データコーパス検証（`#18` / 2026-12-20）

- Step 3（`crates/optir-runtime`: 第2層 `OutcomeVerifier` バイパス禁止 `N-03`、監査ログ `N-04`、オンメモリパイプ IPC 隔離 `A-02`、タイムアウト／クラッシュ／`VERIFY_NG` 注入テスト `AC-06`、および `optir-core` 無変更での汎用 2 パターン検証 `AC-02`）の全 5 件が合格した。
- **実データ多系列コーパス検証（`#18`）**: `tools/build_series_corpus.py` により、3 系列の実時系列 CSV（因果 96 ステップ窓・無次元相関行列・期間分離）から Tuning 200 断面・Holdout 200 断面（計 400 断面）を生成し、外部 TOML プロファイル 2 種で `optir-cli ab`（release ビルド、`deterministic_mode = true`）および全 200 断面 `replay` を実行した（生データ・コーパスはリポジトリ外スクラッチ領域で実施）。

| 区分 | 断面数 | 退避率（基準 / 変更） | 基準 `p95` / `p99` | 変更 `p95` / `p99` | 退縮検出件数 | 内訳（`CHATTER` / `SLACK`） |
| :--- | ---: | :---: | ---: | ---: | ---: | :--- |
| Tuning 期間（2023） | 200 | `0.000` / `0.000` | `0.052 ms` / `0.058 ms` | `0.046 ms` / `0.053 ms` | 182 / 200 | `180` / `5` |
| Holdout 期間（2024） | 200 | `0.000` / `0.000` | `0.041 ms` / `0.047 ms` | `0.037 ms` / `0.041 ms` | 188 / 200 | `186` / `6` |

- **決定性・ハッシュ**: Holdout 全 200 断面の 2 回実行で時刻項目を除く全結果が完全一致（`True`、`baseline_profile_hash = a811417dbefcb32d`, `candidate_profile_hash = 11bbf96fe371429f`）。
- **診断・活性制約（Holdout 200 断面 `replay`）**:
  - `max_primal_residual = 0.000e+00`、`max_coeff_scale_ratio = 5.793`
  - `active_constraints`: `net_balance` が `146 / 200` 断面（`LOWER: 54`, `UPPER: 92`）、`vol_weighted_soft_band` が `8 / 200` 断面（`LOWER: 7`, `UPPER: 1`）で活性
  - `warnings`（修正前）: `LARGE_WEIGHT_RATIO` が `5 / 200` 断面で発出（内訳: 非対角弱相関 `4` 件、極小一次信号 `1` 件）
- **`#19` 修正・`#20` Python FFI 実測検証（Holdout 200 断面、`OptirClient` / release `liboptir_ffi.dylib`）**:
  - `200 / 200 OPTIMAL`、`LARGE_WEIGHT_RATIO` 警告は `5 / 200` → **`1 / 200`**（非対角弱相関の誤警告 4 件を解消、残 1 件は `linear_cost = 4.41e-3` 対 `slack = 50.0` の実比 `11349.7`）。
  - Python 側エンドツーエンド呼び出しレイテンシ（JSON マーシャリング＋Rust 求解＋解放込み）: 1 回目 `p50 = 0.065 ms` / `p95 = 0.075 ms` / `p99 = 0.152 ms`、再計測 `p50 = 0.097 ms` / `p95 = 0.144 ms` / `p99 = 0.259 ms`。
- **`#19` エッジケース最終方針**: 非対角 QP Stage 1 は現行 `STAGE_OFFDIAG_LINEARIZED` 警告を許容、近共線行列は比診断の制限事項として文書明記（必要時は外側 `Verifier` 検査）、内点法双対残渣は `constraint_duals` 数値確認を推奨。

## 7. 改訂履歴 (Change Log)

| 版数 | 改訂日 | 変更者 | 変更内容・変更理由 (Why) |
| :--- | :--- | :--- | :--- |
| Rev.0.1 | 2026-12-20 | xzyozi | 初版作成（Step 1-2 のテスト計画および 2026-12-20 実行証跡を記録） |
| Rev.0.2 | 2026-12-20 | xzyozi | Step 2 実証検証実験（実験1〜4、`#8`〜`#11`）の実測結果および回帰テスト `TC-010` / `TC-011` を追記 |
| Rev.0.3 | 2026-12-20 | xzyozi | Step 3（`optir-runtime`、`TC-012`〜`TC-016`、`AC-02` ゼロ差分検証）の実行結果を追記 |
| Rev.0.4 | 2026-12-20 | xzyozi | PR #17 Linux CI でのタイムアウト時孫プロセス stdout 保持修正（`45c152a`）および全 CI 合格を確認し `status: approved` へ昇格 |
| Rev.0.5 | 2026-12-20 | xzyozi | `#18` 実データ多系列コーパス検証（400 断面、`tools/build_series_corpus.py`、`TC-017`）の結果を追記 |
| Rev.0.6 | 2026-12-20 | xzyozi | `#19` 誤警告ノイズ抑止（`TC-018`）および `#20` `optir-ffi` / `optir_py` 実装・200 断面実測（`TC-019`, `TC-020`）を追記 |
| Rev.0.7 | 2026-12-20 | xzyozi | `v0.0.2` 向け `optir_py` パッケージ化・`OPTIR_FFI_LIB` 解決規約・`ci-python.yml` 実結合強制（`TC-021`）を追記 |
