use std::collections::HashMap;
use std::ffi::CString;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};

/// The parts of the environment hometop reads, so tests can supply their own.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Env {
    pub home: PathBuf,
    pub path: String,
    pub cache_home: PathBuf,
    pub data_home: PathBuf,
    pub vars: HashMap<String, String>,
}

pub fn current_env() -> Env {
    env_from(
        std::env::home_dir().unwrap_or_default(),
        std::env::vars_os()
            .map(|(key, value)| {
                (
                    key.to_string_lossy().into_owned(),
                    value.to_string_lossy().into_owned(),
                )
            })
            .collect(),
    )
}

fn env_from(home: PathBuf, vars: HashMap<String, String>) -> Env {
    let dir = |key: &str| {
        vars.get(key)
            .filter(|value| !value.is_empty())
            .map(PathBuf::from)
    };
    Env {
        path: vars.get("PATH").cloned().unwrap_or_default(),
        cache_home: dir("XDG_CACHE_HOME").unwrap_or_else(|| home.join(".cache")),
        data_home: dir("XDG_DATA_HOME").unwrap_or_else(|| home.join(".local").join("share")),
        home,
        vars,
    }
}

pub fn cache_dir(env: &Env) -> PathBuf {
    env.cache_home.join("hometop")
}

fn is_executable_file(path: &Path) -> bool {
    if !std::fs::metadata(path).is_ok_and(|metadata| metadata.is_file()) {
        return false;
    }
    let Ok(path) = CString::new(path.as_os_str().as_bytes()) else {
        return false;
    };
    // SAFETY: `path` is a valid NUL-terminated string for the duration of the call.
    unsafe { libc::access(path.as_ptr(), libc::X_OK) == 0 }
}

/// The first executable `command` on `PATH`, like a shell would run.
pub fn which(env: &Env, command: &str) -> Option<PathBuf> {
    which_on(&env.path, command)
}

/// The first executable `command` in the `:`-separated directories of `search`.
pub fn which_on(search: &str, command: &str) -> Option<PathBuf> {
    search
        .split(':')
        .filter(|dir| !dir.is_empty())
        .map(|dir| Path::new(dir).join(command))
        .find(|candidate| is_executable_file(candidate))
}

pub fn exists(path: &Path) -> bool {
    std::fs::metadata(path).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    fn env_with_path(path: &str) -> Env {
        Env {
            home: PathBuf::from("/h"),
            path: path.to_string(),
            cache_home: PathBuf::from("/h/.cache"),
            data_home: PathBuf::from("/h/.local/share"),
            vars: HashMap::new(),
        }
    }

    #[test]
    fn which_finds_an_executable_on_the_path() {
        let dir = crate::core::test_dir("which");
        std::fs::write(dir.join("tool"), "#!/bin/sh\n").expect("write tool");
        std::fs::set_permissions(dir.join("tool"), std::fs::Permissions::from_mode(0o755))
            .expect("chmod tool");
        std::fs::write(dir.join("plain"), "data").expect("write plain");
        std::fs::set_permissions(dir.join("plain"), std::fs::Permissions::from_mode(0o644))
            .expect("chmod plain");
        std::fs::create_dir(dir.join("folder")).expect("mkdir");
        let env = env_with_path(&format!("/nonexistent::{}", dir.display()));
        assert_eq!(which(&env, "tool"), Some(dir.join("tool")));
        assert_eq!(which(&env, "plain"), None);
        assert_eq!(which(&env, "missing"), None);
        assert_eq!(which(&env, "folder"), None);
        assert!(exists(&dir.join("plain")));
        assert!(!exists(&dir.join("missing")));
    }

    #[test]
    fn cache_dir_lives_under_the_cache_home() {
        assert_eq!(
            cache_dir(&env_with_path("")),
            PathBuf::from("/h/.cache/hometop")
        );
    }

    #[test]
    fn empty_xdg_homes_fall_back_to_home() {
        let vars = HashMap::from([
            ("XDG_CACHE_HOME".to_string(), String::new()),
            ("XDG_DATA_HOME".to_string(), "/d".to_string()),
        ]);
        let env = env_from(PathBuf::from("/h"), vars);
        assert_eq!(env.cache_home, PathBuf::from("/h/.cache"));
        assert_eq!(env.data_home, PathBuf::from("/d"));
        assert_eq!(env.path, "");
    }
}
