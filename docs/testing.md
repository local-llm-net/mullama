# How to help test mullama

You don't need to write code to help mullama. Running it on your own machine and telling us what happened is one of the most useful contributions there is: it shows where mullama works, where it breaks, and how fast it is on hardware we don't have.

## What to run

Install mullama with the [v0.5.1 release](https://github.com/local-llm-net/mullama/releases/tag/v0.5.1) archive for your platform, or the Install section of the [README](../README.md#install). Then:

1. `mullama --version`
2. `mullama run llama3.2:1b "What is the capital of France?" --stats` (prints token timing)
3. `mullama serve --model llama3.2:1b` and one request to `http://localhost:8080/v1/chat/completions`
4. Optional: the web UI at `http://localhost:8080/ui/`

Write down the tokens/s, peak memory and load time if they're shown, plus every step that didn't work as documented.

## How to report

- **Open a [Test report](https://github.com/local-llm-net/mullama/issues/new?template=test-report.yml)** issue. The form asks for OS, CPU, GPU, RAM, version, model, command, tokens/s, result and logs, and labels it `test-report`.
- Or comment on the **[community test matrix](https://github.com/local-llm-net/mullama/issues/57)** with the same details; it tracks which platforms have been tested.
- If something is clearly a bug (a crash, wrong output, an error message), a bug report with the logs is even better.

Reports that say "it works" are as valuable as failures.

## What we're especially looking for

- Operating systems and CPU architectures that CI doesn't cover (Windows, macOS, ARM64)
- GPU runs (CUDA, Metal, Vulkan, ROCm) next to a CPU-only run on the same machine
- Low-memory machines (8 GB RAM or less)
- Popular models and quantizations not mentioned in the README
- Install friction on a clean machine

Issues labelled [`testing`](https://github.com/local-llm-net/mullama/labels/testing) list specific things to try, and some of them are about writing tests if you'd rather code.
