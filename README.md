# DEFAULT_PROJECT

Pythonプロジェクトの初期構成と、ドキュメント検証用のCI設定を管理するテンプレートです。

## 構成

- `pyproject.toml`: Pythonプロジェクトと開発ツールの基本設定
- `docs/`: 要求、設計、手順、検証結果などのドキュメント。文書を作成・更新するときは、[`docs/README.md`](docs/README.md) の規約に従う
- `.github/workflows/`: ドキュメントとMermaid図のCI定義
- `.github/scripts/`: CIから呼び出す検証スクリプト

## ドキュメント検証

ローカルでは次のコマンドで、`docs/` とルートREADMEを検証できます。

```powershell
python .github/scripts/validate_docs.py docs README.md
```

Mermaid図を検証する場合は、Node.jsが必要です。

```powershell
node .github/scripts/validateMermaidMarkdown.mjs --all
```

## CI契約

プロジェクト固有のビルド・テストは、`.github/ci.sh` または `Makefile` の `ci` ターゲットから実行します。ラッパースクリプトは `set -euo pipefail` を使用し、Makefileでは検証コマンドの失敗を無視しません。

契約が存在しない場合の扱いは、`.github/workflows/ci.yml` がソースコードの有無で動的に決めます。

| 状態                                             | 結果                   |
| :----------------------------------------------- | :--------------------- |
| 契約あり                                         | 契約を実行する         |
| 契約なし・ソースコードあり(派生プロジェクト)     | 設定漏れとして失敗する |
| 契約なし・ソースコードなし(このテンプレート自体) | 警告のみで成功する     |

ソースコードの判定では、`.github/`、`docs/`、`templates/`、`tests/` を除きます。リポジトリ変数 `CI_REQUIRE_CONTRACT` を `true` にすると契約なしを常に失敗にし、`false` にすると常に警告のみにします。コピーして使う場合は、設定の変更は不要です。

文書検証の対象は `docs/**/*.md` とルート `README.md` です。文書検証のスクリプトまたはワークフローが変更された場合も起動します。Mermaid検証は同じ文書範囲を対象にし、検証スクリプトと関連ワークフローの変更でも起動します。

TypeScriptプロジェクトでは `package.json` と `package-lock.json` を必ずコミットし、CIは `npm ci` だけを使用します。lockfileがない場合はCIを失敗させます。
