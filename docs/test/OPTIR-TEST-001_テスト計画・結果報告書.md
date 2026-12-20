---
title: "テスト計画・結果報告書"
document_type: "test_plan_report"
document_number: "OPTIR-TEST-001"
document_role: "evidence"
ssot_scope: "test_evidence"
status: "draft"
version: "0.1"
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
  - `crates/optir-cli`（外部 JSON デコード、`replay`、`ab` 比較）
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

---

## 4. 実行結果と証跡（2026-12-20 実施）

- **実行環境**: macOS / `rustc 1.99.0` / `cargo 1.99.0` / Python 3.12.15（`uv` 環境）

| ゲートID | 実行コマンド | 結果 | 件数・補足 |
| :--- | :--- | :---: | :--- |
| `QG-001` | `cargo fmt --all --check` | 合格 | 差分 0 件 |
| `QG-002` | `cargo clippy --workspace --all-targets --locked -- -D warnings` | 合格 | 警告 0 件 |
| `QG-003` | `cargo test --workspace --locked` | 合格 | 8 passed / 0 failed（`optir-core` 6 件、`optir-cli` 2 件） |
| `QG-004` | `uv run --no-sync ruff` / `mypy` / `pytest -v` | 合格 | 静的解析・型検査 0 件、`pytest` 7 passed / 0 failed |
| `QG-005` | `python3 .github/scripts/validate_docs.py docs README.md` | 合格 | 検証 36 件 / エラー 0 件（新規・更新文書での警告 0 件） |

### 代表リプレイ実測値（Step 2 CLI）

- `samples/step1/allocation_qp/03_soft_violation.json`：`status = OPTIMAL`、反復 14 回、計算時間 `2.62 ms`、最大主残差 `5.69e-10`、`active_constraints = 2` 件
- `samples/step1/sequential_ctrl/03_soft_violation.json`：`status = OPTIMAL`、反復 15 回、計算時間 `2.71 ms`、最大主残差 `2.42e-12`、`slacks.obs_band_soft_0.upper = 0.0200`（`SOFT_UPPER_VIOLATED`）

---

## 5. 未検証事項・後続計画

- Step 3（外部アダプタの `Verifier` / `Fallback` 結合、オンメモリ IPC 隔離実行、`budget_ms` 実壁時計打ち切り注入テスト）は別ブランチで実施し、本報告書へ追記する。

## 6. 改訂履歴 (Change Log)

| 版数 | 改訂日 | 変更者 | 変更内容・変更理由 (Why) |
| :--- | :--- | :--- | :--- |
| Rev.0.1 | 2026-12-20 | xzyozi | 初版作成（Step 1-2 のテスト計画および 2026-12-20 実行証跡を記録） |
