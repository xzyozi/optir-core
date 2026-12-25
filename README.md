# optir-core

単一断面・連続 LP/QP に特化した汎用制約最適化コア（MVP v0.1）です。
複数領域間で制約・重み・フォールバック方針を**コア無改修かつ再現可能に調整できる基盤**（Tunability / Replayability / Debuggability）を Rust で実装しています。

## 現在のステータス（MVP v0.1 Step 1–3・Python/C ABI 境界実装済み）

- **コア & 境界実装**: Rust ワークスペース（`optir-core` / `optir-cli` / `optir-runtime` / `optir-ffi`）およびゼロ依存 Python `ctypes` ラッパー（`optir_py`）を実装済み。外部 TOML プロファイル（汎用項目限定・非常数管理）で調整可能。
- **検証サンプル**: `samples/step1/` 配下に性質の異なる 2 種類の問題構造 × 各 4 断面の汎用サンプルを整備済み。
- **正本ドキュメント**:
  - 要件定義書: [OPTIR-REQ-001 要件定義書](docs/features/OPTIR-REQ-001_汎用制約最適化コアMVP要件定義書.md)
  - 基本設計書: [OPTIR-BD-001 基本設計書](docs/design/OPTIR-BD-001_基本設計書.md)
  - 詳細設計書: [OPTIR-DD-001 最適化コア詳細設計書](docs/design/OPTIR-DD-001_最適化コア詳細設計書.md)
  - データ構造仕様書: [OPTIR-DS-001 データ構造仕様書](docs/design/OPTIR-DS-001_データ構造仕様書.md)
  - 環境・開発基盤仕様書: [OPTIR-ENV-001 環境・開発基盤仕様書](docs/setup/OPTIR-ENV-001_環境・開発基盤仕様書.md)
  - テスト計画・結果報告書: [OPTIR-TEST-001 テスト計画・結果報告書](docs/test/OPTIR-TEST-001_テスト計画・結果報告書.md)
  - 意思決定記録 (ADR): [ADR-002](docs/adr/ADR-002_インメモリIR境界と汎用表現.md) / [ADR-003](docs/adr/ADR-003_RustコアおよびClarabelバックエンド採用.md)
  - 用語集・ガバナンス・運用: [CONTEXT.md](CONTEXT.md) / [docs/README.md](docs/README.md) / [Git Flow 運用規約](docs/setup/git_flow_and_branch_policy.md)

## リポジトリ構成

- `Cargo.toml` / `crates/optir-core/`: 完全インメモリの最適化コア（診断、`W/U/L` スラック展開、辞書式多段階求解、自己検算）
- `crates/optir-cli/`: 外部 JSON コーデック、TOML プロファイル読込、単体 `replay` CLI、バッチ `ab` 退縮比較 CLI
- `crates/optir-runtime/`: 第2層 `Verifier` 強制境界、監査ログ、オンメモリパイプ隔離実行、汎用 2 パターン検証アダプタ
- `crates/optir-ffi/` / `optir_py/`: 同一プロセス・インメモリ C ABI（`optir_ffi.h`）およびゼロ依存 Python `ctypes` ラッパー
- `tools/`: 任意の時刻付き CSV 系列群を汎用 `OptimizationSnapshot` コーパスへ変換する検証ツール
- `samples/step1/`: Step 1 検証用の汎用 IR サンプル断面群（`allocation_qp` / `sequential_ctrl` / `example_profile.toml`）
- `pyproject.toml` / `tests/`: Python 契約テスト（`pytest`）および品質設定（Ruff / Mypy）
- `docs/`: 要求、設計、ADR、環境仕様、手順、検証結果などのドキュメント（[`docs/README.md`](docs/README.md) 準拠）
- `.github/`: CI 契約（`.github/ci.sh`）、ワークフロー定義、検証スクリプト

## 他プロジェクトからの利用（Git submodule 不要）

本リポジトリは Git submodule にせず、Cargo の Git 依存または Python パッケージとして利用します。

### Rust（Cargo Git 依存）

利用側の `Cargo.toml` にタグ固定で追加します（Private レジストリは不要です）。

```toml
[dependencies]
optir-core = { git = "https://github.com/xzyozi/optir-core.git", tag = "v0.0.2" }
# 隔離実行・Verifier境界も使う場合
optir-runtime = { git = "https://github.com/xzyozi/optir-core.git", tag = "v0.0.2" }
```

### Python（`.venv` / `site-packages`）

```bash
uv add "optir-core @ git+https://github.com/xzyozi/optir-core.git@v0.0.2"
# または: pip install "optir-core @ git+https://github.com/xzyozi/optir-core.git@v0.0.2"
```

> **注意**: 現在の wheel には共有ライブラリ（`liboptir_ffi.{so,dylib}` / `optir_ffi.dll`）を同梱していません。
> Python から利用する場合は、`cargo build --release -p optir-ffi` でビルドしたライブラリへのパスを環境変数 `OPTIR_FFI_LIB` で指定してください。

## 検証・CLI 実行コマンド

```bash
# Rust CI 契約（書式 / Clippy / 単体・CLI結合テスト）
bash .github/ci.sh

# CLI 単体リプレイ / バッチ A-B 比較 / C ABI 共有ライブラリビルド
cargo run -p optir-cli -- replay samples/step1/sequential_ctrl/03_soft_violation.json --config samples/step1/example_profile.toml
cargo run -p optir-cli -- ab samples/step1
cargo build --release -p optir-ffi

# Python 品質・サンプル契約テスト（optir-ffi 実結合）
cargo build --release --locked -p optir-ffi
OPTIR_REQUIRE_FFI=1 uv run --no-sync pytest -v
uv run --no-sync ruff check . && uv run --no-sync ruff format --check . && uv run --no-sync mypy .

# ドキュメント・Mermaid 検証
python3 .github/scripts/validate_docs.py docs README.md
node .github/scripts/validateMermaidMarkdown.mjs --all
```

## CI 契約

プロジェクト固有のビルド・テストは `.github/ci.sh` から実行します（`set -euo pipefail` 準拠）。`.github/workflows/ci.yml` がリポジトリ内のソースコード有無を検出し、`.github/ci.sh` を起動します。

文書検証の対象は `docs/**/*.md` とルート `README.md` です。文書検証のスクリプトまたはワークフローが変更された場合も起動します。Mermaid 検証は同じ文書範囲を対象にし、検証スクリプトと関連ワークフローの変更でも起動します。
