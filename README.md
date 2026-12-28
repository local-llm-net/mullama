# Mullama — local LLM inference in Rust, with native bindings for Python, Node.js, Go, PHP, and C

[![Crates.io](https://img.shields.io/crates/v/mullama)](https://crates.io/crates/mullama)
[![CI](https://img.shields.io/github/actions/workflow/status/local-llm-net/mullama/ci.yml?branch=main&label=CI)](https://github.com/local-llm-net/mullama/actions)
[![Documentation](https://img.shields.io/badge/docs-on%20GitHub-blue)](https://github.com/local-llm-net/mullama/tree/main/documentation/docs)
[![License](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)

**[Docs](https://github.com/local-llm-net/mullama/tree/main/documentation/docs)** · **[Releases](https://github.com/local-llm-net/mullama/releases/latest)** · **[Benchmarks vs Ollama](https://github.com/local-llm-net/mullama/blob/main/bench/README.md)** · [local-llm.net](https://www.local-llm.net) (project site and hosted docs coming soon)

![Mullama's built-in web UI chat view: a locally loaded Qwen2.5 0.5B model answering a request for three tips on writing clear commit messages](docs/images/web-ui-chat.png)

## What is Mullama?

Mullama is a local LLM runtime built on `llama.cpp` that runs GGUF models — Llama 3.2, Qwen 2.5, DeepSeek R1, Mistral, Phi 3, Gemma 2, LLaVA, and any other GGUF file from Hugging Face — directly inside your application. It exposes the same CLI as Ollama (`mullama run`, `pull`, `serve`, `chat`) plus native bindings for **Rust, Python, Node.js, Go, PHP, and C/C++**, so you can either run it as a server with OpenAI- and Anthropic-compatible HTTP APIs, or embed the inference engine in-process with zero HTTP overhead.

If you want to run a local LLM in your stack without an Ollama daemon, without spawning a Python subprocess from your Node app, and without writing your own FFI to `llama.cpp` — Mullama is the single dependency that covers all of it.

**Same engine speed as Ollama on the same GGUF file.** Qwen2.5-0.5B-Instruct (Q4_K_M), release build, `flash_attn=false`, Intel i9-12950HX laptop CPU, decode-only engine tok/s, interleaved 8-run medians:

| | mullama | Ollama |
|---|---|---|
| tok/s | ~74.6 | ~76.0 |

That is ~1.02x, within thermal noise (both span 67–80 tok/s run to run on this CPU). Both engines run llama.cpp. Method, history and caveats: [bench/README.md](https://github.com/local-llm-net/mullama/blob/main/bench/README.md) (Performance section).

## Install

```bash
# Linux / macOS: installs the latest release binary to ~/.local/bin
curl -fsSL https://raw.githubusercontent.com/local-llm-net/mullama/main/scripts/install.sh | sh

# Windows (PowerShell)
iwr -useb https://raw.githubusercontent.com/local-llm-net/mullama/main/scripts/install.ps1 | iex

# macOS / Linux with Homebrew: see packaging/homebrew/ (a tap is not published yet)

# Docker (serves on port 8080). The ghcr.io/local-llm-net/mullama image is not public yet (#19),
# so build it from a `git clone --recursive` of this repository (Dockerfile.cuda for NVIDIA GPUs):
docker build -t mullama . && docker run -p 8080:8080 mullama
```

Pre-built binaries for Linux, macOS and Windows (CPU, Vulkan and CUDA builds) and the C/FFI
library are attached to every [GitHub release](https://github.com/local-llm-net/mullama/releases/latest).

**Windows:** The installer selects the Vulkan build (also CPU capable) when the
Windows Vulkan loader is present, otherwise the CPU build. Set `$env:MULLAMA_BACKEND`
to `cpu` or `vulkan` before installing to pin a build. For CUDA, use the matching
release archive.

See [WinGet, Scoop and Chocolatey](packaging/windows/README.md) for portable
packages, registry availability and upgrade instructions.

**Updating on Windows:** Run `mullama daemon stop`, close other
Mullama processes, then rerun the PowerShell installer above. Use the same
`MULLAMA_INSTALL_DIR` if you customized it. The installer checks the archive's
SHA-256 and the new executable's version before replacing `mullama.exe`. It leaves
models and settings in place. Repeat any backend override when updating.

Run `mullama hardware` to see available RAM, CPU threads and compatible GPUs.
On Windows the daemon defaults to `--gpu-layers auto` and one context per model.
At load time it estimates how many layers fit using the model weights, context
length, KV cache and free device memory. It prefers a discrete GPU and retries
on CPU if automatic GPU loading fails. `--gpu-layers 0` forces CPU, `-1` requests
all layers. Use `mullama serve --threads N --context-pool-size N` to override
the desktop defaults. Restart the daemon and reload models to apply changes.

**As a library:**

```bash
cargo add mullama --git https://github.com/local-llm-net/mullama   # Rust (crates.io still has the older 0.3.0)
```

The Python, Node.js, Go and PHP bindings currently build from source — PyPI, npm and Packagist
packages are not published yet. Each binding's README has the build steps:
[Python](./bindings/python/README.md) · [Node.js](./bindings/node/README.md) ·
[Go](./bindings/go/README.md) · [PHP](./bindings/php/README.md) · [C/C++ (FFI)](./bindings/ffi/README.md).

## Quick start (CLI)

```bash
# Run a model — daemon auto-starts in the background
mullama run llama3.2:1b "What is the capital of France?"

# Interactive chat in the terminal (TUI)
mullama chat

# Start the server on http://localhost:8080 — OpenAI, Anthropic and Ollama-style APIs, web UI at /ui
mullama serve --model llama3.2:1b
```

Coming from Ollama? The same verbs work — `run`, `pull`, `serve`, `list`, `ps`, `create`, `show`, `rm`, `cp` — and so do your Modelfiles. Mullama listens on port 8080 by default; run `mullama serve --port 11434` if your clients expect Ollama's port.

![Terminal session: mullama --version, mullama run answering a prompt with --stats token timing, and mullama ps listing two loaded Qwen2.5 0.5B models on CPU](docs/images/cli.png)

![curl calls to the OpenAI-compatible /v1/chat/completions and Anthropic-compatible /v1/messages endpoints of a running mullama server, with jq-formatted JSON replies](docs/images/api.png)

## Agent Client Protocol (ACP)

An [ACP](https://agentclientprotocol.com/) client can launch `mullama acp` to
chat with a local model. Start `mullama serve --model llama3.2:1b` first, or
use an already running server with a model loaded. For example, add this to
Zed's settings and select **Mullama** in the agent panel:

```json
{
  "agent_servers": {
    "Mullama": {
      "type": "custom",
      "command": "mullama",
      "args": ["acp"]
    }
  }
}
```

Use `["acp", "--model", "my-alias", "--port", "8081"]` to select a loaded
alias or a different local port. The default is the server's default model
on `127.0.0.1:8080`. For a protected server, pass `MULLAMA_API_KEY` in the
agent process environment. ACP uses stdin/stdout and opens no listening port.

This chat-only agent streams responses and accepts cancellation. Each session
keeps completed turns in memory until the agent exits. It accepts text and
embedded text resources, passes resource links as URIs, and never opens linked
files, executes commands or starts MCP servers. Start a new session when the
conversation fills the model's context window.

## Web UI

`mullama serve` also serves a web UI at `http://localhost:8080/ui/` — a dashboard, model management (load, unload, pull), a chat interface and an API playground.

![Mullama web UI models page: one downloaded and active model plus a grid of one-click starter models such as Llama 3.2, Phi-3 Mini and DeepSeek R1](docs/images/web-ui-models.png)

<sub>Screenshots: real output from the v0.5.1 Linux release binary running on CPU with Qwen2.5-0.5B-Instruct (Q4_K_M) — web UI served with `--port 4401`, terminal session with `--port 4411`. The chat view is shown at the top of this README.</sub>

## Remote access & mobile companion (beta)

You can use a mullama server from your phone (the mobile companion app) or any other device, over your LAN or over [Tailscale](https://tailscale.com):

```bash
mullama serve --lan --model llama3.2:1b                # same Wi-Fi / LAN, advertised via mDNS
mullama serve --tailscale --model llama3.2:1b          # your tailnet, encrypted by WireGuard
mullama serve --lan --tailscale --model llama3.2:1b    # both
```

Every request except `/health` needs a bearer token. mullama generates one on first use and keeps it in `~/.mullama/remote/token` (mode 0600), so paired devices keep working after a restart. Show it with `mullama remote token`, or rotate it with `--regenerate`. The startup banner prints the URLs and a pairing QR code (`localllm://pair?...`) to scan with the app. `mullama remote pair` shows the QR code again. `--tailscale-https` also fronts the server with HTTPS on its MagicDNS name via `tailscale serve`, and removes that mapping again on exit.

> **LAN access is plain HTTP.** Prompts, replies and the token are unencrypted on the network. Prefer `--tailscale` on networks you don't fully trust.

![mullama serve --lan --tailscale: the Remote access (beta) banner with LAN and Tailscale URLs, mDNS advertisement, token location, plain-HTTP warning and the pairing QR code](docs/images/remote-access.png)

<sub>Real output with Qwen2.5-0.5B-Instruct. The token is a throwaway that was rotated afterwards. The Tailscale name and IP are replaced with placeholders (`devbox.example-tailnet.ts.net`, `100.101.102.103`) in the text and the QR code. Details: [Remote access docs](https://github.com/local-llm-net/mullama/blob/main/documentation/docs/daemon/remote-access.md).</sub>

## Quick start (library)

Embed inference directly — no daemon, no HTTP, no separate process.

**Rust:**

```rust
use mullama::{Context, ContextParams, Model};
use std::sync::Arc;

let model = Arc::new(Model::load("llama3.2-1b.gguf")?);
let mut ctx = Context::new(model.clone(), ContextParams::default())?;
let tokens = model.tokenize("Hello, AI!", true, false)?;
let response = ctx.generate(&tokens, 256)?;
println!("{response}");
```

**Python:**

```python
from mullama import Model, Context
model = Model.load("llama3.2-1b.gguf", n_gpu_layers=32)
ctx = Context(model, n_ctx=4096)
print(ctx.generate("Hello, AI!"))
```

**Node.js:**

```javascript
const { JsModel: Model, JsContext: Context } = require("mullama");
const model = Model.load("llama3.2-1b.gguf", { nGpuLayers: 32 });
const ctx = new Context(model, { nCtx: 4096 });
console.log(ctx.generate("Hello, AI!"));
```

**Go:**

```go
import "github.com/local-llm-net/mullama"
model, _ := mullama.LoadModel("llama3.2-1b.gguf", &mullama.ModelParams{NGPULayers: 32})
ctx, _ := mullama.NewContext(model, &mullama.ContextParams{NCtx: 4096})
response, _ := ctx.Generate("Hello, AI!", 256, nil)
```

**PHP:**

```php
use Mullama\Model;
use Mullama\Context;
$model = Model::load("llama3.2-1b.gguf", ["nGpuLayers" => 32]);
$ctx = new Context($model, ["nCtx" => 4096]);
echo $ctx->generate("Hello, AI!");
```

See the binding-specific READMEs for full API docs: [Python](./bindings/python/README.md) · [Node.js](./bindings/node/README.md) · [Go](./bindings/go/README.md) · [PHP](./bindings/php/README.md) · [C/C++ (FFI)](./bindings/ffi/README.md).

## Supported models

Mullama runs any GGUF model from Hugging Face. The following are pre-configured aliases — type the short name and Mullama resolves it to the right HF repository and quantization:

- **Llama** — `llama3.2:1b`, `llama3.2:3b`, `llama3.1:8b`, `llama3.1:70b`, `llama3:8b`
- **Qwen 2.5** — `qwen2.5:0.5b` through `qwen2.5:72b`, plus `qwen2.5-coder:7b` / `:14b` / `:32b`
- **DeepSeek R1** (reasoning) — `deepseek-r1:1.5b`, `:7b`, `:14b`, `:32b`; plus `deepseek-coder:7b`, `:33b`
- **Mistral** — `mistral:7b`, `mixtral:8x7b`, `codestral:22b`
- **Phi** (Microsoft) — `phi3:mini`, `phi3:medium`, `phi3.5:mini`
- **Gemma** (Google) — `gemma2:2b`, `:9b`, `:27b`
- **Vision (multimodal)** — `llava:7b`, `:13b`, `llava-phi3`, `moondream:2b`
- **Embeddings** — `nomic-embed`, `bge:small`, `bge:large`
- **Code completion** — `starcoder2:3b`, `:7b`, `:15b`

Anything else in GGUF format works via `hf:owner/repo` (e.g. `hf:bartowski/Llama-3.2-1B-Instruct-GGUF`) or by giving a direct path to a `.gguf` file. The full registry lives in [`configs/models.toml`](./configs/models.toml).

## Why Mullama?

| | |
|:--|:--|
| **Native bindings for 6 languages** | Rust, Python, Node.js, Go, PHP, C/C++ — call models directly, no HTTP round-trips, no Python subprocess from your Node app |
| **Drop-in Ollama replacement** | Same CLI verbs, same Modelfile format, Ollama-style `/api/*` endpoints, can pull from the Ollama registry |
| **OpenAI + Anthropic API compatible** | Use your existing OpenAI SDK, LangChain, LlamaIndex, or Anthropic SDK against `localhost:8080` |
| **Embed in any app** | Run inference in-process — no separate daemon, no orchestration |
| **GPU acceleration** | CUDA, Metal (Apple Silicon), ROCm, Vulkan, OpenCL, SYCL (Intel Arc), plus RPC for distributed inference |
| **Multimodal** | Text, image (LLaVA, Moondream), and real-time audio capture with voice activity detection |
| **Built-in Web UI and TUI** | Dashboard, chat, model management and API playground in the browser; terminal chat with `mullama chat` |

## How Mullama compares

| | Mullama | Ollama | llama.cpp | llama-cpp-python | vLLM |
|---|:-:|:-:|:-:|:-:|:-:|
| GGUF models | ✓ | ✓ | ✓ | ✓ | experimental |
| In-process language bindings | **Rust, Python, Node.js, Go, PHP, C** | ✗ (HTTP API) | C/C++ | Python | Python |
| Ollama CLI verbs + Modelfiles | ✓ | ✓ | ✗ | ✗ | ✗ |
| OpenAI-compatible server | ✓ | ✓ | ✓ (`llama-server`) | ✓ (`llama_cpp.server`) | ✓ |
| Anthropic Messages API | ✓ | ✓ | ✓ (`llama-server`) | ✗ | ✓ |
| Built-in web UI | ✓ | ✗ (desktop app only) | ✓ (`llama-server`) | ✗ | ✗ |

[Full comparison](https://github.com/local-llm-net/mullama/blob/main/documentation/docs/comparison/vs-ollama.md) · [Migration guide from Ollama](https://github.com/local-llm-net/mullama/blob/main/documentation/docs/comparison/migration-from-ollama.md)

## What you can build

- **Chatbots and assistants** — streaming responses, multi-turn context, custom system prompts.
- **RAG pipelines** — built-in embeddings (BGE, Nomic), ColBERT-style late interaction, and grammar-constrained JSON output.
- **Voice pipelines** — real-time audio capture with voice activity detection and streaming LLM responses (bring your own speech-to-text).
- **Production API servers** — OpenAI-compatible endpoints with SSE streaming, API keys, rate and resource limits, memory-pressure-aware LRU eviction, Prometheus metrics at `/metrics`.
- **Edge deployments** — embed a quantized model directly in your app; no network dependency, no daemon.
- **Batch processing** — parallel inference across documents with work-stealing scheduling (`parallel` feature).
- **Local AI in Electron / Tauri / mobile** — link the static C ABI library directly into your desktop app.

## GPU acceleration

Set the environment variable for your hardware before building (details in [BUILDING.md](./BUILDING.md#gpu-backends)), or build the CUDA Docker image from `Dockerfile.cuda` (the pre-built `ghcr.io/local-llm-net/mullama:<version>-cuda` image is not public yet, see [#19](https://github.com/local-llm-net/mullama/issues/19)):

| Backend | Env var | Hardware |
|---|---|---|
| CUDA | `LLAMA_CUDA=1` | NVIDIA GPUs |
| Metal | `LLAMA_METAL=1` | Apple Silicon |
| ROCm | `LLAMA_HIPBLAS=1` | AMD Radeon |
| Vulkan | `LLAMA_VULKAN=1` | AMD / NVIDIA / Intel (cross-platform) |
| OpenCL | `LLAMA_CLBLAST=1` | Intel / AMD legacy |
| SYCL | `LLAMA_SYCL=1` | Intel Arc, Data Center GPUs |
| RPC | `LLAMA_RPC=1` | Distributed inference across machines |

## FAQ

### Is Mullama a drop-in replacement for Ollama?

Largely. The CLI verbs, the Modelfile format and the Ollama-style HTTP endpoints (`/api/generate`, `/api/chat`, `/api/tags`, `/api/embeddings`, ...) match, and models can be pulled from the Ollama registry. The one thing to change is the port: Mullama listens on 8080 by default, so start it with `mullama serve --port 11434` and client code pointed at `localhost:11434` works unchanged. Mullama also serves OpenAI- and Anthropic-compatible APIs and a web UI from the same port.

### How is Mullama different from `llama.cpp`?

Mullama uses `llama.cpp` as its inference engine — it's the same numerical kernel. What Mullama adds: a safe Rust API on top of the C library, six language bindings, an Ollama-compatible daemon and CLI, model registry resolution (short aliases, Hugging Face, Ollama registry), a Modelfile parser, the embedded web UI and TUI, a multimodal pipeline, streaming audio with VAD, and production features (resource limits, LRU eviction, persistent stats via sled, Prometheus metrics).

### Does Mullama require a GPU?

No. CPU inference works out of the box. GPU acceleration is optional and gated behind build-time environment variables — see the GPU acceleration table above. Apple Silicon Macs use Metal automatically.

### Can I use the OpenAI Python SDK / LangChain / LlamaIndex with Mullama?

Yes. Point any OpenAI-compatible client at `http://localhost:8080/v1`. LangChain's `ChatOpenAI`, LlamaIndex's `OpenAILike`, and the official `openai` SDK all work without modification.

### Does Mullama support function calling / tool use?

Yes for OpenAI-style `tools` in the chat completion API, for models whose Modelfile sets a `TOOLFORMAT`, and for grammar-constrained JSON output via the underlying `llama.cpp` grammar feature. See [function/tool calling](https://github.com/local-llm-net/mullama/blob/main/documentation/docs/daemon/openai-api.md#functiontool-calling).

### What's the license?

MIT. Pure permissive — use it in commercial products without restriction.

### Where do I report bugs or request features?

[GitHub Issues](https://github.com/local-llm-net/mullama/issues) for bugs and feature requests. [Discussions](https://github.com/local-llm-net/mullama/discussions) for usage questions.

## Documentation

Full documentation: **[documentation/docs](https://github.com/local-llm-net/mullama/tree/main/documentation/docs)** (Markdown sources; the hosted site at docs.local-llm.net is coming soon).

Topics: installation, library usage per language, daemon configuration, API reference (OpenAI, Anthropic, Ollama-compatible), Modelfile format, GPU configuration, multimodal pipeline, streaming audio, embeddings, RAG patterns, deployment recipes (Docker, Kubernetes, systemd, launchd).

## Building from source and contributing

```bash
git clone --recurse-submodules https://github.com/local-llm-net/mullama.git
cd mullama
cargo build --features daemon
cargo test --lib --features daemon
```

You need Rust, CMake, a C++ compiler and libclang. [BUILDING.md](./BUILDING.md) lists them per OS,
with setup scripts for macOS (`scripts/setup-dev-macos.sh`) and Windows
(`scripts/setup-dev-windows.ps1`), the build environment variables and troubleshooting.
See [CONTRIBUTING.md](./CONTRIBUTING.md) for guidelines.

## License

MIT — see [LICENSE](LICENSE).

## Which local-llm.net project should I use?

| If you want to... | Use |
|---|---|
| Run local models today: a production server and in-process bindings, backed by llama.cpp | [mullama](https://github.com/local-llm-net/mullama) |
| Run many model architectures in pure Rust | [unillm](https://github.com/local-llm-net/unillm) |
| Understand GPU serving, with every inference step an inspectable micro-op | [rullur](https://github.com/local-llm-net/rullur) |
| Run GGUF models from .NET | [llmdot](https://github.com/local-llm-net/llmdot) |
| Run models on-device in a Flutter / mobile app | [llamafu](https://github.com/local-llm-net/llamafu) |
| Use a desktop app to chat with local models and your documents | [clowd](https://github.com/local-llm-net/clowd) |
| Explore an experiment: LLM inference in a bare-metal unikernel | [cllm](https://github.com/local-llm-net/cllm) |
| Learn how LLMs work by building one | [zigllm](https://github.com/local-llm-net/zigllm) |

---

## Part of the local-llm.net stack

**[local-llm.net](https://www.local-llm.net)** builds open-source LLM inference for every language and every device — *LLM inference, everywhere.* This project is one of eight:

| Project | Language | What it does |
|---|---|---|
| mullama **(this project)** | Python · Node · Go · PHP · Rust · C | Local LLM runtime & server, drop-in Ollama alternative |
| [unillm](https://github.com/local-llm-net/unillm) | Rust | Modular pure-Rust inference runtime, 47 architectures implemented (LLaMA validated with real weights) |
| [llamafu](https://github.com/local-llm-net/llamafu) | Dart / Flutter | On-device inference for mobile apps |
| [llmdot](https://github.com/local-llm-net/llmdot) | C# / .NET | Local GGUF inference for the .NET ecosystem |
| [cllm](https://github.com/local-llm-net/cllm) | C | Bare-metal unikernel — boots and serves HTTP; linking inference in is in progress |
| [zigllm](https://github.com/local-llm-net/zigllm) | Zig | Learn LLMs by building one, from tensors to text |
| [clowd](https://github.com/local-llm-net/clowd) | Rust / Tauri | CPU-first desktop AI assistant with document RAG and MCP tools |
| [rullur](https://github.com/local-llm-net/rullur) | Rust | Transparent inference engine, every step an inspectable micro-op |

Related: [smid](https://github.com/skelf-labs/smid), from Skelf Labs, compiles a known LLM deployment into an immutable .smid bundle under an exact-quality contract.

🌐 [www.local-llm.net](https://www.local-llm.net) · 📚 docs.local-llm.net (coming soon) · 🐙 [github.com/local-llm-net](https://github.com/local-llm-net)
