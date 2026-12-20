---
title: "基本設計書"
document_type: "basic_design"
document_number: "OPTIR-BD-001"
document_role: "normative"
ssot_scope: "system_architecture"
status: "approved"
version: "0.3"
created_at: "2026-12-20"
updated_at: "2026-12-20"
author: "xzyozi"
owner: "xzyozi"
purpose: "optir-core 全体のヘキサゴナル境界、コンポーネント責務分離、インメモリ実行方針、および横断的なエラー・タイムアウト・品質方針を定義するため"
related_documents:
  - "ドキュメントガバナンス（相対パス: ../README.md）"
  - "用語集（相対パス: ../../CONTEXT.md）"
  - "OPTIR-REQ-001 要件定義書（相対パス: ../features/OPTIR-REQ-001_汎用制約最適化コアMVP要件定義書.md）"
  - "OPTIR-DD-001 最適化コア詳細設計書（相対パス: ./OPTIR-DD-001_最適化コア詳細設計書.md）"
  - "OPTIR-DS-001 データ構造仕様書（相対パス: ./OPTIR-DS-001_データ構造仕様書.md）"
  - "OPTIR-ENV-001 環境・開発基盤仕様書（相対パス: ../setup/OPTIR-ENV-001_環境・開発基盤仕様書.md）"
  - "ADR-002 インメモリIR境界と汎用表現（相対パス: ../adr/ADR-002_インメモリIR境界と汎用表現.md）"
  - "ADR-003 RustコアおよびClarabelバックエンド採用（相対パス: ../adr/ADR-003_RustコアおよびClarabelバックエンド採用.md）"
---

# 基本設計書（全体アーキテクチャ・境界定義）
**単一断面・連続 LP/QP 汎用制約最適化コア（MVP v0.1）**

---

## 1. 概要と基本方針

### 1.1 システム目的と対象範囲

- **目的**: 制約・重み・フォールバック方針をコア無改修かつ再現可能に調整できる、単一断面・連続 LP/QP 専用の極小最適化基盤を提供する。
- **対象範囲**:
  - 単一断面・連続変数・線形制約・線形または二次目的関数（LP / QP）の事前診断、辞書式多段階求解、自己残差検算、説明メタデータ生成
  - オフラインの保存済みスナップショット単体リプレイおよびバッチ A/B 退縮比較 CLI
- **対象外範囲**:
  - 整数・離散変数（MILP / MISOCP）、多断面時間結合（MPC）、外部ドメインの非線形シミュレータ、予測ロジック（`S-03`・`S-04` によりアダプタ層または非スコープへ分離）
- **利用者・呼び出し元**: 外部ドメインアダプタ（インメモリ直接呼出）、調整担当者（`optir-cli` 経由のオフライン検証）
- **前提・制約**: コア内部に永続状態・ファイル I/O・ドメイン固有名を持たない（[ADR-002](../adr/ADR-002_インメモリIR境界と汎用表現.md)）。一部の汎用制約・調整項目は外部 TOML ファイルで管理するが、常数管理（物理・数学・ドメイン固定定数等）の置き場とはしない。

| ID | 区分 | 要件 | 目標値・基準 | 測定方法・確認先 | 正本 |
| :--- | :--- | :--- | :--- | :--- | :--- |
| `N-01` | 決定性 | 同一入力・設定でのビット一致再現 | 単一スレッド・決定モードで差分 0 | `OPTIR-TEST-001` | `OPTIR-ENV-001` (`QG-003`) |
| `N-02` | 時間上限 | `budget_ms` 超過時の打ち切り | `TIMEOUT` 理由コード付き退避 | `OPTIR-TEST-001` | `OPTIR-DD-001` |
| `N-03` | 安全性 | 検算未通過解の運用適用禁止 | 第1層残差検算＋外側 `Verifier` | `OPTIR-TEST-001` | `OPTIR-DD-001` |
| `AC-04` | 退縮検知 | 悪化設定投入時の退縮抽出 | 退縮ケース 1 件以上抽出 | CLI 結合テスト | `OPTIR-ENV-001` (`QG-003`) |

### 1.2 アーキテクチャ基本原則と課題解決

| # | 課題・ボトルネック | 優先度 | 解決方針 | 選定理由・トレードオフ | 担当コンポーネント | 関連文書 |
| :--- | :--- | :---: | :--- | :--- | :--- | :--- |
| 1 | 調整とドメイン物理・市場ロジックの密結合 | 高 | アダプタ層 → コア層の一方向ヘキサゴナル分離 | ドメイン無改修で設定実験でき、代わりに変換境界が必要 | `optir-core` / 外部アダプタ | [ADR-002](../adr/ADR-002_インメモリIR境界と汎用表現.md) |
| 2 | ランタイムでの JSON I/O ボトルネック | 高 | 内部完全インメモリ＋外部層のみ直列化 | 本番 I/O ゼロとオフライン可読性を両立 | `optir-core` / `optir-cli` | [ADR-002](../adr/ADR-002_インメモリIR境界と汎用表現.md) |
| 3 | 重み倍率模擬による数値悪化・調整難 | 高 | 事前診断警告＋辞書式 Stage 分割求解 | 条件数悪化を防ぎつつ運用優先順を安定表現 | `diagnostics` / `solver` | [OPTIR-DD-001](./OPTIR-DD-001_最適化コア詳細設計書.md) |
| 4 | 実験と本番のソルバ乖離 | 高 | Rust 単一コア＋Clarabel バックエンド統一 | 二重実装を排し決定性を担保（Python連携は将来FFI） | `optir-core` | [ADR-003](../adr/ADR-003_RustコアおよびClarabelバックエンド採用.md) |

### 1.3 本書の SSOT 範囲と文書境界

- **本書の正本範囲**: `system_architecture`。全体境界、コンポーネント責務、横断的エラー・タイムアウト・隔離方針を定義する。
- **詳細設計との境界**: 個別構造体フィールド（DTO）、関数処理順序、アルゴリズム、状態遷移詳細は [OPTIR-DD-001](./OPTIR-DD-001_最適化コア詳細設計書.md) を正本とする。
- **データ構造仕様との境界**: 外部保存・リプレイ用 JSON スキーマ、バージョニング保存形式は [OPTIR-DS-001](./OPTIR-DS-001_データ構造仕様書.md) を正本とする。
- **環境・品質ゲートとの境界**: ツールチェーン、依存関係、品質ゲート `QG-001`〜`QG-006` は [OPTIR-ENV-001](../setup/OPTIR-ENV-001_環境・開発基盤仕様書.md) を正本とする。

---

## 2. システム全体アーキテクチャとコンポーネント分離

### 2.1 全体構造とデータフロー

```mermaid
flowchart LR
  subgraph External["外部境界（アダプタ・保存・CLI）"]
    Adapter["外部アダプタ（Linearizer / Verifier / Fallback）"]
    Cli["optir-cli（JSON Codec / Replay / A-B）"]
    Corpus["保存済みスナップショット群（JSON）"]
  end

  subgraph Core["optir-core（完全インメモリ・ステートレス）"]
    Diag["diagnostics（入力検証・数値診断）"]
    Port["OptimizationSolver ポート"]
    Backend["ClarabelSolver（W/U/L・Stage求解・自己検算）"]
  end

  Config["SolveConfig（外出し設定・config_hash）"]

  Corpus -->|"ファイル読込・変換"| Cli
  Adapter -->|"OptimizationSnapshot（メモリ上）"| Diag
  Cli -->|"OptimizationSnapshot（メモリ上）"| Diag
  Config -->|"メモリ上注入"| Diag
  Config -->|"メモリ上注入"| Backend
  Diag --> Port
  Port --> Backend
  Backend -->|"SolveOutcome（メモリ上）"| Adapter
  Backend -->|"SolveOutcome（メモリ上）"| Cli
```

### 2.2 コンポーネント責務一覧

| コンポーネント | 区分 | 主な責務 | 依存方向 |
| :--- | :--- | :--- | :--- |
| `optir-core::ir` | コア契約 | 言語非依存・ドメイン非依存のインメモリ入出力型を定義する | 依存なし |
| `optir-core::config` | コア契約 | 外出し設定 `SolveConfig` と正規化ハッシュ算出を担う | `ir` |
| `optir-core::diagnostics` | コア論理 | スキーマ版検査、非有限値・矛盾拒否、係数比・重み比警告を行う | `ir`, `config` |
| `optir-core::solver` | コア論理 | ソルバポート抽象、`W/U/L` 展開、多段階求解、自己検算、メタデータ生成を行う | `ir`, `config`, `diagnostics`, `clarabel` |
| `optir-cli` | 外部境界層 | JSON ファイルのデコード／エンコード、単体 `replay`、バッチ `ab` 比較、および汎用制約・調整項目 TOML の読込・合成を実行する | `optir-core`, `serde_json`, `toml` |
| `optir-runtime` | 実行・隔離・検証層（Step 3） | 第2層 `OutcomeVerifier` 強制通過・`FallbackPolicy`・`AuditRecord`（`N-03`/`N-04`）、オンメモリ・パイプ IPC 隔離実行 `IsolatedProcessSolver`（`A-02`）、および汎用 2 パターン検証アダプタ（`AC-02`）を提供する | `optir-core`, `serde_json` |
| `optir-ffi` / `optir_py` | 外部言語境界層（`#20`） | 同一プロセス内メモリバッファ経由の C ABI 共有ライブラリ（`optir_ffi.h`）とゼロ依存 Python `ctypes` ラッパー（`OptirClient`）を提供する | `optir-core`, `optir-runtime`, `serde_json` |

---

## 3. 横断的方針（エラー分類・時間上限・隔離切替）

### 3.1 エラー分類と退避方針

- すべての失敗はパニックや例外で呼び出し元を落とさず、`SolveOutcome` の `SolveStatus::Fallback` と `ReasonCode` により構造化して返却する。
- コアは「何が起きたか（理由コードと診断指標）」までを返し、ドメイン固有の縮退値（前回値維持、安全側停止等）の最終適用はアダプタ層の責務とする。

### 3.2 時間・資源上限と決定論モード

- 通常運用では `budget_ms` に従いソルバ内部の打ち切り時間と経過時間監視の双方で時間上限を強制する。
- 決定論的リプレイ（ホスト側イベント駆動バックテスト等）では `deterministic_mode` により壁時計打ち切りを無効化し、反復回数上限（`max_iters`）のみで決定的終了条件を制御可能とする。
- Step 3 で隔離プロセス実行（`A-02`）を導入する際は、ファイルシステムを経由しないオンメモリ IPC を用いる。

---

## 4. 改訂履歴 (Change Log)

| 版数 | 改訂日 | 変更者 | 変更内容・変更理由 (Why) |
| :--- | :--- | :--- | :--- |
| Rev.0.1 | 2026-12-20 | xzyozi | 初版作成（Step 1-2 の Rust 実装および ADR-002/003 に基づく全体構造・境界を定義） |
| Rev.0.2 | 2026-12-20 | xzyozi | 汎用制約・調整項目の外部 TOML 管理境界（外部層責務・非常数管理方針）を追記 |
| Rev.0.3 | 2026-12-20 | xzyozi | Step 3 `optir-runtime`（第2層 `Verifier`・オンメモリパイプ隔離・汎用 2 パターン検証）をコンポーネント表へ反映 |
| Rev.0.4 | 2026-12-20 | xzyozi | MVP v0.1 Step 1–3（PR #13〜#17）完了・CI 合格に伴い `status: approved` へ昇格 |
| Rev.0.5 | 2026-12-20 | xzyozi | `#20` 同一プロセス・インメモリ外部言語境界（`optir-ffi` / `optir_py`）をコンポーネント表へ反映 |
