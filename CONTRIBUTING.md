# Contributing to Mullama

Thank you for your interest in contributing to Mullama! We welcome contributions from the community and are excited to work with you to make Mullama the best Rust bindings for llama.cpp.

This file covers what is specific to Mullama. For claiming issues, the Contributors team, mentorship, design discussions and the code of conduct, see the [org-wide contributing guide](https://github.com/local-llm-net/.github/blob/main/CONTRIBUTING.md).

## 🚀 Quick Start

1. **Fork** the repository
2. **Clone** your fork: `git clone --recurse-submodules https://github.com/local-llm-net/mullama.git`
3. **Create** a feature branch: `git checkout -b feature/amazing-feature`
4. **Make** your changes
5. **Test** your changes: `cargo test`
6. **Commit** your changes: `git commit -m 'Add amazing feature'`
7. **Push** to your branch: `git push origin feature/amazing-feature`
8. **Open** a Pull Request

## 📋 Development Setup

### Prerequisites

Rust (stable, 1.89+), CMake, a C++17 compiler, libclang and Git with submodules.
**[BUILDING.md](BUILDING.md)** has the exact requirements and versions for Linux, macOS and Windows,
setup scripts (`scripts/setup-dev-macos.sh`, `scripts/setup-dev-windows.ps1`), the build
environment variables and troubleshooting.

### Verified build and test commands (what CI runs)

On Debian/Ubuntu, these are the packages the Linux CI jobs need (BUILDING.md has macOS, Windows, Fedora and Arch):

```bash
sudo apt install build-essential cmake pkg-config git libclang-dev libssl-dev
# Only for --features full (multimodal, audio, format conversion):
sudo apt install libasound2-dev libpulse-dev libflac-dev libvorbis-dev libopus-dev \
  libpng-dev libjpeg-dev libtiff-dev libwebp-dev \
  ffmpeg libavcodec-dev libavformat-dev libavutil-dev libswscale-dev
```

Then, from a clone with submodules:

```bash
cargo fmt --all -- --check                  # Format job
cargo check --no-default-features           # Test job, step 1
cargo check --features "async,streaming"    # Test job, step 2
cargo build --features daemon               # macOS and Windows jobs: library plus the mullama CLI/daemon
cargo test --lib --features daemon          # macOS and Windows jobs: unit tests, no model or FFmpeg needed
cargo clippy --features full -- -D warnings # Clippy job (needs the FFmpeg/audio packages)
cargo test --features full                  # Test job, step 3 (needs the FFmpeg/audio packages)
```

The first five were run on a fresh clone while writing this guide. A shallow submodule fetch took about a minute. The first `cargo check` builds llama.cpp with CMake, which took about 3.5 minutes on a 24-core machine. Each later feature set took 2 to 3 minutes, and `cargo test --lib --features daemon` ran 237 tests in under 10 seconds once built. Plan on 30 to 45 minutes from a clean machine, and on 10 GB of disk. The two `--features full` commands need the FFmpeg and audio packages, and weren't run locally (CI runs them on every PR).

No GPU and no model file are needed for any of these. GPU builds (`LLAMA_CUDA=1`, `LLAMA_METAL=1`, Vulkan) and tests that read a model from `MULLAMA_TEST_MODEL` are not run in CI, so if you change GPU or model-loading code, say in your PR which hardware and model you tested on.

### Development Dependencies

```bash
# Install development tools
rustup component add clippy rustfmt
cargo install cargo-watch
cargo install cargo-tarpaulin

# For documentation
cargo install mdbook
```

### Building

```bash
# Clone with submodules
git clone --recurse-submodules https://github.com/local-llm-net/mullama.git
cd mullama

# Build the library and the `mullama` CLI/daemon
cargo build --features daemon

# Run the unit tests (no model needed)
cargo test --lib --features daemon

# Run tests with coverage
cargo tarpaulin --out html
```

### Development Workflow

```bash
# Watch for changes and run tests
cargo watch -x test

# Run specific test suites
cargo test --test unit_tests
cargo test --test integration_tests
cargo test --test sampling_tests

# Check formatting
cargo fmt --check

# Run linter
cargo clippy -- -D warnings

# Build documentation
cargo doc --open
```

## 🗺️ Code Map

`src/` has more than 30 modules. These are the ones most changes touch:

| Path | What lives there | Start here if you want to... |
|---|---|---|
| `src/sys.rs`, `build.rs`, `shim/`, `llama.cpp/` | FFI bindings, the llama.cpp build (CPU/GPU variants), C/C++ shims, and the llama.cpp submodule | change how llama.cpp is built or called (keep `unsafe` code here) |
| `src/model.rs`, `src/context.rs`, `src/batch.rs`, `src/token.rs`, `src/vocab.rs` | Core API: load a GGUF, create a context, decode batches, tokenize | change the core library API |
| `src/builder/`, `src/config.rs`, `src/presets.rs` | Builder patterns for model, context and sampler, and configuration | add an option to the library |
| `src/sampling.rs`, `src/grammar.rs`, `src/structured_output.rs` | Sampling chains, GBNF grammars, JSON-schema output | change how tokens are picked or constrained |
| `src/chat_template.rs`, `src/embedding.rs`, `src/session.rs` | Chat templates, embeddings, session save/restore | work on chat formatting or embeddings |
| `src/multimodal/`, `src/format_conversion/`, `src/streaming_audio.rs` | Vision and audio input (mtmd), FFmpeg-based conversion, live audio | work on multimodal features (`--features full`) |
| `src/modelfile/` | Ollama-style Modelfile parser and serializer | work on Modelfiles (#73) |
| `src/bin/mullama/` | The `mullama` CLI: clap definitions in `args.rs`, subcommands in `*_cmds.rs` | change or test the command line (#29) |
| `src/daemon/server/`, `src/daemon/registry.rs`, `src/daemon/ollama/` | The daemon's batching, generation and request handlers; model-name resolution; pulling from the Ollama registry | change how the server runs or fetches models |
| `src/daemon/openai/` | OpenAI-compatible `/v1/*` endpoints and their request types (`types.rs`) | fix OpenAI API compatibility (#58) |
| `src/daemon/ollama_api.rs`, `src/daemon/anthropic.rs` | Ollama-compatible `/api/*` endpoints and the Anthropic `/v1/messages` endpoint | fix Ollama or Anthropic compatibility (#46) |
| `src/daemon/tui/`, `ui/` | Terminal chat UI, and the React web UI embedded with `--features embedded-ui` | work on a user interface |
| `bindings/` | C ABI (`bindings/ffi`), and Python, Node, Go and PHP bindings built on it | work on a language binding |
| `tests/`, `examples/`, `bench/` | Integration tests, runnable examples, the Ollama comparison benchmark | add a test or example, or measure performance |
| `docs/` | Feature status, API reference, daemon, Ollama compatibility, architecture review | read the design before changing it |

## 🌱 Your First Change

These are open, unclaimed code tasks that build and test without a GPU or a model. Comment on the issue to claim it first.

- **#73 Property and fuzz tests for the Modelfile parser.** Start at `parse_str` in `src/modelfile/parser.rs` and `Modelfile::to_string` in `src/modelfile/types.rs`, and run `cargo test --lib --features daemon modelfile`.
- **#46 Unit tests for Anthropic message conversion.** Start at `convert_messages` and `apply_default_system_prompt` in `src/daemon/anthropic.rs`, which have no tests yet.
- **#58 `/v1/chat/completions`: honour `max_completion_tokens`, accept a string `stop`, and drop the 512-token default.** The change is limited to the request types and one conversion in `src/daemon/openai/types.rs`.
- **#29 Parsing tests for the `mullama` CLI.** Add a `#[cfg(test)] mod tests` to `src/bin/mullama/args.rs` using `Cli::try_parse_from` and `CommandFactory::command().debug_assert()`.

The [roadmap board](https://github.com/orgs/local-llm-net/projects/1) has the rest.

## 🎯 Areas for Contribution

### High Priority

- **🧪 Test Coverage**: Add more test cases, especially edge cases
- **📚 Documentation**: Improve guides, examples, and API docs
- **⚡ Performance**: Optimize critical paths and memory usage
- **🔧 GPU Support**: Enhance CUDA, Metal, and ROCm integration
- **🐛 Bug Fixes**: Address issues and improve stability

### Medium Priority

- **✨ New Features**: Implement additional llama.cpp functionality
- **📦 Examples**: Create more real-world usage examples
- **🛠️ Developer Tools**: Improve build system and debugging tools
- **📊 Benchmarks**: Add comprehensive performance tests

### Lower Priority

- **🎨 API Ergonomics**: Improve the developer experience
- **📱 Platform Support**: Enhance compatibility across platforms
- **🔍 Profiling**: Add detailed performance profiling tools

## 📝 Contribution Guidelines

### Code Style

We follow standard Rust conventions:

```bash
# Format code
cargo fmt

# Check with clippy
cargo clippy -- -D warnings
```

**Key principles:**
- Use `snake_case` for functions and variables
- Use `PascalCase` for types and traits
- Prefer explicit types in public APIs
- Add comprehensive documentation to public items
- Follow the existing error handling patterns

### Documentation

All public APIs must be documented:

```rust
/// Brief description of the function.
///
/// Longer description explaining the behavior, parameters,
/// and return values in detail.
///
/// # Arguments
///
/// * `param1` - Description of parameter 1
/// * `param2` - Description of parameter 2
///
/// # Returns
///
/// Description of what the function returns.
///
/// # Errors
///
/// Description of when and what errors can occur.
///
/// # Examples
///
/// ```rust
/// use mullama::Model;
///
/// let model = Model::from_file("path/to/model.gguf")?;
/// ```
pub fn example_function(param1: &str, param2: i32) -> Result<String, MullamaError> {
    // Implementation
}
```

### Testing

All contributions should include appropriate tests:

#### Unit Tests
```rust
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_basic_functionality() {
        // Test implementation
        assert_eq!(expected, actual);
    }

    #[test]
    fn test_error_conditions() {
        let result = function_that_should_fail();
        assert!(result.is_err());
    }
}
```

#### Integration Tests
Place integration tests in the `tests/` directory:

```rust
// tests/my_feature_tests.rs
use mullama::*;

#[test]
fn test_feature_integration() {
    // Test with actual models/contexts
}
```

### Error Handling

Use the existing error types consistently:

```rust
use mullama::MullamaError;

pub fn my_function() -> Result<T, MullamaError> {
    match some_operation() {
        Ok(value) => Ok(value),
        Err(_) => Err(MullamaError::OperationFailed("Descriptive message".to_string())),
    }
}
```

### Performance

- Profile performance-critical code
- Use `cargo bench` for benchmarks
- Avoid unnecessary allocations
- Consider memory usage impact
- Test with large models when relevant

## 🧪 Testing

### Running Tests

```bash
# Run all tests
cargo test

# Run specific test files
cargo test --test unit_tests
cargo test --test integration_tests
cargo test --test sampling_tests
cargo test --test error_tests
cargo test --test benchmark_tests

# Run tests with output
cargo test -- --nocapture

# Run tests matching a pattern
cargo test tokenize

# Run with coverage
cargo tarpaulin --out html
```

### Test Categories

1. **Unit Tests** (`src/lib.rs`, `src/*/mod.rs`)
   - Test individual functions and modules
   - Mock external dependencies
   - Fast execution

2. **Integration Tests** (`tests/integration_tests.rs`)
   - Test component interactions
   - Use real llama.cpp functionality
   - May require model files

3. **Performance Tests** (`tests/benchmark_tests.rs`)
   - Benchmark critical operations
   - Regression testing
   - Memory usage validation

4. **Error Tests** (`tests/error_tests.rs`)
   - Test error conditions
   - Edge cases and boundary conditions
   - Resource exhaustion scenarios

### Test Requirements

- **Fast**: Unit tests should run quickly
- **Reliable**: Tests should be deterministic
- **Isolated**: Tests shouldn't depend on external resources
- **Comprehensive**: Cover both success and error paths

## 📚 Documentation Standards

### Code Documentation

- **Public APIs**: Must have comprehensive rustdoc
- **Examples**: Include practical usage examples
- **Error Cases**: Document when and why errors occur
- **Performance**: Note performance characteristics

### Guide Documentation

- **Clear Structure**: Use consistent headings and formatting
- **Practical Examples**: Show real-world usage
- **Progressive Complexity**: Start simple, build up
- **Cross-references**: Link to related concepts

### Example Code

All examples should:
- Be runnable (when possible)
- Include error handling
- Show best practices
- Be well-commented

## 🔄 Pull Request Process

### Before Submitting

1. **Run Tests**: `cargo test`
2. **Check Formatting**: `cargo fmt --check`
3. **Run Linter**: `cargo clippy -- -D warnings`
4. **Update Documentation**: Add/update relevant docs
5. **Add Tests**: Include appropriate test coverage

### PR Description Template

```markdown
## Description
Brief description of what this PR does.

## Changes
- List of specific changes made
- Breaking changes (if any)
- New features added

## Testing
- How the changes were tested
- New tests added
- Performance impact (if any)

## Documentation
- Documentation updates made
- Examples added/updated

## Checklist
- [ ] Tests pass locally
- [ ] Code follows style guidelines
- [ ] Self-review completed
- [ ] Documentation updated
- [ ] No breaking changes (or documented)
```

### Review Process

1. **Automated Checks**: CI must pass
2. **Code Review**: At least one maintainer review
3. **Testing**: Comprehensive test coverage
4. **Documentation**: Appropriate documentation updates

## 🏷️ Releasing

1. Move the `## [Unreleased]` entries in [CHANGELOG.md](CHANGELOG.md) under a new `## [X.Y.Z] - YYYY-MM-DD` heading, and bump the version in every file the Release workflow's `prepare` job checks (`Cargo.toml`, the binding manifests, `pyproject.toml`, `package.json`).
2. Tag the release commit `vX.Y.Z` and push the tag (`git tag vX.Y.Z && git push origin vX.Y.Z`).
3. The Release workflow builds everything, publishes to crates.io, PyPI, npm and GHCR, and creates the GitHub Release with that changelog section as its notes. If the section is missing, `prepare` fails and nothing is built or published.

## 🏗️ Architecture Guidelines

### Module Organization

See the Code Map section above. Public API exports are in `src/lib.rs` and error types in `src/error.rs`.

### FFI Guidelines

- Keep unsafe code isolated in `sys.rs`
- Validate all inputs from C
- Handle null pointers gracefully
- Use proper error propagation
- Document safety requirements

### Memory Management

- Use RAII patterns consistently
- Implement proper Drop traits
- Avoid memory leaks
- Handle resource cleanup on errors
- Document lifetime requirements

## Security

Please don't report security vulnerabilities in a public issue. Use this repository's **Security** tab and choose **Report a vulnerability**, so the report stays private until a fix is ready. [SECURITY.md](./SECURITY.md) covers scope and response times.

## 🐛 Bug Reports

When reporting bugs, please include:

1. **Environment**: OS, Rust version, hardware
2. **Steps to Reproduce**: Minimal example
3. **Expected Behavior**: What should happen
4. **Actual Behavior**: What actually happens
5. **Logs/Errors**: Full error messages
6. **Model Information**: Model type, size, format

### Bug Report Template

```markdown
**Environment**
- OS: [e.g., Ubuntu 22.04, macOS 13.0, Windows 11]
- Rust version: [e.g., 1.70.0]
- Mullama version: [e.g., 0.1.0]
- Hardware: [e.g., CPU, GPU model]

**Description**
A clear description of the bug.

**Steps to Reproduce**
1. Load model X
2. Call function Y with parameters Z
3. Observe error

**Expected Behavior**
What you expected to happen.

**Actual Behavior**
What actually happened.

**Error Messages**
```
Full error output here
```

**Additional Context**
Any other relevant information.
```

## 🚀 Feature Requests

For new features, please:

1. **Check Existing Issues**: Avoid duplicates
2. **Describe Use Case**: Why is this needed?
3. **Propose API**: What should the interface look like?
4. **Consider Impact**: Performance, compatibility, complexity
5. **Implementation Ideas**: How might it work?

## 📞 Getting Help

- **💬 Discussions**: [GitHub Discussions](https://github.com/local-llm-net/mullama/discussions)
- **🐛 Issues**: [GitHub Issues](https://github.com/local-llm-net/mullama/issues)
- **📚 Documentation**: [docs.local-llm.net/mullama](https://docs.local-llm.net/mullama)
- **📧 Email**: contact@local-llm.net

## 🎉 Recognition

Contributors will be:
- Mentioned in release notes for significant contributions
- Invited to join the organisation's Contributors team after four merged pull requests (see the [org-wide guide](https://github.com/local-llm-net/.github/blob/main/CONTRIBUTING.md#becoming-a-member))

## 📄 License

By contributing to Mullama, you agree that your contributions will be licensed under the MIT License.

---

Thank you for contributing to Mullama! Together, we're building the best Rust bindings for llama.cpp. 🦙❤️