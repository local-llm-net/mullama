//! Bearer token for remote access: generation, persistence and comparison.
//!
//! The token is 32 bytes from the OS CSPRNG, encoded as base64url without
//! padding (43 characters). It is persisted so a phone paired once keeps
//! working across daemon restarts, in a file only the owner can read.

use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use base64::Engine;
use rand::RngCore;

/// Number of random bytes in a generated token.
pub const TOKEN_BYTES: usize = 32;

/// Shortest token mullama will accept from `--api-key` / `MULLAMA_API_KEY`
/// for remote access without a warning.
pub const MIN_RECOMMENDED_TOKEN_LEN: usize = 32;

/// Generate a fresh token: 32 CSPRNG bytes, base64url, no padding.
pub fn generate_token() -> String {
    let mut bytes = [0u8; TOKEN_BYTES];
    rand::rngs::OsRng.fill_bytes(&mut bytes);
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes)
}

/// Compare two secrets without short-circuiting on the first differing byte.
///
/// The running time depends only on the longer input's length, never on
/// where the inputs differ, and inputs of different lengths never compare
/// equal (no truncation of the length difference).
pub fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    let mut diff = a.len() ^ b.len();
    for i in 0..a.len().max(b.len()) {
        let x = a.get(i).copied().unwrap_or(0);
        let y = b.get(i).copied().unwrap_or(0);
        diff |= usize::from(x ^ y);
    }
    diff == 0
}

/// Directory holding remote-access state (`<data dir>/remote`).
pub fn remote_dir() -> PathBuf {
    crate::paths::data_dir().join("remote")
}

/// Where the persisted remote-access token lives (`<data dir>/remote/token`).
pub fn token_path() -> PathBuf {
    remote_dir().join("token")
}

/// Read a persisted token. `Ok(None)` when the file is missing or empty.
///
/// On Unix, a token file readable by group/others is tightened to 0600.
pub fn load_token(path: &Path) -> io::Result<Option<String>> {
    let content = match fs::read_to_string(path) {
        Ok(c) => c,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e),
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Ok(meta) = fs::metadata(path) {
            if meta.permissions().mode() & 0o077 != 0 {
                fs::set_permissions(path, fs::Permissions::from_mode(0o600))?;
            }
        }
    }
    let token = content.trim();
    Ok((!token.is_empty()).then(|| token.to_string()))
}

/// Write `contents` to `path` atomically, readable only by the owner.
///
/// Creates the parent directory (0700 on Unix) when needed.
pub fn write_private_file(path: &Path, contents: &[u8]) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        create_private_dir(dir)?;
    }
    let tmp = path.with_extension(format!("tmp.{}", std::process::id()));
    {
        let mut opts = fs::OpenOptions::new();
        opts.write(true).create(true).truncate(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        let mut file = opts.open(&tmp)?;
        file.write_all(contents)?;
        file.sync_all()?;
    }
    fs::rename(&tmp, path).map_err(|e| {
        let _ = fs::remove_file(&tmp);
        e
    })
}

fn create_private_dir(dir: &Path) -> io::Result<()> {
    if dir.as_os_str().is_empty() || dir.is_dir() {
        return Ok(());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(dir)
    }
    #[cfg(not(unix))]
    {
        fs::create_dir_all(dir)
    }
}

/// Persist `token` at `path` (0600 on Unix).
pub fn write_token(path: &Path, token: &str) -> io::Result<()> {
    write_private_file(path, format!("{}\n", token).as_bytes())
}

/// Load the persisted token, creating (and persisting) a new one if there is
/// none yet. Returns the token and whether it was just created.
pub fn load_or_create_token(path: &Path) -> io::Result<(String, bool)> {
    if let Some(token) = load_token(path)? {
        return Ok((token, false));
    }
    let token = generate_token();
    write_token(path, &token)?;
    Ok((token, true))
}

/// Replace the persisted token with a fresh one and return it.
pub fn regenerate_token(path: &Path) -> io::Result<String> {
    let token = generate_token();
    write_token(path, &token)?;
    Ok(token)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generated_token_is_32_bytes_base64url_unpadded() {
        let token = generate_token();
        assert_eq!(token.len(), 43);
        assert!(token
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_'));
        let raw = base64::engine::general_purpose::URL_SAFE_NO_PAD
            .decode(&token)
            .unwrap();
        assert_eq!(raw.len(), TOKEN_BYTES);
        assert_ne!(token, generate_token());
    }

    #[test]
    fn constant_time_eq_matches_only_identical_inputs() {
        assert!(constant_time_eq(b"secret", b"secret"));
        assert!(constant_time_eq(b"", b""));
        assert!(!constant_time_eq(b"secret", b"secreT"));
        assert!(!constant_time_eq(b"secret", b"secre"));
        assert!(!constant_time_eq(b"secre", b"secret"));
        assert!(!constant_time_eq(b"", b"secret"));
        // A length difference that is a multiple of 256 must not wrap to
        // "equal" when the shared prefix matches.
        let key = b"k".repeat(48);
        let mut longer = key.clone();
        longer.extend(std::iter::repeat(b'x').take(256));
        assert!(!constant_time_eq(&longer, &key));
        assert!(!constant_time_eq(&key, &longer));
    }

    #[test]
    fn token_persists_with_private_permissions() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("remote").join("token");
        assert_eq!(load_token(&path).unwrap(), None);

        let (first, created) = load_or_create_token(&path).unwrap();
        assert!(created);
        let (again, created) = load_or_create_token(&path).unwrap();
        assert!(!created);
        assert_eq!(first, again);

        let rotated = regenerate_token(&path).unwrap();
        assert_ne!(rotated, first);
        assert_eq!(
            load_token(&path).unwrap().as_deref(),
            Some(rotated.as_str())
        );

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(&path).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
            let dir_mode = fs::metadata(path.parent().unwrap())
                .unwrap()
                .permissions()
                .mode();
            assert_eq!(dir_mode & 0o777, 0o700);

            fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();
            load_token(&path).unwrap();
            let mode = fs::metadata(&path).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }
    }

    #[test]
    fn empty_token_file_counts_as_missing() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("token");
        fs::write(&path, "  \n").unwrap();
        assert_eq!(load_token(&path).unwrap(), None);
    }
}
