---
title: "最適化コア詳細設計書"
document_type: "detailed_design"
document_number: "OPTIR-DD-001"
document_role: "normative"
ssot_scope: "module_behavior"
status: "approved"
version: "0.3"
created_at: "2026-12-20"
updated_at: "2026-12-22"
author: "xzyozi"
owner: "xzyozi"
purpose: "optir-core（事前診断、W/U/L ソフト制約展開、辞書式多段階求解、自己残差検算、理由コード遷移）の関数契約・DTO・状態遷移を定義するため"
related_documents:
  - "ドキュメントガバナンス（相対パス: ../README.md）"
  - "OPTIR-BD-001 基本設計書（相対パス: ./OPTIR-BD-001_基本設計書.md）"
  - "OPTIR-DS-001 データ構造仕様書（相対パス: ./OPTIR-DS-001_データ構造仕様書.md）"
  - "OPTIR-ENV-001 環境・開発基盤仕様書（相対パス: ../setup/OPTIR-ENV-001_環境・開発基盤仕様書.md）"
  - "OPTIR-TEST-001 テスト計画・結果報告書（相対パス: ../test/OPTIR-TEST-001_テスト計画・結果報告書.md）"
---

# 詳細設計書（最適化コア制御・契約仕様）
**optir-core インメモリ診断・求解・説明メタデータ生成**

---

## 1. 概要と SSOT 境界

### 1.1 モジュールの目的

`optir-core` は、外部アダプタまたは CLI からインメモリ構造体 `OptimizationSnapshot` と `SolveConfig` を受け取り、事前診断・数理計画求解・第1層自己残差検算・説明メタデータ抽出を一貫して実行し `SolveOutcome` を返す。

### 1.2 単一責任範囲（SSOT）とデータ境界

- **本書の正本範囲**: `module_behavior`。インメモリ DTO 契約、ソルバポート、辞書式ステージ制御、ソフト制約展開、理由コード遷移、機能テスト要件 `TR-xxx` を定義する。
- **責務の対象外**:
  - システム全体のヘキサゴナル方針 → [OPTIR-BD-001](./OPTIR-BD-001_基本設計書.md)
  - 外部 JSON 永続化フォーマットおよび外部 TOML 制約・調整プロファイル方針（汎用項目限定・非常数管理） → [OPTIR-DS-001](./OPTIR-DS-001_データ構造仕様書.md)
  - 品質ゲートの実行条件と合格基準 → [OPTIR-ENV-001](../setup/OPTIR-ENV-001_環境・開発基盤仕様書.md)
  - 具体的なテストケース・証跡 → [OPTIR-TEST-001](../test/OPTIR-TEST-001_テスト計画・結果報告書.md)

---

## 2. 機能契約と制御フロー

### 2.1 公開ポート・モジュール一覧

| 機能ID | 公開要素 | 公開範囲 | 入力 | 出力 | 適用ゲート |
| :--- | :--- | :--- | :--- | :--- | :--- |
| `F-03` | `diagnose_snapshot` | 内部公開 | `OptimizationSnapshot`, `SolveConfig` | `DiagnosticsReport` または `DiagnosticFailure` | `QG-002`, `QG-003` |
| `F-01` | `SolveConfig::canonical_hash` | 内部公開 | `SolveConfig` | 正規化 16進ハッシュ文字列 | `QG-003` |
| `F-04/05/06` | `OptimizationSolver::solve` (`ClarabelSolver`) | 外部利用境界 | `OptimizationSnapshot`, `SolveConfig` | `SolveOutcome` | `QG-001`〜`QG-003` |
| `F-02` | `optir-cli replay` | 外部 CLI | スナップショット JSON、任意設定 JSON | `OutcomeJson`（標準出力） | `QG-003` |
| `F-07` | `optir-cli ab` | 外部 CLI | コーパスディレクトリ、基準/変更設定 JSON | `AbReport`（退縮一覧含む） | `QG-003` |

### 2.2 求解処理フローと状態遷移

```mermaid
stateDiagram-v2
  [*] --> Diagnose: "solve(snapshot, config)"
  Diagnose --> Fallback: "UnsupportedSchema / InvalidInput / InvalidBounds"
  Diagnose --> AssembleStage: "診断合格（警告記録あり）"
  AssembleStage --> TimeoutCheck: "各ステージループ"
  TimeoutCheck --> Fallback: "非決定モードかつ budget_ms 超過"
  TimeoutCheck --> SolveBackend: "制限時間内"
  SolveBackend --> Fallback: "Infeasible / MaxIter / MaxTime / Numerical"
  SolveBackend --> StageLock: "Solved / AlmostSolved"
  StageLock --> AssembleStage: "次ステージあり（J_k 上界追加）"
  StageLock --> SelfVerify: "最終ステージ完了"
  SelfVerify --> Fallback: "残差超過（VerifyNg）"
  SelfVerify --> Optimal: "残差合格（duals / slacks / active 抽出）"
  Fallback --> [*]
  Optimal --> [*]
```

### 2.3 主要設計詳細

1. **事前数値診断（`F-03`, `N-05`）**:
   - `schema_version` が `"0.1"` 以外なら即座に `ReasonCode::UnsupportedSchema` を返す。
   - 変数配列空、重複 ID、未定義変数参照、`NaN`・`x_ref`/`linear_cost`/`quad_terms`/`entries` の非有限値、負の重み、および QP における各ステージ目的関数の二次行列 $P$ の非半正定性（負の対角・不定・零対角かつ非零非対角）は `ReasonCode::InvalidInput` で拒否する（`#32`）。
   - ランプ幅適用後の変数上下限または制約上下限で `lower > upper` となる場合は `ReasonCode::InvalidBounds` で拒否する。
   - 制約非零係数レンジ比（`scale_ratio_warn_threshold` 超過 → `LARGE_COEFF_RANGE`）、有効重み倍率（`weight_ratio_warn_threshold` 超過 → `LARGE_WEIGHT_RATIO`）、極小対角二次項（`min_diag_quad_warn_threshold` 未満 → `TINY_QUAD_DIAG`）を構造化警告として記録する。
   - **実測に基づくノイズ抑制（`#19`）**: 有効重み倍率チェックの対象から、ゼロ近傍の一次信号係数（`min_linear_cost_for_ratio` 未満、既定 `1e-3`）および非対角二次相関項（`var_i != var_j`、弱相関は不良条件ではないため）を除外し、静穏断面での誤警告を抑止する。
   - **許容済み制限事項（`#19`）**: 係数比が小さい近共線制約（例: `a2 = [1, 1 + 1e-8]`）は比ベースの事前警告では検出されない（`O(n^3)` ランク診断は見送り、必要に応じて外側 `Verifier` で感度検査する）。
2. **ソフト制約 `W/U/L` 展開（`F-05`, `F-06`）**:
   - `is_soft == true` の制約ごとに非負スラック変数 $U_c \ge 0$（上限逸脱）、$L_c \ge 0$（下限逸脱）を追加し、$a_c^T x - U_c \le u_c$ および $-a_c^T x - L_c \le -l_c$ として定式化する。
   - 目的関数には設定由来の一次重みと二次重み `slack_quad_weight` を付与し、`SolveOutcome.slacks` へ `upper` / `lower` を分離して返す。
3. **辞書式多段階求解（`F-04`）**:
   - 登場するステージ番号を昇順に処理し、各段の最適値 $J_k^*$ に対し許容緩和 $\epsilon_k = \max(\text{stage\_abs\_tol}, \text{stage\_rel\_tol} \cdot |J_k^*|)$ を加えた上界制約を次段へ引き継ぐ。線形 Stage 1 における `MaxIter` 退避を避けるため、既定値は `stage_abs_tol = 1e-6`, `stage_rel_tol = 1e-5` とする（`1e-8` 以下での退避を実証済み）。
   - 前段が線形目的のみなら線形不等式として、二次目的（対角・非対角・半正定）を含む場合は対角ピボット因子分解 $P = F^T F$ を用いた `SecondOrderConeT` エピグラフ表現により厳密に拘束する（`#31`）。
4. **決定性・時間上限（`N-01`, `N-02`）**:
   - バックエンド（`ClarabelSolver`）は `max_threads = 1`、直接法 `"qdldl"` を固定し、`BTreeMap` / `BTreeSet` による決定的な列・行順で問題を構築する。
   - `deterministic_mode == true` の場合は壁時計 `time_limit` を無効化し、`max_iters` のみで終了条件を制御する。
5. **第1層自己残差検算・説明メタデータ（`N-03`, `F-06`）**:
   - 求解後に原問題に対する最大主残差を算出し、`verify_primal_tol` を超える場合は `ReasonCode::VerifyNg` へ退避する。
   - `active_constraints` はソフト逸脱（`SOFT_UPPER_VIOLATED` / `SOFT_LOWER_VIOLATED`）、等式（`EQUAL`）、上下限接触・双対感度（`UPPER` / `LOWER`）に分類して返す。なお内点法ソルバは縮退頂点で双対最適面の解析中心を返し、理論ゼロの二次接点でも停止基準由来の `O(sqrt(tol_gap))` 残渣を残すため、限界感度の厳密解釈には `constraint_duals` の数値確認を併用する（[OPTIR-TEST-001 §5.1](../test/OPTIR-TEST-001_テスト計画・結果報告書.md)）。

---

## 3. 機能テスト要件（`TR-xxx`）

| 要件ID | 対象機能 | 保証すべき振る舞いと観点 | テスト報告書対応 |
| :--- | :--- | :--- | :--- |
| `TR-001` | `F-03`, `N-05`, `AC-05` | 未知 `schema_version`、`NaN`、および上下限矛盾入力を曖昧な解にせず対応する `ReasonCode` で拒否する | `OPTIR-TEST-001` (`TC-001`, `TC-007`) |
| `TR-002` | `N-01` | `deterministic_mode` 下で同一入力・同一設定を再実行した際、解・双対・`config_hash` が完全一致する | `OPTIR-TEST-001` (`TC-002`) |
| `TR-003` | `F-01`, `AC-01` | `OptimizationSnapshot` 無変更のまま外出し設定（重み・ランプ幅）差し替えで解が追従し `config_hash` が変化する | `OPTIR-TEST-001` (`TC-003`) |
| `TR-004` | `F-05`, `F-06` | ソフト制約で上側・下側のスラック `U`/`L` が分離して定量出力され、`active_constraints` に反映される | `OPTIR-TEST-001` (`TC-004`, `TC-007`) |
| `TR-005` | `F-04` | 辞書式多段階求解で Stage 1 目的（線形・対角二次・非ゼロスラック含む）の優先性が Stage 2 より厳密に保護される | `OPTIR-TEST-001` (`TC-005`, `TC-011`) |
| `TR-006` | `N-02`, `AC-06` | 反復上限到達時および非決定モードの `budget_ms` 超過時に決定的な `Fallback`（`MaxIter` / `Timeout`）へ遷移する | `OPTIR-TEST-001` (`TC-006`, `TC-010`) |
| `TR-007` | `F-02`, `AC-03` | Step 1 全 8 断面 JSON を `optir-cli replay` で単体再実行し、正常系最適解・異常系診断警告を確認する | `OPTIR-TEST-001` (`TC-007`) |
| `TR-008` | `F-07`, `AC-04` | `optir-cli ab` へ意図的悪化設定を投入した際、退縮ケースが機械的に抽出される | `OPTIR-TEST-001` (`TC-008`) |

---

## 4. 改訂履歴 (Change Log)

| 版数 | 改訂日 | 変更者 | 変更内容・変更理由 (Why) |
| :--- | :--- | :--- | :--- |
| Rev.0.1 | 2026-12-20 | xzyozi | 初版作成（Step 2 `optir-core` / `optir-cli` 実装および契約テスト観点を反映） |
| Rev.0.2 | 2026-12-20 | xzyozi | Step 2 実証検証実験の結果（近共線制約、線形 Stage 1 `ε_lex` 境界、非対角接平面ドリフト、内点法双対残渣）および `TC-010`/`TC-011` 対応を反映 |
| Rev.0.3 | 2026-12-20 | xzyozi | 外部 TOML プロファイルの責務外明記（外部層で合成しインメモリ DTO のみを受領）を追記 |
| Rev.0.4 | 2026-12-20 | xzyozi | MVP v0.1 Step 1–3（PR #13〜#17）完了・CI 合格に伴い `status: approved` へ昇格 |
| Rev.0.5 | 2026-12-20 | xzyozi | `#19` 実データ検証で判明した `LARGE_WEIGHT_RATIO` ノイズ抑制（`min_linear_cost_for_ratio`・対角二次項限定）およびエッジケース許容方針を反映 |
| Rev.0.6 | 2026-12-22 | xzyozi | `#32` 目的関数二次行列 $P$ の半正定性事前検査、および `#31` 対角ピボット因子分解による非対角二次ステージロックの SOCP エピグラフ厳密化を反映 |
