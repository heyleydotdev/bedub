# 0003 — Run Models in-process with ONNX Runtime on DirectML

## Status

Accepted.

## Context

Bedub can download Models but cannot run them. The catalogue's upstream checkpoints are
Coqui VITS `.pth` files whose reference runner is a Python Flask server with `torch` and
`TTS==0.21.1`. Shipping that stack would add a Python runtime and gigabytes to a Rust
desktop app, and Synthesis must work offline. The app targets Windows x64 and GPU execution.

The text frontend is small: Sinhala is romanised by a table replacement, then encoded as
characters from the model config (`use_phonemes: false`, `add_blank: true`). Only the
acoustic network is heavy.

## Decision

Run inference in-process with ONNX Runtime through the `ort` crate, using the DirectML
execution provider on Windows x64. Models are converted once by a developer-only
`tools/export_onnx.py` (Python 3.11, torch, coqui-tts) and published as `.onnx` plus config
in one Hugging Face repository per Voice under the `heyleydotdev` organisation
(`heyleydotdev/bedub-sinhala-<voice>`); the upstream repository is recorded as provenance.
The export wraps VITS inference so the duration noise and `z` are graph inputs, exports
dynamic axes at opset 17 in fp32, and is validated against PyTorch with the same noise by
log-mel spectrogram comparison plus listening. Exported files' sizes and SHA-256 are pinned
in the catalogue.

The romanizer is ported to Rust and tested against the Python implementation. The engine is
one dedicated worker thread owning at most one session, with jobs queued one at a time;
switching Voice reloads the session. Cancellation interrupts an in-flight load or inference
where the runtime supports it (see `0004`). Synthesis requires DirectML; there is no CPU
path in the product, and availability is probed at startup.

The first consumer is Test voice in the Models section: it synthesises arbitrary Sinhala
text, writes a 16-bit PCM WAV at the model's sample rate under app data, and plays it in the
app (see `0004`). Failures surface inline in the Test voice dialog and are logged under a
Synthesis source.

## Considered Options

- **Bundled Python + Coqui sidecar**: proven reference inference, but roughly 1–2 GB per
  platform, fragile dependency pins and a second runtime to ship. Rejected.
- **Reimplement VITS in Rust**: no runtime dependency, but a large numerical
  reimplementation with high fidelity risk and its own weight conversion. Rejected.
- **CUDA execution provider**: faster, but needs CUDA and cuDNN DLLs bundled or installed.
  Rejected for v1; provider selection is isolated so it can be added later.
- **Stock Coqui `export_onnx`**: leaves `torch.randn` inside the graph, so runs cannot be
  compared; the noise-input wrapper is required instead.

## Consequences

- The app adds ONNX Runtime (DirectML build) but no Python, and Synthesis stays offline.
- The catalogue stops downloading `.pth` and `romanizer.py`; Model identity moves to the
  assets repository.
- Audio parity is verified manually. CI has no GPU, so the engine end-to-end test is
  `#[ignore]` and run on a developer GPU; romanizer, config parsing and WAV writing stay
  unit-tested in CI.
- DirectML is in sustained engineering. CUDA is the planned upgrade if DirectML is slow.
- The `.pth` files (~1 GB) are probably training checkpoints. The exported inference graph
  should be smaller, but its size is known only after export.
