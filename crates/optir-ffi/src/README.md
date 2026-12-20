# `optir-ffi/src`

外部言語（Python `ctypes`、C / C++ 等）から**同一プロセス・インメモリ**で `optir-core` を呼び出すための極小 C ABI `cdylib` 境界（`#20`）です。

## 責務と境界方針

- **インメモリ RAM 呼び出し**: ディスク一時ファイルやサブプロセス起動を使わず、UTF-8 JSON バイトバッファ（`IpcRequest` / `IpcResponse`）で受け渡します。
- **`unsafe` 局所化**: ワークスペース既定の `unsafe_code = "forbid"` を `optir-core` / `optir-cli` / `optir-runtime` に維持したまま、本クレートの `extern "C"` 境界のみに `unsafe` と `catch_unwind` パニック捕捉を閉じ込めています。
- **対応ヘッダ・Python ラッパー**:
  - C ヘッダ: [`../include/optir_ffi.h`](../include/optir_ffi.h)
  - Python `ctypes` ラッパー: [`../../../optir_py/client.py`](../../../optir_py/client.py)
