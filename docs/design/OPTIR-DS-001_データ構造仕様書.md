---
title: "データ構造・状態設計書"
document_type: "data_structure_specification"
document_number: "OPTIR-DS-001"
document_role: "normative"
ssot_scope: "persistent_data"
status: "approved"
version: "0.3"
created_at: "2026-12-20"
updated_at: "2026-12-22"
author: "xzyozi"
owner: "xzyozi"
purpose: "外部保存・リプレイ・A/B比較用の JSON シリアライズ形式および外部 TOML 制約・調整プロファイル方針（汎用項目限定・非常数管理）を定義するため"
related_documents:
  - "ドキュメントガバナンス（相対パス: ../README.md）"
  - "OPTIR-BD-001 基本設計書（相対パス: ./OPTIR-BD-001_基本設計書.md）"
  - "OPTIR-DD-001 最適化コア詳細設計書（相対パス: ./OPTIR-DD-001_最適化コア詳細設計書.md）"
  - "ADR-002 インメモリIR境界と汎用表現（相対パス: ../adr/ADR-002_インメモリIR境界と汎用表現.md）"
---

# データ構造・状態設計書（外部保存・リプレイ用スキーマ定義）
**OptimizationSnapshot / SolveConfig / SolveOutcome JSON スキーマ仕様**

---

## 1. 概要とデータ管理方針

### 1.1 管理対象データの目的

- **管理対象**: オフラインの単体リプレイ（`F-02`）、バッチ A/B 比較（`F-07`）、および Step 1 サンプル検証（`samples/step1/`）で永続化・受け渡しされる JSON ファイル群。
- **データ形式・文字コード・改行**: JSON（RFC 8259 準拠）、UTF-8（BOM なし）、改行コード LF。
- **非有限値の扱い**: RFC 8259 の標準 JSON では `NaN` / `Infinity` を表現できないため、上下限なし（下限 $-\infty$ / 上限 $+\infty$）は `Option<f64>` の **`null`** で表現する（`#33`、Python / IPC / CLI の全 3 経路で共通）。`NaN` および誤った符号の無限大（下限 $+\infty$ / 上限 $-\infty$）の拒否（`AC-05`）はインメモリ DTO 境界（[OPTIR-DD-001](./OPTIR-DD-001_最適化コア詳細設計書.md)）および Python クライアントで検証する。
- **機密性・ドメイン非依存性**: ドメイン固有名・物理単位・機密情報・絶対パスを含めない。

### 1.2 データ境界（永続化正本 vs インメモリ DTO）

- **本書の正本範囲**: `persistent_data`。`optir-cli` および `samples/step1/` が読み書きする外部ファイルのスキーマ・互換性規則の正本とする。
- **DD との関係**: メモリ上で `optir-core` が受け渡す内部型・計算契約・状態遷移は [OPTIR-DD-001](./OPTIR-DD-001_最適化コア詳細設計書.md) を正本とする。

### 1.3 エンティティ関連図

```mermaid
erDiagram
  OptimizationSnapshot ||--|{ VariableSpec : contains
  OptimizationSnapshot ||--o{ QuadTerm : contains
  OptimizationSnapshot ||--|{ ConstraintSpec : contains
  ConstraintSpec ||--|{ SparseEntry : has
  SolveOutcome ||--o{ StageObjective : records
  SolveOutcome ||--o{ ActiveConstraint : explains
  SolveOutcome ||--o{ DiagnosticWarning : reports
  AbReport ||--o{ RegressionCase : flags
  AbReport ||--|{ CaseDelta : summarizes
```

---

## 2. 永続化スキーマ定義

### 2.1 入力スナップショット（`SnapshotJson`）

| フィールド | 型 | 必須 | 制約・説明 |
| :--- | :--- | :---: | :--- |
| `schema_version` | 文字列 | 必須 | `"0.1"` のみ受理。未知バージョンは `UNSUPPORTED_SCHEMA` で拒否（`N-05`） |
| `snapshot_id` | 文字列 | 必須 | 制御断面・テストケースを一意に識別する ID |
| `problem_class` | 文字列 | 必須 | `"lp"` または `"qp"`（大文字小文字許容、正規化） |
| `metadata` | オブジェクト | 任意 | `structure_pattern`・`scenario_kind`・`description` 等の参考メタ情報（コアは参照しない） |
| `variables` | 配列 | 必須 | `VariableJson` の非空配列 |
| `quad_terms` | 配列 | 任意 | `QuadTermJson` の配列（既定空配列） |
| `constraints` | 配列 | 任意 | `ConstraintJson` の配列（既定空配列） |

#### `VariableJson`

| フィールド | 型 | 必須 | 制約・説明 |
| :--- | :--- | :---: | :--- |
| `id` | 文字列 | 必須 | 空文字不可・重複不可 |
| `lower` / `upper` | 数値または null | 必須 | 有限数値、または無限大（`lower: null` は $-\infty$、`upper: null` は $+\infty$） |
| `x_ref` | 数値 | 任意 | 変化量ペナルティ・ランプ幅の基準値（既定 `0.0`） |
| `linear_cost` | 数値 | 任意 | 一次目的係数（既定 `0.0`） |
| `cost_group` | 文字列または null | 任意 | `SolveConfig.group_weights` で重み倍率を上書きする論理グループ名 |
| `change_penalty_group` | 文字列または null | 任意 | 変化量二次ペナルティおよびランプ幅上書きに用いるグループ名 |
| `stage` | 整数 | 任意 | 辞書式求解の優先ステージ番号（既定 `1`） |

#### `QuadTermJson`・`ConstraintJson`・`SparseEntryJson`

| 構造 | 主なフィールド | 説明 |
| :--- | :--- | :--- |
| `QuadTermJson` | `var_i`, `var_j`, `value`, `cost_group`, `stage` | $\frac{1}{2} x^T Q x$ の疎エントリ（加算集約、上三角へ正規化） |
| `ConstraintJson` | `id`, `lower`, `upper`, `entries`, `is_soft`, `slack_group_upper`, `slack_group_lower`, `stage` | 両側線形制約 `lower <= A x <= upper`（`null` は下限 $-\infty$ / 上限 $+\infty$）およびソフトスラック付与可否 |
| `SparseEntryJson` | `var_id`, `value` | 制約行列 $A$ の 1 要素（`var_id` は `variables[].id` に実在必須） |

### 2.2 外出し設定（`ConfigJson`）

| フィールド | 型 | 既定値 | 説明 |
| :--- | :--- | :--- | :--- |
| `group_weights` | 文字列→数値マップ | 空 | グループ名ごとの重み倍率上書き |
| `ramp_limits` | 文字列→数値マップ | 空 | 変数名または `change_penalty_group` ごとの `|x - x_ref|` 上限 |
| `default_change_penalty` | 数値 | `0.0` | `change_penalty_group` 指定時の既定二次重み |
| `default_slack_weight` | 数値 | `100.0` | ソフトスラック `U`/`L` の既定一次重み |
| `slack_quad_weight` | 数値 | `100.0` | ソフトスラック `U^2 + L^2` の二次重み |
| `max_stage` | 整数または null | `null` | 実行する最大ステージ番号 |
| `stage_abs_tol` / `stage_rel_tol` | 数値 | `1e-6` / `1e-5` | ステージ間目的上界ロックの許容緩和 |
| `budget_ms` | 整数 | `50` | 壁時計打ち切り時間（ミリ秒） |
| `deterministic_mode` | 真偽値 | `false` | `true` のとき壁時計打ち切りを無効化し反復上限のみで制御 |
| `max_iters` | 整数 | `200` | ステージあたり最大反復回数 |

### 2.3 出力結果（`OutcomeJson`）および A/B レポート（`AbReport`）

- `OutcomeJson`：`snapshot_id`, `schema_version`, `config_hash`（16進64bit FNV-1a）, `status`（`"OPTIMAL"` / `"FALLBACK"`）, `reason_code`, `values`, `objective_by_stage`, `constraint_duals`, `lower_bound_duals`, `upper_bound_duals`, `slacks`（`{upper, lower}`）, `active_constraints`（`id`, `kind`, `dual`）, `diagnostics`（`coeff_scale_ratio`, `weight_scale_ratio`, `min_diag_quad`, `primal_residual`, `warnings`）, `iterations`, `solve_time_ms`。
- `AbReport`：`total_snapshots`, `baseline_config_hash`, `candidate_config_hash`, `baseline_fallback_rate`, `candidate_fallback_rate`, `baseline_p95_ms`, `baseline_p99_ms`, `candidate_p95_ms`, `candidate_p99_ms`, `regressions`, `cases`。

### 2.4 外部制約・調整プロファイル（TOML / `optir-cli::profile`）

一部の汎用的な制約・調整項目を人間がコメント付きで編集・管理できるよう、外部プロファイル形式として **TOML**（UTF-8、BOM なし、LF）を採用し、`optir-cli` の `--config`（`replay`）・`--baseline` / `--candidate`（`ab`）で既存 JSON と並用可能とした。

| セクション / キー | 型 | 役割・制約 |
| :--- | :--- | :--- |
| `schema_version` | 文字列 | `"0.1"` のみ受理（省略時は `"0.1"`、未知バージョンは拒否） |
| `[weights]` | テーブル | `default_change_penalty`, `default_slack_weight`, `slack_quad_weight` |
| `[group_weights]` | 文字列→数値 | 論理グループ名ごとの重み倍率上書き |
| `[ramp_limits]` | 文字列→数値 | 変数 ID または `change_penalty_group` ごとの対称ランプ幅上限 |
| `[solver]` | テーブル | `max_stage`, `stage_abs_tol`, `stage_rel_tol`, `budget_ms`, `deterministic_mode`, `max_iters`, 各種許容誤差・警告閾値 |
| `[constraints.<id>]` | テーブル | `enabled`, `lower`, `upper`, `is_soft`, `stage`, `slack_group_upper`, `slack_group_lower`（断面内に存在しない ID は無視） |

- **非常数管理・未知キー拒否**: 物理定数・数学定数・ドメイン固有の固定係数・実装上の不変定数などの「常数管理」は原則として扱わず、全セクションで未知キーを明示的に拒否する。
- **責務境界・再現性**: 読込・検証・インメモリ `OptimizationSnapshot` への合成は `optir-cli`（外部層）のみで実施し、`optir-core` はファイル I/O 非依存を維持する。正規化ハッシュは `profile_hash`（A/B では `baseline_profile_hash` / `candidate_profile_hash`）として結果 JSON に出力する。
- **サンプル**: `samples/step1/example_profile.toml`。

---

## 3. 改訂履歴 (Change Log)

| 版数 | 改訂日 | 変更者 | 変更内容・変更理由 (Why) |
| :--- | :--- | :--- | :--- |
| Rev.0.1 | 2026-12-20 | xzyozi | 初版作成（Step 1 サンプルおよび `optir-cli` JSON スキーマ v0.1 を定義） |
| Rev.0.2 | 2026-12-20 | xzyozi | 外部 TOML 制約・調整プロファイル方針（汎用項目限定・非常数管理・外部層合成）を §2.4 に追記 |
| Rev.0.3 | 2026-12-20 | xzyozi | `optir-cli::profile` の実装スキーマ・`profile_hash`・未知キー拒否を §2.4 へ反映 |
| Rev.0.4 | 2026-12-20 | xzyozi | MVP v0.1 Step 1–3（PR #13〜#17）完了・CI 合格に伴い `status: approved` へ昇格 |
| Rev.0.5 | 2026-12-22 | xzyozi | `#33` JSON 3 経路（CLI / IPC / Python）で無限大境界値を `Option<f64>`（`null`）で表現する規約を明記 |
