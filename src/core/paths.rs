use std::collections::HashMap;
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

pub fn env_from(home: PathBuf, vars: HashMap<String, String>) -> Env {
    let dir = |key: &str| {
        vars.get(key)
            .filter(|value| !value.is_empty())
            .map(PathBuf::from)
    };
    Env {
        path: env_var(&vars, "PATH").unwrap_or_default().to_string(),
        cache_home: dir("XDG_CACHE_HOME").unwrap_or_else(|| home.join(".cache")),
        data_home: dir("XDG_DATA_HOME").unwrap_or_else(|| home.join(".local").join("share")),
        home,
        vars,
    }
}

/// The variable `key` in `vars`.
#[cfg(unix)]
pub fn env_var<'a>(vars: &'a HashMap<String, String>, key: &str) -> Option<&'a str> {
    vars.get(key).map(String::as_str)
}

/// The variable `key` in `vars`, in any case: Windows names `PATH` `Path`.
#[cfg(windows)]
pub fn env_var<'a>(vars: &'a HashMap<String, String>, key: &str) -> Option<&'a str> {
    vars.get(key)
        .or_else(|| {
            vars.iter()
                .find(|(name, _)| name.eq_ignore_ascii_case(key))
                .map(|(_, value)| value)
        })
        .map(String::as_str)
}

pub fn cache_dir(env: &Env) -> PathBuf {
    env.cache_home.join("hometop")
}

#[cfg(unix)]
fn is_executable_file(path: &Path) -> bool {
    use std::ffi::CString;
    use std::os::unix::ffi::OsStrExt;
    if !std::fs::metadata(path).is_ok_and(|metadata| metadata.is_file()) {
        return false;
    }
    let Ok(path) = CString::new(path.as_os_str().as_bytes()) else {
        return false;
    };
    // SAFETY: `path` is a valid NUL-terminated string for the duration of the call.
    unsafe { libc::access(path.as_ptr(), libc::X_OK) == 0 }
}

#[cfg(windows)]
fn is_executable_file(path: &Path) -> bool {
    std::fs::metadata(path).is_ok_and(|metadata| metadata.is_file())
}

/// The first executable `command` on `PATH`, like a shell would run.
pub fn which(env: &Env, command: &str) -> Option<PathBuf> {
    which_in(&env.path, command, env_var(&env.vars, "PATHEXT"))
}

/// The first executable `command` in the directories of `search`.
pub fn which_on(search: &str, command: &str) -> Option<PathBuf> {
    which_in(search, command, process_pathext().as_deref())
}

#[cfg(unix)]
fn process_pathext() -> Option<String> {
    None
}

#[cfg(windows)]
fn process_pathext() -> Option<String> {
    std::env::var("PATHEXT").ok()
}

/// The first executable `command` in the directories of `search`; on Windows a bare name also
/// tries each of `pathext`'s extensions.
pub fn which_in(search: &str, command: &str, pathext: Option<&str>) -> Option<PathBuf> {
    let names = command_names(command, pathext);
    std::env::split_paths(search)
        .filter(|dir| !dir.as_os_str().is_empty())
        .flat_map(|dir| names.iter().map(move |name| dir.join(name)))
        .find(|candidate| is_executable_file(candidate))
}

#[cfg(unix)]
fn command_names(command: &str, _pathext: Option<&str>) -> Vec<String> {
    vec![command.to_string()]
}

#[cfg(windows)]
fn command_names(command: &str, pathext: Option<&str>) -> Vec<String> {
    const DEFAULT_PATHEXT: &str = ".COM;.EXE;.BAT;.CMD";
    pathext_candidates(command, pathext.unwrap_or(DEFAULT_PATHEXT))
}

/// `command` alone when it already ends in one of `pathext`'s extensions (any case), else
/// `command` with each extension appended in order.
#[cfg(any(windows, test))]
fn pathext_candidates(command: &str, pathext: &str) -> Vec<String> {
    let extensions: Vec<&str> = pathext.split(';').filter(|ext| !ext.is_empty()).collect();
    let given = Path::new(command)
        .extension()
        .and_then(std::ffi::OsStr::to_str);
    let has_one = given.is_some_and(|given| {
        extensions.iter().any(|ext| {
            ext.strip_prefix('.')
                .is_some_and(|ext| ext.eq_ignore_ascii_case(given))
        })
    });
    if has_one || extensions.is_empty() {
        return vec![command.to_string()];
    }
    extensions
        .iter()
        .map(|ext| format!("{command}{ext}"))
        .collect()
}

/// `path` with its links resolved, as `fs::canonicalize` gives it.
#[cfg(unix)]
pub fn canonical(path: &Path) -> std::io::Result<PathBuf> {
    std::fs::canonicalize(path)
}

/// `path` with its links resolved, as a drive or share path: git can't take the `\\?\` form
/// `fs::canonicalize` gives on Windows.
#[cfg(windows)]
pub fn canonical(path: &Path) -> std::io::Result<PathBuf> {
    std::fs::canonicalize(path).map(|path| without_verbatim(&path))
}

#[cfg(any(windows, test))]
fn without_verbatim(path: &Path) -> PathBuf {
    let Some(text) = path.to_str() else {
        return path.to_path_buf();
    };
    if let Some(share) = text.strip_prefix(r"\\?\UNC\") {
        return PathBuf::from(format!(r"\\{share}"));
    }
    match text.strip_prefix(r"\\?\") {
        Some(drive) if drive.as_bytes().get(1) == Some(&b':') => PathBuf::from(drive),
        _ => path.to_path_buf(),
    }
}

/// A path git wrote, with this OS's separators: git writes `/` on Windows too.
#[cfg(unix)]
pub fn git_path(text: &str) -> PathBuf {
    PathBuf::from(text)
}

/// A path git wrote, with this OS's separators: git writes `/` on Windows too.
#[cfg(windows)]
pub fn git_path(text: &str) -> PathBuf {
    PathBuf::from(text.replace('/', "\\"))
}

pub fn exists(path: &Path) -> bool {
    std::fs::metadata(path).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env_with_path(path: &str) -> Env {
        Env {
            home: PathBuf::from("/h"),
            path: path.to_string(),
            cache_home: PathBuf::from("/h/.cache"),
            data_home: PathBuf::from("/h/.local/share"),
            vars: HashMap::new(),
        }
    }

    #[cfg(unix)]
    #[test]
    fn which_finds_an_executable_on_the_path() {
        use std::os::unix::fs::PermissionsExt;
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

    #[cfg(windows)]
    #[test]
    fn which_finds_a_cmd_through_pathext() {
        let dir = crate::core::test_dir("which");
        std::fs::write(dir.join("tool.cmd"), "@echo off\r\n").expect("write tool");
        std::fs::create_dir(dir.join("folder.CMD")).expect("mkdir");
        let mut env = env_with_path(&format!(r"C:\nonexistent;;{}", dir.display()));
        env.vars
            .insert("PATHEXT".to_string(), ".COM;.EXE;.BAT;.CMD".to_string());
        assert_eq!(which(&env, "tool"), Some(dir.join("tool.CMD")));
        assert_eq!(which(&env, "tool.cmd"), Some(dir.join("tool.cmd")));
        assert_eq!(which(&env, "missing"), None);
        assert_eq!(which(&env, "folder"), None);
    }

    #[test]
    fn pathext_candidates_append_each_extension_unless_one_is_given() {
        assert_eq!(
            pathext_candidates("claude", ".COM;.EXE;.BAT;.CMD"),
            ["claude.COM", "claude.EXE", "claude.BAT", "claude.CMD"]
        );
        assert_eq!(pathext_candidates("node.exe", ".COM;.EXE"), ["node.exe"]);
        assert_eq!(pathext_candidates("x", ""), ["x"]);
    }

    #[test]
    fn a_path_named_in_another_case_counts_only_on_windows() {
        let vars = HashMap::from([
            ("Path".to_string(), "/bin".to_string()),
            ("PathExt".to_string(), ".EXE".to_string()),
        ]);
        let found = if cfg!(windows) { Some("/bin") } else { None };
        assert_eq!(
            env_from(PathBuf::from("/h"), vars.clone()).path,
            found.unwrap_or("")
        );
        assert_eq!(env_var(&vars, "PATH"), found);
        assert_eq!(env_var(&vars, "PATHEXT").is_some(), cfg!(windows));
        assert_eq!(env_var(&vars, "Path"), Some("/bin"));
    }

    #[test]
    fn a_verbatim_drive_or_share_path_loses_its_prefix() {
        let plain = |text: &str| without_verbatim(Path::new(text));
        assert_eq!(plain(r"\\?\C:\Users\me"), PathBuf::from(r"C:\Users\me"));
        assert_eq!(
            plain(r"\\?\UNC\server\share\x"),
            PathBuf::from(r"\\server\share\x")
        );
        assert_eq!(plain(r"\\?\Volume{1}\x"), PathBuf::from(r"\\?\Volume{1}\x"));
        assert_eq!(plain("/home/me"), PathBuf::from("/home/me"));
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
