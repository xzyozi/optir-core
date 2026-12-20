# `optir-runtime/src`

`optir-core` を一切変更せず外側で結合する**実行オーケストレーション・隔離境界・検証アダプタ層**（Step 3）です。

## 責務と境界方針

- **第2層 `Verifier` バイパス禁止（`N-03`）**: `ControlCycleRunner` は `Optimal` であっても必ず `OutcomeVerifier` を通過させ、不合格時は `ReasonCode::VerifyNg` として決定的な `FallbackPolicy` へ退避します。
- **監査ログ構造化（`N-04`）**: 全周期で `AuditRecord`（`snapshot_id`, `config_hash`, `schema_version`, `execution_path`, `status`, `reason_code`, `iterations`, `solve_time_ms`, `verifier_error`, `duals`, `active_constraints`）を生成します。
- **オンメモリ・パイプ隔離実行（`A-02` / `N-02`）**: `IsolatedProcessSolver` は同一の `OptimizationSolver` トレイトを実装し、ディスク一時ファイルを経由せず `stdin` / `stdout` パイプのみで `optir-worker` と通信します。時間超過時は子プロセスを停止し `ReasonCode::Timeout`、異常終了時は `ReasonCode::Numerical` へ退避して親プロセスを保護します。
- **汎用 2 パターン検証（`AC-02`）**: `adapters.rs` の `AllocationAdapter` と `SequentialCtrlAdapter` は、特定ドメイン固有名を持たない汎用構造のまま `optir-core` 無変更で往復・逐次再線形化を検証します。

## 関連ドキュメント

- [OPTIR-REQ-001 要件定義書](../../../docs/features/OPTIR-REQ-001_汎用制約最適化コアMVP要件定義書.md)
- [OPTIR-BD-001 基本設計書](../../../docs/design/OPTIR-BD-001_基本設計書.md)
- [OPTIR-TEST-001 テスト計画・結果報告書](../../../docs/test/OPTIR-TEST-001_テスト計画・結果報告書.md)
