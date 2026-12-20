---
title: "環境・開発基盤仕様書"
document_type: "environment_specification"
document_number: "OPTIR-ENV-001"
document_role: "normative"
ssot_scope: "environment"
status: "approved"
version: "0.2"
created_at: "2026-12-20"
updated_at: "2026-12-20"
author: "xzyozi"
owner: "xzyozi"
purpose: "optir-core の開発・検証・CI 環境のツールチェーン要件、依存構成、および品質ゲート（QG-001〜QG-006）を定義するため"
related_documents:
  - "ドキュメントガバナンス（相対パス: ../README.md）"
  - "OPTIR-BD-001 基本設計書（相対パス: ../design/OPTIR-BD-001_基本設計書.md）"
  - "OPTIR-DD-001 最適化コア詳細設計書（相対パス: ../design/OPTIR-DD-001_最適化コア詳細設計書.md）"
  - "OPTIR-TEST-001 テスト計画・結果報告書（相対パス: ../test/OPTIR-TEST-001_テスト計画・結果報告書.md）"
  - "ADR-003 RustコアおよびClarabelバックエンド採用（相対パス: ../adr/ADR-003_RustコアおよびClarabelバックエンド採用.md）"
---

# 環境・開発基盤仕様書
**optir-core Rust ワークスペース・Python 検証基盤・品質ゲート定義**

---

## 1. 目的・対象範囲

- **目的**: `optir-core` の再現可能なビルド、静的解析、自動テスト、およびドキュメント検証の実行条件と合格基準を定める。
- **対象環境**: ローカル開発環境（macOS / Linux）および GitHub Actions CI 環境（Ubuntu）。
- **対象範囲**: Rust ワークスペース（`crates/optir-core` / `crates/optir-cli` / `crates/optir-runtime` / `crates/optir-ffi`）、Python ラッパー・契約テスト環境（`optir_py/` / `tests/` / `tools/`）、および `.github/ci.sh`・ワークフロー群。
- **対象外**: 個別開発者のエディタ設定、本番デプロイ先コンテナ基盤（Step 3 以降で定義）。

## 2. ハード要件・制約

- **互換性・安全制約**:
  - `optir-core`・`optir-cli`・`optir-runtime` は `unsafe_code = "forbid"` を強制する（`Cargo.toml` の `[workspace.lints.rust]`）。`crates/optir-ffi` の `extern "C"` 境界のみ明示的に `unsafe_code = "allow"` を指定し、`catch_unwind` でパニックを捕捉する。
  - すべての依存バージョンは `Cargo.lock` および `uv.lock` で固定し、CI では `--locked` / `--no-sync` で再現性を担保する。
- **境界制約**:
  - `crates/optir-core` は外部 JSON / ファイル I/O ライブラリへ直接依存しない設計境界を維持する（直列化は `crates/optir-cli` 側へ分離）。

## 3. 環境構成

| 要素 | バージョン / 固定方針 | 用途 | 定義ファイル |
| :--- | :--- | :--- | :--- |
| Rust ツールチェーン | `rustc` / `cargo` 1.75 以上（Edition 2021） | 最適化コア・CLI のビルドとテスト | `Cargo.toml` / `Cargo.lock` |
| Rust ソルバ依存 | `clarabel = "0.11.1"` | LP / QP / SOCP 錐内点法ソルバ | `crates/optir-core/Cargo.toml` |
| CLI 直列化依存 | `serde = "1"`, `serde_json = "1"`, `toml = "0.8"` | 外部 JSON サンプル読込・TOML プロファイル読込・結果出力 | `crates/optir-cli/Cargo.toml` |
| ランタイム隔離依存 | `serde = "1"`, `serde_json = "1"` | オンメモリパイプ IPC 直列化（`optir-worker`） | `crates/optir-runtime/Cargo.toml` |
| C ABI / Python 境界 | `cdylib` + `optir_py`（標準 `ctypes`, `py.typed`） | 同一プロセス・インメモリ呼び出し（`optir_ffi.h` / `OptirClient`、探索順: `OPTIR_FFI_LIB` → パッケージ同梱 → `target/{release,debug}`） | `crates/optir-ffi/Cargo.toml` / `optir_py/` / `pyproject.toml` |
| Python 検証基盤 | Python 3.10 以上（`.python-version` 準拠）＋ `uv` | Step 1 サンプル契約テスト・文書検証 | `pyproject.toml` / `uv.lock` |
| Python 開発ツール | `pytest`, `ruff`, `mypy`（`dev` extra） | Python 静的解析・型検査・テスト | `pyproject.toml` |
| Node.js（CI） | Mermaid CLI 実行環境 | Markdown 内 Mermaid 図構文検証 | `.github/workflows/validate-mermaid.yml` |

## 4. 品質ゲート定義（SSOT）

設計書およびテスト文書は、以下のゲート ID により本表を参照する。

| ゲートID | 区分 | 実行対象 | 実行コマンド | 合格基準 | 実行契機 |
| :--- | :--- | :--- | :--- | :--- | :--- |
| **QG-001** | Rust 書式検査 | 全 Rust クレート | `cargo fmt --all --check` | 差分なし（終了コード 0） | `.github/ci.sh`（PR / Push） |
| **QG-002** | Rust 静的解析 | 全 Rust ターゲット | `cargo clippy --workspace --all-targets --locked -- -D warnings` | 警告 0 件（終了コード 0） | `.github/ci.sh`（PR / Push） |
| **QG-003** | Rust 単体・結合テスト | `optir-core` / `optir-cli` / `optir-runtime` / `optir-ffi` | `cargo test --workspace --locked` | 全テストケース合格（スキップなし） | `.github/ci.sh`（PR / Push） |
| **QG-004** | Python 品質・契約テスト | `optir_py/`・`tests/`・`pyproject.toml` | `cargo build --release --locked -p optir-ffi` ＋ `uv run --no-sync ruff check .` / `ruff format --check .` / `mypy .` / `OPTIR_REQUIRE_FFI=1 pytest -v` | 全検査エラー 0 件・FFI 実結合含む全テスト合格（スキップなし） | `ci-python.yml`（PR / Push） |
| **QG-005** | 文書ガバナンス検証 | `docs/`・`README.md` | `python3 .github/scripts/validate_docs.py docs README.md` | エラー 0 件（終了コード 0） | `validate-docs.yml`（PR / Push） |
| **QG-006** | Mermaid 構文検証 | `docs/`・`README.md` | `node .github/scripts/validateMermaidMarkdown.mjs --all` | 全図の構文エラー 0 件 | `validate-mermaid.yml`（PR / Push） |

## 5. 改訂履歴 (Change Log)

| 版数 | 改訂日 | 変更者 | 変更内容・変更理由 (Why) |
| :--- | :--- | :--- | :--- |
| Rev.0.1 | 2026-12-20 | xzyozi | 初版作成（Rust ワークスペース・Python テスト環境および品質ゲート QG-001〜QG-006 を定義） |
| Rev.0.2 | 2026-12-20 | xzyozi | `optir-runtime`・`toml` 依存の反映および MVP v0.1 Step 1–3 完了に伴い `status: approved` へ昇格 |
| Rev.0.3 | 2026-12-20 | xzyozi | `#20` `crates/optir-ffi`（`cdylib`・`unsafe` 局所化）および `optir_py`（ゼロ依存 `ctypes`）を追記 |
| Rev.0.4 | 2026-12-20 | xzyozi | `optir_py` パッケージ化（`py.typed`, `OPTIR_FFI_LIB` 解決規約）および `QG-004` での `optir-ffi` 実結合強制（`OPTIR_REQUIRE_FFI=1`）を反映 |
