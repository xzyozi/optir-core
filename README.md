# optir-core

単一断面・連続 LP/QP に特化した汎用制約最適化コア（MVP v0.1 設計中）です。
複数ドメイン間で制約・重み・フォールバック方針を**コア無改修かつ再現可能に調整できる基盤**（Tunability / Replayability / Debuggability）を目指しています。

## 現在のステータス

- 要件定義（`draft`）および壁打ち（GitHub Milestone `#6`）を進行中です。
- 正本ドキュメント：
  - 要件定義書: [OPTIR-REQ-001 汎用制約最適化コア（MVP v0.1）要件定義書](docs/features/OPTIR-REQ-001_汎用制約最適化コアMVP要件定義書.md)
  - 用語集: [CONTEXT.md](CONTEXT.md)
  - ドキュメントガバナンス: [docs/README.md](docs/README.md)
  - ブランチ運用: [Git Flow 運用規約](docs/setup/git_flow_and_branch_policy.md)

## リポジトリ構成

- `pyproject.toml`: Python プロジェクトおよび開発・品質検証ツール（Ruff / Mypy / Pytest）設定
- `docs/`: 要求、設計、手順、検証結果などのドキュメント（[`docs/README.md`](docs/README.md) の規約に準拠）
- `tests/`: テストスイート
- `.github/workflows/`: CI・ドキュメント・Mermaid 検証ワークフロー定義
- `.github/scripts/`: CI から呼び出す検証スクリプト

## ドキュメント検証

ローカルでは次のコマンドで `docs/` とルート `README.md` を検証できます。

```bash
python3 .github/scripts/validate_docs.py docs README.md
```

Mermaid 図を検証する場合は Node.js（および `mmdc`）が必要です。

```bash
node .github/scripts/validateMermaidMarkdown.mjs --all
```

## CI 契約

プロジェクト固有のビルド・テストは、`.github/ci.sh` または `Makefile` の `ci` ターゲットから実行します。ラッパースクリプトは `set -euo pipefail` を使用し、Makefile では検証コマンドの失敗を無視しません。

契約が存在しない場合の扱いは、`.github/workflows/ci.yml` がソースコードの有無で動的に決めます。

| 状態                                             | 結果                   |
| :----------------------------------------------- | :--------------------- |
| 契約あり                                         | 契約を実行する         |
| 契約なし・ソースコードあり(派生プロジェクト)     | 設定漏れとして失敗する |
| 契約なし・ソースコードなし(実装着手前の初期構成) | 警告のみで成功する     |

ソースコードの判定では、`.github/`、`docs/`、`templates/`、`tests/` を除きます。リポジトリ変数 `CI_REQUIRE_CONTRACT` を `true` にすると契約なしを常に失敗にし、`false` にすると常に警告のみにします。

文書検証の対象は `docs/**/*.md` とルート `README.md` です。文書検証のスクリプトまたはワークフローが変更された場合も起動します。Mermaid 検証は同じ文書範囲を対象にし、検証スクリプトと関連ワークフローの変更でも起動します。
