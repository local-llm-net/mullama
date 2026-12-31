# Changelog

## [Unreleased]

### Added
- `mullama acp` exposes local chat over Agent Client Protocol v1 stdio, with streaming, cancellation and in-memory sessions.
- Ollama `/api/chat` accepts `format` (`"json"` or a JSON schema, enforced with a grammar) and `tools` (calls returned as `message.tool_calls` with object `arguments`), and messages with `role: "tool"`, `tool_name`, `tool_calls` and no `content` (#63).
- **Remote access (beta)**: `mullama serve --lan` (all interfaces + mDNS/DNS-SD `_localllm._tcp`) and `--tailscale` (Tailscale IPs + loopback), combinable, with optional `--tailscale-https` (`tailscale serve --https=443`, only if 443 is free, removed again on exit). Both require a bearer token, generated once and persisted (0600) in `<data dir>/remote/token`. A startup banner shows the URLs and a pairing QR code/link (`localllm://pair?v=1&...`, the shared pairing spec v1). New `mullama remote token [--regenerate]` and `mullama remote pair [--json]` commands. Library: `mullama::daemon::remote`.

### Changed
- `GET /health` returns JSON (`status`, `kind`, `version`, `model_loaded`, `auth_required`) instead of plain `ok`, matching the documented response. It stays unauthenticated.
- CLI errors print as `Error: <message>` instead of their debug form.
- `daemon_config.json` is written with mode 0600 when it contains an API key.
- `format-conversion` builds against **FFmpeg 6 to 9** (Ubuntu 24.04: 6.1, Ubuntu 26.04: 8.0, current Homebrew: 9.1) instead of only FFmpeg 6 and older. It now uses `ffmpeg-sys-next` 9.1 from crates.io, which detects the installed FFmpeg version, instead of a vendored copy of 6.1.

### Fixed
- Replies cut by `max_tokens` or a full context window report `length` (OpenAI/Ollama) or `max_tokens` (Anthropic), including streaming and tool replies. Anthropic streams include the final `message_delta`; Ollama final responses include `done_reason` (#116).
- Batched mode (the default on macOS): a reply that reached `max_tokens` lost the text of its last token, so `max_tokens: 1` returned an empty reply (#111).
- A generation that fails after its stream opened ends with an error (an `error` event or line, by API) instead of `finish_reason: "stop"`, `done: true` or `message_stop`. Batched mode still ends such a reply as if it were complete (#112).
- Streaming requests (`/v1/chat/completions`, `/api/chat` and the other text routes) with a prompt longer than the context window return the same HTTP error as without streaming, instead of 200 with an empty reply (#112).
- Ollama routes (`/api/generate`, `/api/chat`, `/api/show`, `/api/copy`, `/api/delete`, `/api/embeddings`) accept a JSON body whatever its `Content-Type` (e.g. `curl -d`), as Ollama does, instead of answering 415 (#96).
- `/v1/chat/completions` and `/v1/completions`: requests without a token limit are no longer cut off at 512 tokens; they run until the model stops or the context window is full, capped by `--max-tokens-limit`. `max_completion_tokens` is honoured (and wins over `max_tokens`), and `stop` can be a single string. A limit larger than the room left in the context window is reduced to fit instead of failing the request (#58).
- `response_format: {"type": "json_schema"}` on `/v1/chat/completions` failed for every schema with "Failed to create grammar sampler": the hand-written converter produced rule names llama.cpp rejects. JSON schemas are now converted by llama.cpp's own converter (`common/json-schema-to-grammar`), and `json_object` allows any JSON object instead of only `{}`. New `Grammar::from_gbnf_text`, `Grammar::from_json_schema`, `grammar::validate_gbnf` and `structured_output::json_schema_to_gbnf`.
- HTTP API key check: a key that differed from the configured one only by a multiple of 256 extra trailing bytes was accepted (the length difference was truncated to a byte). An empty configured key (e.g. `MULLAMA_API_KEY=""`) no longer matches an empty `Bearer` header. The `Bearer` scheme is now case-insensitive.

## [0.5.1] - 2026-12-03

Release builds only: 0.5.0's release workflow failed on several platforms, so
not every archive was published. No library or server changes.

### Fixed
- Linux arm64 builds (`c_char` is unsigned there) and cross-compiles (bindgen no longer gets the host's gcc include directories).
- Windows: builds with Visual Studio 2026 (cmake 0.1.58), short build paths for Vulkan, Windows arm64 built with the ClangCL toolset (MSVC proper rejects ggml-cpu's portable arm64 flags) and with `/EHsc` (cpp-httplib's exceptions).
- CUDA: links cuBLASLt and the driver API; NCCL is off (it was picked up from NVIDIA's devel images but never linked).
- The FFI shared library is built from position-independent objects, including CUDA's.
- Python wheels: libclang in the manylinux container, `lib` (not `lib64`) install directory, macOS 11 baseline (llama.cpp uses `std::filesystem`), and Linux wheels tagged `manylinux_2_31` (llama.cpp's C++ needs GLIBCXX 3.4.25).
- Docker images build again (workspace members and vendored files were excluded from the build context; the CUDA image lacked OpenSSL headers).
- macOS x64 builds run on the macos-15-intel runners (macos-14 was retired).

## [0.5.0] - 2026-12-02

### Added
- **Inkling 2 Mini** (Thinking Machines; 26B looped MoE, 3.4B active, Apache-2.0) via llama.cpp's mainline `inkling2_loop` architecture. Registry alias `inkling-2-mini` (`ggml-org/Inkling-2-Mini-GGUF`, IQ4_NL, ~17.6 GB).
- **LFM2.5** (Liquid AI; `lfm2` / `lfm2moe`) registry aliases: `lfm2.5:350m`, `lfm2.5:1.2b` (QAD Q4_0), `lfm2.5:2.6b`, `lfm2.5:8b-a1b`, `lfm2.5:24b-a2b` (official `LiquidAI/*-GGUF` repos). LFM2.5 is under the LFM Open License v1.0, not Apache-2.0.
- **Native tool calling** on `/v1/chat/completions`: requests with `tools` are rendered with the model's own GGUF chat template (Jinja, via llama.cpp's `common/chat`), and the reply is parsed by llama.cpp's per-model parsers into `message.tool_calls` with `finish_reason: "tool_calls"` (streamed requests get a `tool_calls` delta). `tool_choice: "required"` / a named function use the template's grammar. Tool-result turns (`role: "tool"`) are rendered natively. Reasoning text is returned separately in `thinking`. Previously tools were never shown to the model and replies were never parsed into `tool_calls`. (The Anthropic endpoint does not take tools yet.)
- `mullama::chat_template` (`ChatTemplates`, `ChatRender`): the same template rendering and parsing as a library API.
- The model registry (`configs/models.toml`) is built into the binary again and used when no `models.toml` override exists, so `mullama pull lfm2.5:2.6b` works out of the box (the file is now in the crate's include list, which is what broke 0.3.0).
- `MULLAMA_HOME` / `mullama serve --data-dir <dir>`: keep everything mullama writes (state database, KV store, downloads, Ollama-registry cache, daemon config, log, pid, registry override) under one directory, for applications that embed a private instance.
- `mullama serve` flags for running under a supervisor: `--host` / `--port` (aliases of `--http-addr` / `--http-port`), `--no-ipc` (HTTP only), `--no-ui` (don't serve `/ui`), `--exit-on-load-error`. The IPC socket defaults to `<data-dir>/mullama.sock` when a data dir is set.
- `cuda` / `vulkan` / `rocm` / `sycl` / `rpc` cargo features now select the llama.cpp backend (previously only the `LLAMA_*` environment variables did).
- Release builds: Linux x64 and arm64 Vulkan, Windows x64 CPU / Vulkan / CUDA, Windows arm64 CPU (+ Vulkan, experimental), macOS arm64 Metal and x64 CPU, Linux x64 CUDA. Windows builds link the C runtime statically; release binaries are portable (no `-march=native`) single executables. Each archive has a `.sha256`.

### Changed
- **llama.cpp synced to upstream b12916** (2026-12-02; `local-llm-net/llama.cpp` branch `mullama-parity`, commit `e5cd6e34`). The previous fork-only Metal source split is upstream now (#26561). The submodule and the `build.rs` download fallback point at `github.com/local-llm-net/llama.cpp`.
- FFI declarations updated for the new llama.cpp ABI: `llama_model_params` (`load_mode` / `lazy_mode` replace `use_mmap` / `use_mlock` / `use_direct_io`; `load_mtp`), `llama_context_params` (`n_outputs_max_per_seq`, MoE cache fields; `defrag_thold` removed), `llama_model_quantize_params`, `llama_perf_context_data`, `mtmd_context_params`, `mtmd_input_text` (`text_len`), `ggml_type` and RoPE type values, and the penalties / DRY / mirostat sampler signatures. LoRA uses `llama_set_adapters_lora`; control vectors use `llama_set_adapter_cvec`.
- `Sampler::penalties` takes the vocabulary size first; `Sampler::dry` no longer takes `n_ctx_train`. `Sampler::softmax` and `Context::set_warmup` are deprecated no-ops (removed upstream).
- `mullama serve` exits with an error when the HTTP port can't be bound (it used to keep running with IPC only), and stops gracefully on SIGTERM as well as Ctrl+C. An API key passed via `--api-key` / `MULLAMA_API_KEY` is no longer echoed to stdout.
- Repository URLs point at `github.com/local-llm-net/mullama`.

### Fixed
- **Releases had no assets**: v0.4.0's release workflow stopped at the version check (`bindings/python/pyproject.toml` and `bindings/node/package.json` were still 0.3.1), which skipped every build and the GitHub Release upload. Versions are aligned, and the GitHub Release job now runs whenever the version check passed, attaching every archive that built.
- Streaming chat tokenized the rendered prompt without parsing special tokens, so chat-template markers reached the model as plain text (garbled replies such as a lone `assistant`).
- Streaming chunks reported the chunk counter as the OpenAI `choices[].index`; it is always 0 now.
- The batched scheduler (default on macOS) accepted every sampled token twice, double-counting repetition penalties and aborting grammar-constrained requests.
- Several FFI declarations had drifted from llama.cpp (wrong argument lists for the FIM token getters, lazy grammar and mirostat samplers; struct sizes for quantize params and perf data), which could corrupt memory when those APIs were used.
- `build.rs` no longer builds llama.cpp's tools, server and app binaries (only the libraries mullama links), and builds without OpenSSL.
- `build.rs` switching between shared and static llama.cpp builds in the same target dir failed on a stale CMake cache; Windows builds used the host (not target) architecture and always the dynamic CRT.

## [0.4.0] - 2026-06-26

### Added

#### Agentic inference — the cache *is* the conversation
- **Cross-turn KV reuse**: a named `session` pins a context-pool slot and keeps its KV cache alive across turns. Each turn matches the new prompt's longest common prefix against the cached tokens, drops only the divergent tail, and decodes just the new suffix — turning per-turn prefill from `O(history)` into `O(delta)`. Numerically identical to a full decode (greedy parity preserved). Measured up to **27–28× less prefill** by turn 11 of a 12-turn agent loop.
- **Sliding-window pruning**: `session_keep_turns=N` trims everything older than the last N user turns before rendering, bounding prompt + pinned KV so long sessions can't overflow `n_ctx` (which otherwise crashes the decode).
- **Durable content-addressed KV store**: a sled-backed CAS (`~/.mullama/kv-cas/`) persists each session's token sequence + per-sequence KV blob, so a daemon restart restores instead of re-prefilling the whole history. Gated by a compatibility digest (model + KV-layout params). Restore keeps the delta-prefill win across restarts; restored output is token-identical.
- **Multi-session scheduling**: sessions pin to pool slots by affinity with durable-safe LRU eviction (an evicted session's KV is persisted, so it restores rather than re-prefilling). Concurrent requests to different sessions decode in parallel across slots.
- **Background hydrator with hydration modes**: pre-warms dormant durable sessions into free slots so their next request is a hot in-memory hit. `--hydration off|idle|active`; default is platform-aware — `active` (parallel-fill, pre-warm during live decodes) on macOS / Apple Silicon where unified memory has the bandwidth headroom, `idle` on x86. `active` mode keeps one slot free as headroom for live traffic.
- **Agent file-access prefetcher**: predicts the files an agent will read next (import-following + directory locality, parsed from conversation content) and warms the OS page cache during idle windows.

#### Constrained decoding
- **Grammar in the streaming path**: structured-output grammars (`response_format`) now apply to streaming responses identically to non-streaming.
- **Tool-call constrained decoding**: `tools` + `tool_choice` (`required` / specific function) synthesize a GBNF grammar that forces a valid JSON tool call with the name constrained to the offered tools. Fixes two latent grammar-engine crashes (sampler ordering and a double-`accept` that aborted the grammar / double-counted penalties).

#### Speculative decoding & quantization
- **Prompt-lookup speculative decoding**: greedy-exact, single-model n-gram speculation — propose next tokens by matching the suffix against history, verify in one batched target pass (`Context::decode_batch_argmax`). Output is token-for-token identical to greedy. Measured **72.6% acceptance / ~6.9 tokens-per-forward-pass / up to 6.8×** on repetitive/structured output (break-even on prose). See `examples/speculative_lookup.rs`.
- **INT4 group quantization + Hadamard rotation kernel**: a self-contained 4-bit group-quantization runtime kernel (6.4× vs f32) with an optional QuaRot-style rotation. See `examples/int4_rotation_demo.rs`. (Standalone kernel — not yet wired into the llama.cpp graph.)

#### Benchmarks & docs
- `docs/AGENTIC_PERFORMANCE.md`: measured per-feature performance map with reproduction commands and honest caveats.
- `bench/run_agentloop.sh`, `bench/concurrent_sessions.py`: reproduction harnesses for the KV-reuse and concurrent-throughput benchmarks.

## [0.3.1] - 2026-05-20

### Fixed
- **Packaging**: `0.3.0` failed to build from crates.io with the `daemon` feature because `configs/models.toml` was not in the published include list. The daemon's model registry no longer embeds that TOML via `include_str!`.

### Changed
- **Model registry lookup**: `ModelRegistry::load_embedded()` is removed. The daemon now loads the registry via `ModelRegistry::load_default()`, which searches:
  1. `$MULLAMA_REGISTRY` (path to a TOML file), then
  2. `<config_dir>/mullama/models.toml` (e.g. `~/.config/mullama/models.toml` on Linux, `~/Library/Application Support/mullama/models.toml` on macOS, `%APPDATA%\mullama\models.toml` on Windows).

  If neither is found, an empty registry is used. Local paths and explicit `hf:` / `ollama:` prefixes still resolve without a registry; only the short-name aliases (e.g. `llama3.2:1b`) require one. The repository's `configs/models.toml` is still shipped as a starter file users can copy into their config directory.

## [0.3.0] - 2026-04-02

### Added

#### Memory Management & Multi-Model Intelligence
- **mimalloc everywhere**: Global allocator now active for library users and all bindings via `use-mimalloc` feature
- **Per-model statistics**: Track requests, tokens, tok/s, memory, and last-used time per model
- **Memory estimation**: `estimate_model_memory()` calculates expected memory before loading
- **Resource limits**: `--max-models`, `--max-memory`, `--eviction-policy`, `--idle-unload` CLI flags
- **LRU eviction**: Automatically unload least-recently-used models when limits are reached
- **sled persistent store**: Per-model stats, metadata cache, prompt cache, and sessions survive daemon restarts
- **Enhanced metrics**: Per-model Prometheus metrics at `/metrics` with tok/s, memory, request counts
- **Rich `mullama ps`**: Table view with per-model memory, requests, tok/s, last used
- **ModelDetailedStats**: Expanded daemon stats in protocol and status endpoints

#### Build System
- **Vulkan backend**: `LLAMA_VULKAN=1` enables AMD/NVIDIA/Intel GPU support via Vulkan
- **SYCL backend**: `LLAMA_SYCL=1` enables Intel Arc GPU support
- **RPC backend**: `LLAMA_RPC=1` enables distributed inference across machines
- **Configurable CPU features**: `LLAMA_AVX=0`, `LLAMA_AVX512=1`, `LLAMA_PORTABLE=1`, etc.
- **Updated CUDA architectures**: Default includes Hopper (H100), configurable via `LLAMA_CUDA_ARCHS`
- **BLAS controls**: `LLAMA_BLAS=1`, `LLAMA_BLAS_VENDOR`, `LLAMA_NO_ACCELERATE=1`

#### Full Model Control
- **Expanded CLI flags**: `--flash-attn`, `--cache-type-k`, `--cache-type-v`, `--mlock`, `--no-mmap`, `--batch-size`, `--rope-freq-base`, `--rope-freq-scale`, `--split-mode`, `--defrag-thold`
- **Expanded IPC protocol**: All model loading params available via `Request::LoadModel`
- **Expanded HTTP API**: `LoadModelRequest` accepts all params
- **DaemonConfig defaults**: Server-level defaults for all model params

#### Developer Experience
- **Hardware presets**: `HardwarePreset` enum with 7 presets (CpuLowMemory through MaxPerformance)
- **Auto-detection**: `HardwarePreset::detect()` picks optimal preset for current hardware
- **Preset API in all bindings**: Python, Node.js, Go, PHP all expose presets
- **Expanded FFI**: Context params include KV cache types, RoPE, defrag threshold
- **PHP ContextParams/ModelParams/HardwarePreset**: Full typed PHP 8.1+ classes

#### Documentation
- **Hardware Configuration Guide**: Recipes for CPU, NVIDIA, AMD, Intel, Apple Silicon, multi-GPU
- **Performance Tuning Guide**: Flash attention, KV cache, mmap/mlock, threading, quantization
- **Runnable examples**: `simple.rs` and `multi_model.rs` with real load->generate->print flows

### Changed
- Version bumped to 0.3.0
- `mimalloc` global allocator moved from binary to library (when `use-mimalloc` feature is active)
- `DaemonStats` expanded with memory and per-model detail fields

### Fixed
- CUDA architecture list now includes Hopper (sm_90, sm_90a) for H100 support

## [0.2.0] - 2026-04-01

### Production Readiness Release

This release focuses on hardening Mullama for production use as a drop-in Ollama replacement.

### Changed
- **Version Sync**: All crates and packages synchronized to 0.2.0
- **Version Derivation**: FFI, Python, Node.js, Go, and PHP versions now derived from `CARGO_PKG_VERSION` or native FFI calls to prevent drift
- **Unwrap Elimination**: Replaced ~30 production `unwrap()` calls in daemon code with proper error handling
  - Multimodal context access in `server.rs` now returns proper errors
  - Regex patterns in `ollama_template.rs` moved to `LazyLock` statics
  - JSON serialization in `anthropic.rs` uses `unwrap_or_else` fallbacks
  - HTTP response builders use explicit `expect` with static messages
- **CI**: Clippy now runs with `--features full` to catch more warnings
- **Cargo.lock**: Added to `include` list for binary crate reproducibility

### Added
- **Tracing/Logging**: Integrated `tracing` crate with `tower-http::TraceLayer`
  - Use `MULLAMA_LOG=debug` or `RUST_LOG=mullama=debug` to control log levels
  - All daemon `eprintln!` calls replaced with structured `tracing` macros
- **Public API Exports**: Enabled previously commented-out advanced modules:
  - `LoRAAdapter`, `LoRAManager` — LoRA adapter management
  - `Grammar`, `GrammarRule` — Grammar-constrained generation
  - `ControlVector`, `ControlVectorManager` — Steering vector support
  - `SpeculativeDecoder`, `SpeculativeConfig` — Speculative decoding
  - `QuantizationEngine`, `QuantizationParams` — Model quantization
  - `GpuManager`, `GpuDevice`, `AllocationStrategy` — GPU management
- **FFI Layer**: New metadata iteration functions:
  - `mullama_model_metadata_count()`
  - `mullama_model_metadata_key()`
  - `mullama_model_metadata_value()`
  - `mullama_apply_chat_template()` convenience alias
- **Python Bindings**: `generate_stream()` now returns a `TokenIterator` with `__iter__`/`__next__` protocol instead of a flat list
- **Node.js Bindings**: Added `generate_stream_full()` returning `{ pieces, text }` object
- **Go Bindings**: Added `ApplyChatTemplate()`, `Metadata()`, `GenerateStreamTokens()`, and version from native FFI
- **PHP Bindings**: Added `Model::chatTemplate()`, `Model::metadata()`, improved `Context::generateStream()`, version from FFI
- **Ollama API**: Full Ollama-compatible REST API endpoints:
  - `POST /api/generate` — Text generation
  - `POST /api/chat` — Chat completion
  - `GET /api/tags` — List local models
  - `POST /api/show` — Show model info
  - `POST /api/copy` — Copy model
  - `DELETE /api/delete` — Delete model
  - `POST /api/embeddings` — Generate embeddings
  - `GET /api/ps` — List running models
  - `GET /api/version` — Version info
- **Docker Support**: `Dockerfile`, `Dockerfile.cuda`, `docker-compose.yml`, `.dockerignore`
- **TLS Support**: `--tls-cert` and `--tls-key` CLI flags, `tls` feature flag with `axum-server`
- **Version Bump Script**: `scripts/bump-version.sh` for atomic version updates

### Fixed
- `registry.rs`: Replaced `unwrap()` after `strip_prefix` with `if let Some`
- `ollama.rs`: Replaced `unwrap()` after `split_once` with `if let Some`
- `hf.rs`: `HfDownloader::default()` no longer panics on initialization failure

## [0.1.1] - Previous Release

Initial public release with core LLM inference capabilities.
