//! Where mullama keeps its files.
//!
//! By default mullama uses the usual per-user locations (`~/.mullama`,
//! the platform cache dir, `/tmp` for the daemon's log and pid). Setting
//! `MULLAMA_HOME` (or `mullama serve --data-dir <dir>`, which sets it) puts
//! everything mullama writes under that one directory instead, so an
//! embedding application can run its own private instance:
//!
//! | what                         | default                       | with `MULLAMA_HOME=<h>` |
//! |------------------------------|-------------------------------|-------------------------|
//! | sessions/stats database      | `~/.mullama/db`               | `<h>/db`                |
//! | durable KV cache store       | `~/.mullama/kv-cas`           | `<h>/kv-cas`            |
//! | downloaded models            | `<cache>/mullama/models`      | `<h>/models`            |
//! | Ollama-registry model cache  | `<cache>/mullama/ollama`      | `<h>/ollama`            |
//! | daemon restart config        | `<cache>/mullama`             | `<h>`                   |
//! | daemon log / pid             | `/tmp/mullamad.{log,pid}`     | `<h>/mullamad.{log,pid}`|
//! | model registry override      | `<config>/mullama/models.toml`| `<h>/models.toml`       |
//!
//! `MULLAMA_CACHE_DIR` still takes precedence for the model caches.

use std::path::PathBuf;

/// Environment variable naming mullama's data directory.
pub const HOME_ENV: &str = "MULLAMA_HOME";

/// The data directory from `MULLAMA_HOME`, when set to a non-empty value.
pub fn home_override() -> Option<PathBuf> {
    std::env::var_os(HOME_ENV)
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
}

/// Directory for mullama's own state (`~/.mullama` unless overridden).
pub fn data_dir() -> PathBuf {
    home_override().unwrap_or_else(|| {
        dirs::home_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join(".mullama")
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn home_override_moves_data_dir() {
        let dir = std::env::temp_dir().join("mullama-home-test");
        std::env::set_var(HOME_ENV, &dir);
        assert_eq!(home_override(), Some(dir.clone()));
        assert_eq!(data_dir(), dir);
        std::env::set_var(HOME_ENV, "");
        assert_eq!(home_override(), None);
        std::env::remove_var(HOME_ENV);
    }
}
