# `optir-cli/src`

`optir-core` の外側で動作する**外部境界層（ファイル入出力・シリアライズ・単体リプレイ・A/B 比較 CLI）**の実装配置ディレクトリです。

## 責務と境界方針

- **外部 I/O 隔離**: JSON スナップショット／結果の変換（`codec.rs`）、A/B 比較レポート生成（`ab.rs`）、および**外部 TOML 制約・調整プロファイルの読込・検証・合成（`profile.rs`）**はすべてこの層（または外部アダプタ層）で行います。
- **コア境界維持**: 変換・合成した後はインメモリ構造体として [`optir-core`](../../optir-core/src/README.md) へ渡します。

## 外部制約ファイル（TOML）の方針・非常数管理

- コメント付きで編集しやすい **TOML 形式**を用い、まずは**汎用項目のみ**（`[weights]`・`[group_weights]`・`[ramp_limits]`・`[solver]`・`[constraints.<id>]` の有効化/上下限/ソフト化/ステージ上書き）を対象とします。
- **常数管理では基本的には扱いません**: 物理定数・数学定数・ドメイン固有の固定係数・コード上の不変定数などは外部 TOML ファイルへ切り出さず、`deny_unknown_fields` により未知キーを明示的に拒否します。
- 監査・再現性確保のため、`schema_version` チェックおよび正規化ハッシュ（`profile_hash`）の出力を行います。

## 関連ドキュメント

- [OPTIR-REQ-001 要件定義書](../../../docs/features/OPTIR-REQ-001_汎用制約最適化コアMVP要件定義書.md)
- [OPTIR-BD-001 基本設計書](../../../docs/design/OPTIR-BD-001_基本設計書.md)
- [OPTIR-DS-001 データ構造仕様書](../../../docs/design/OPTIR-DS-001_データ構造仕様書.md)
