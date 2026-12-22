//! Where each OS keeps its own services, its desktop apps and Docker, so a listener under them is
//! told apart from a server someone ran; and the shells and terminal hosts a job runs under.

use std::path::Path;

#[cfg(target_os = "linux")]
pub use linux::{is_desktop_app, is_docker, is_system};
#[cfg(target_os = "macos")]
pub use macos::{is_desktop_app, is_docker, is_system};
#[cfg(windows)]
pub use windows::{is_desktop_app, is_docker, is_system, is_wsl};

const SHELLS: [&str; 8] = ["sh", "bash", "zsh", "fish", "dash", "nu", "tcsh", "ksh"];
const TERMINAL_HOSTS: [&str; 5] = ["tmux", "screen", "zellij", "sshd", "login"];
/// Windows' own, beside the Unix names it may run too. `rex` is a terminal multiplexer, Windows'
/// tmux.
const WINDOWS_SHELLS: [&str; 3] = ["cmd", "powershell", "pwsh"];
const WINDOWS_HOSTS: [&str; 5] = [
    "WindowsTerminal",
    "OpenConsole",
    "conhost",
    "explorer",
    "rex",
];
const EXE: &str = ".exe";

fn is_shell_name_on(windows: bool, name: &str) -> bool {
    SHELLS.contains(&name) || (windows && WINDOWS_SHELLS.contains(&name))
}

/// A shell, by process name, on this OS.
pub fn is_shell_name(name: &str) -> bool {
    is_shell_name_on(cfg!(windows), name)
}

/// A shell or terminal host, by process name, on this OS: what a job sits right below.
pub fn is_terminal_name(name: &str) -> bool {
    is_terminal_name_on(cfg!(windows), name)
}

/// `is_terminal_name` with Windows' names or without them, whatever the OS.
pub fn is_terminal_name_on(windows: bool, name: &str) -> bool {
    is_shell_name_on(windows, name)
        || TERMINAL_HOSTS.contains(&name)
        || (windows && WINDOWS_HOSTS.contains(&name))
}

/// WSL's own programs, which forward its servers' ports to Windows; none outside Windows.
#[cfg(not(windows))]
pub fn is_wsl(_exe: &Path) -> bool {
    false
}

/// Whether two folders are one: Windows' paths ignore case and take either separator.
pub fn same_path(a: &Path, b: &Path) -> bool {
    #[cfg(windows)]
    {
        windows::same_path(&a.to_string_lossy(), &b.to_string_lossy())
    }
    #[cfg(not(windows))]
    {
        a == b
    }
}

/// Whether `path` is `base` or inside it, as `Path::starts_with` is, but on Windows in any case
/// and with either separator.
pub fn path_starts_with(path: &Path, base: &Path) -> bool {
    #[cfg(windows)]
    {
        windows::path_starts_with(&path.to_string_lossy(), &base.to_string_lossy())
    }
    #[cfg(not(windows))]
    {
        path.starts_with(base)
    }
}

/// The program a path names, as its process is named on this OS.
pub fn program_name(path: &str) -> &str {
    program_name_on(cfg!(windows), path)
}

/// A path's file name; on Windows, split at either separator and without `.exe` in any case.
pub fn program_name_on(windows: bool, path: &str) -> &str {
    if !windows {
        return path.rsplit('/').next().unwrap_or(path);
    }
    without_exe(path.rsplit(['/', '\\']).next().unwrap_or(path))
}

/// `file` without a `.exe` ending in any case, unless that is all it is.
pub fn without_exe(file: &str) -> &str {
    file.len()
        .checked_sub(EXE.len())
        .filter(|&at| at > 0)
        .filter(|&at| {
            file.get(at..)
                .is_some_and(|ext| ext.eq_ignore_ascii_case(EXE))
        })
        .map_or(file, |at| &file[..at])
}

#[cfg(any(unix, test))]
fn starts_with_any(exe: &Path, prefixes: &[&str]) -> bool {
    let text = exe.to_string_lossy();
    prefixes.iter().any(|prefix| text.starts_with(prefix))
}

/// Chromium's, Electron's and Mozilla's apps on Linux and Windows, and JetBrains IDEs, by the files
/// their installs keep beside the program.
#[cfg(any(target_os = "linux", windows, test))]
mod bundle {
    use std::path::Path;

    /// Beside the binary: ICU's data in Chromium and every Electron app, an Electron app's packed
    /// sources, and a Mozilla app's `application.ini`.
    const BUNDLE_MARKERS: &[&str] = &["icudtl.dat", "resources/app.asar", "application.ini"];
    /// At a JetBrains install's top, above `bin/` and its bundled runtime's `jbr/bin/`.
    const JETBRAINS_MARKER: &str = "product-info.json";

    pub fn is_app_bundle(exe: &Path) -> bool {
        let Some(dir) = exe.parent() else {
            return false;
        };
        BUNDLE_MARKERS
            .iter()
            .any(|marker| dir.join(marker).exists())
            || dir
                .ancestors()
                .skip(1)
                .take(2)
                .any(|top| top.join(JETBRAINS_MARKER).exists())
    }
}

#[cfg(any(windows, test))]
mod windows {
    use std::path::Path;

    pub const SYSTEM_PREFIXES: &[&str] = &[r"C:\Windows\", r"C:\Program Files\WindowsApps\"];
    /// Store (MSIX) apps' install folder; everything in it is an app but a Store runtime.
    const STORE_APPS: &str = "windowsapps";
    const RUNTIMES: [&str; 3] = ["node", "deno", "bun"];
    const PYTHON: &str = "python";
    const PYTHON_WINDOWED: &str = "pythonw";
    const DOCKER_BACKEND: &str = "com.docker.backend.exe";
    /// Docker Desktop's install, `C:\Program Files\Docker\Docker\`.
    const DOCKER_INSTALL: [&str; 2] = ["docker", "docker"];
    /// WSL's port forwarder, which listens on Windows for servers inside WSL, and the host of
    /// its VMs.
    const WSL_PROGRAMS: [&str; 2] = ["wslrelay.exe", "wslhost.exe"];
    /// WSL's install folder, under Program Files.
    const WSL_INSTALL: &str = "WSL";
    pub const DEFAULT_PROGRAM_FILES: &str = r"C:\Program Files";

    /// The path's parts in lower case, split at either separator.
    fn parts(path: &str) -> Vec<String> {
        path.split(['/', '\\'])
            .filter(|part| !part.is_empty())
            .map(str::to_lowercase)
            .collect()
    }

    fn with_backslashes(path: &str) -> String {
        path.replace('/', "\\").to_lowercase()
    }

    /// `python`, `python3`, `python3.<minor>`, any `pythonw`, `node`, `deno` or `bun`, in lower
    /// case and without `.exe`.
    fn is_runtime_name(name: &str) -> bool {
        let python_version = |version: &str| {
            version.is_empty()
                || version == "3"
                || version.strip_prefix("3.").is_some_and(|minor| {
                    !minor.is_empty() && minor.bytes().all(|byte| byte.is_ascii_digit())
                })
        };
        RUNTIMES.contains(&name)
            || name.starts_with(PYTHON_WINDOWED)
            || name.strip_prefix(PYTHON).is_some_and(python_version)
    }

    /// A runtime at the top of a Store package, as the Store's Python keeps it; the servers it
    /// runs are someone's. An app that bundles a runtime keeps it deeper in its own package.
    fn is_store_runtime(exe: &str) -> bool {
        match parts(exe).as_slice() {
            [.., store, _package, file] => {
                store == STORE_APPS && is_runtime_name(super::without_exe(file))
            }
            _ => false,
        }
    }

    #[cfg(windows)]
    pub fn is_system(exe: &Path) -> bool {
        use std::sync::OnceLock;
        static ROOT: OnceLock<Option<String>> = OnceLock::new();
        let root = ROOT.get_or_init(|| {
            std::env::var_os("SystemRoot").map(|root| root.to_string_lossy().into_owned())
        });
        is_system_in(exe, root.as_deref())
    }

    /// Under one of `SYSTEM_PREFIXES` or the system root, in any case, but a Store runtime.
    pub fn is_system_in(exe: &Path, system_root: Option<&str>) -> bool {
        let exe = with_backslashes(&exe.to_string_lossy());
        let root = system_root.map(|root| format!("{}\\", root.trim_end_matches(['\\', '/'])));
        SYSTEM_PREFIXES
            .iter()
            .copied()
            .chain(root.as_deref())
            .any(|prefix| exe.starts_with(&with_backslashes(prefix)))
            && !is_store_runtime(&exe)
    }

    /// A Store app but a Store runtime, or an install with a Chromium, Electron or Mozilla app's
    /// files beside the program, wherever it sits: Discord's own updater keeps it under
    /// `AppData\Local\Discord`.
    pub fn is_desktop_app(exe: &Path, _home: &Path) -> bool {
        let text = exe.to_string_lossy();
        (parts(&text).iter().any(|part| part == STORE_APPS) && !is_store_runtime(&text))
            || super::bundle::is_app_bundle(exe)
    }

    pub fn is_docker(exe: &Path) -> bool {
        let parts = parts(&exe.to_string_lossy());
        parts.last().is_some_and(|file| file == DOCKER_BACKEND)
            || parts.windows(2).any(|pair| pair == DOCKER_INSTALL)
    }

    #[cfg(windows)]
    pub fn is_wsl(exe: &Path) -> bool {
        use std::sync::OnceLock;
        static PROGRAM_FILES: OnceLock<String> = OnceLock::new();
        let program_files = PROGRAM_FILES.get_or_init(|| {
            let vars = std::env::vars_os()
                .map(|(key, value)| {
                    let text = |text: std::ffi::OsString| text.to_string_lossy().into_owned();
                    (text(key), text(value))
                })
                .collect();
            crate::core::paths::env_var(&vars, "ProgramFiles")
                .unwrap_or(DEFAULT_PROGRAM_FILES)
                .to_string()
        });
        is_wsl_in(exe, program_files)
    }

    /// WSL's relay or host by name, or anything in its install under `program_files`.
    pub fn is_wsl_in(exe: &Path, program_files: &str) -> bool {
        let named = parts(&exe.to_string_lossy())
            .last()
            .is_some_and(|file| WSL_PROGRAMS.contains(&file.as_str()));
        let install = format!(
            "{}\\{WSL_INSTALL}\\",
            program_files.trim_end_matches(['\\', '/'])
        );
        named || with_backslashes(&exe.to_string_lossy()).starts_with(&with_backslashes(&install))
    }

    fn folder(path: &str) -> String {
        with_backslashes(path).trim_end_matches('\\').to_string()
    }

    /// Two paths that name one folder, whatever the case, separators or trailing separator.
    pub fn same_path(a: &str, b: &str) -> bool {
        folder(a) == folder(b)
    }

    /// Whether `path` is `base` or inside it, whatever the case, separators or trailing separator.
    pub fn path_starts_with(path: &str, base: &str) -> bool {
        folder(path)
            .strip_prefix(&folder(base))
            .is_some_and(|rest| rest.is_empty() || rest.starts_with('\\'))
    }
}

#[cfg(any(target_os = "macos", test))]
mod macos {
    use std::path::Path;

    pub const SYSTEM_PREFIXES: &[&str] = &["/System/", "/usr/libexec/", "/usr/sbin/", "/sbin/"];
    const APP_MARKER: &str = ".app/Contents/";
    /// Framework Python runs from a `Python.app` inside its `.framework`, which is no app; a
    /// framework inside an app is still that app's.
    const FRAMEWORK_MARKER: &str = ".framework/";
    const DOCKER_MARKER: &str = "/Docker.app/";

    pub fn is_system(exe: &Path) -> bool {
        super::starts_with_any(exe, SYSTEM_PREFIXES)
    }

    pub fn is_desktop_app(exe: &Path, _home: &Path) -> bool {
        let text = exe.to_string_lossy();
        text.split_once(APP_MARKER)
            .is_some_and(|(outside, _)| !outside.contains(FRAMEWORK_MARKER))
    }

    pub fn is_docker(exe: &Path) -> bool {
        exe.to_string_lossy().contains(DOCKER_MARKER)
    }
}

#[cfg(any(target_os = "linux", test))]
mod linux {
    use std::path::Path;

    pub const SYSTEM_PREFIXES: &[&str] = &[
        "/usr/lib/systemd/",
        "/lib/systemd/",
        "/usr/libexec/",
        "/usr/sbin/",
        "/sbin/",
    ];
    /// Snaps and flatpaks seen from outside (`/var/lib/flatpak`, the user's): everything in them
    /// is an app.
    const PACKAGED: &[&str] = &["/snap/", "/var/lib/flatpak/"];
    /// A flatpak's own files, as seen from inside its sandbox; elsewhere `/app` is often a
    /// container's working folder.
    const FLATPAK_APP: &str = "/app/";
    const FLATPAK_INFO: &str = "/.flatpak-info";
    const USER_FLATPAKS: &str = ".local/share/flatpak/";
    /// Vendor and package folders hold apps and language runtimes alike, so only a desktop app's
    /// install there counts as an app.
    const BUNDLE_DIRS: &[&str] = &["/opt/", "/usr/lib/", "/usr/share/"];
    const DOCKER_DESKTOP: &str = "/docker-desktop/";
    /// Rootless Docker's port forwarder; rootful Docker's `docker-proxy` runs as root.
    const ROOTLESS_DOCKER: &str = "rootlesskit";

    pub fn is_system(exe: &Path) -> bool {
        super::starts_with_any(exe, SYSTEM_PREFIXES)
    }

    pub fn is_desktop_app(exe: &Path, home: &Path) -> bool {
        let text = exe.to_string_lossy();
        let packaged = PACKAGED.iter().any(|dir| text.starts_with(dir))
            || exe.starts_with(home.join(USER_FLATPAKS))
            || (text.starts_with(FLATPAK_APP) && Path::new(FLATPAK_INFO).exists());
        packaged
            || (BUNDLE_DIRS.iter().any(|dir| text.starts_with(dir))
                && super::bundle::is_app_bundle(exe))
    }

    pub fn is_docker(exe: &Path) -> bool {
        exe.to_string_lossy().contains(DOCKER_DESKTOP)
            || exe.file_name().is_some_and(|name| name == ROOTLESS_DOCKER)
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    #[test]
    fn linux_packaged_apps_are_apps_wherever_they_sit() {
        let home = Path::new("/home/me");
        for app in [
            "/snap/spotify/80/usr/share/spotify/spotify",
            "/var/lib/flatpak/app/x/current/active/files/bin/y",
            "/home/me/.local/share/flatpak/app/x/bin/y",
        ] {
            assert!(super::linux::is_desktop_app(Path::new(app), home), "{app}");
        }
    }

    #[test]
    fn linux_runtimes_in_vendor_and_package_folders_run_servers() {
        let home = Path::new("/home/me");
        for tool in [
            "/usr/bin/python3",
            "/home/me/.nvm/versions/node/v22/bin/node",
            "/usr/local/bin/node",
            "/usr/lib/jvm/java-21-openjdk/bin/java",
            "/usr/lib/erlang/erts-15.1/bin/beam.smp",
            "/usr/lib/postgresql/16/bin/postgres",
            "/opt/conda/bin/python",
            "/opt/node/bin/node",
            "/app/bin/api",
        ] {
            assert!(
                !super::linux::is_desktop_app(Path::new(tool), home),
                "{tool}"
            );
        }
    }

    #[test]
    fn chromium_electron_mozilla_and_jetbrains_installs_are_app_bundles() {
        let dir = crate::core::test_dir("platform-bundle");
        let file = |path: &str| {
            let path = dir.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, "").unwrap();
            path
        };
        file("chrome/icudtl.dat");
        file("slack/resources/app.asar");
        file("firefox/application.ini");
        file("idea-IU-243/product-info.json");
        for app in [
            "chrome/chrome",
            "slack/slack",
            "firefox/firefox",
            "idea-IU-243/bin/idea",
            "idea-IU-243/jbr/bin/java",
        ] {
            assert!(super::bundle::is_app_bundle(&file(app)), "{app}");
        }
        assert!(!super::bundle::is_app_bundle(&file("node/bin/node")));
    }

    #[test]
    fn linux_docker_is_docker_desktop_or_rootless_docker() {
        assert!(super::linux::is_docker(Path::new(
            "/opt/docker-desktop/bin/com.docker.backend"
        )));
        assert!(super::linux::is_docker(Path::new("/usr/bin/rootlesskit")));
        assert!(!super::linux::is_docker(Path::new("/usr/bin/node")));
    }

    #[test]
    fn mac_apps_are_bundles_but_not_frameworks() {
        let home = Path::new("/Users/me");
        let python = "/Library/Frameworks/Python.framework/Versions/3.12/Resources/Python.app/Contents/MacOS/Python";
        assert!(super::macos::is_desktop_app(
            Path::new("/Applications/Slack.app/Contents/MacOS/Slack"),
            home
        ));
        assert!(!super::macos::is_desktop_app(Path::new(python), home));
        let docker = Path::new("/Applications/Docker.app/Contents/MacOS/com.docker.backend");
        assert!(super::macos::is_desktop_app(docker, home));
        assert!(super::macos::is_docker(docker));
    }

    #[test]
    fn windows_adds_its_shells_and_hosts_to_the_unix_ones() {
        for name in [
            "cmd",
            "pwsh",
            "WindowsTerminal",
            "conhost",
            "explorer",
            "rex",
        ] {
            assert!(super::is_terminal_name_on(true, name), "{name}");
            assert!(!super::is_terminal_name_on(false, name), "{name}");
        }
        for name in ["zsh", "bash", "tmux", "sshd"] {
            assert!(super::is_terminal_name_on(true, name), "{name}");
            assert!(super::is_terminal_name_on(false, name), "{name}");
        }
        assert!(!super::is_terminal_name_on(true, "node"));
    }

    #[test]
    fn each_os_names_its_system_directories() {
        assert!(super::macos::SYSTEM_PREFIXES.contains(&"/System/"));
        assert!(super::linux::SYSTEM_PREFIXES.contains(&"/usr/lib/systemd/"));
        assert!(super::windows::SYSTEM_PREFIXES.contains(&r"C:\Windows\"));
        assert!(super::macos::is_system(Path::new("/usr/libexec/rapportd")));
        assert!(!super::macos::is_system(Path::new("/usr/local/bin/node")));
        assert!(super::linux::is_system(Path::new("/usr/sbin/cupsd")));
        assert!(!super::linux::is_system(Path::new("/usr/bin/node")));
    }

    #[test]
    fn windows_system_folders_match_in_any_case_and_at_its_system_root() {
        let system =
            |exe: &str, root: Option<&str>| super::windows::is_system_in(Path::new(exe), root);
        assert!(system(r"C:\Windows\System32\svchost.exe", None));
        assert!(system(r"c:\windows\system32\svchost.exe", None));
        assert!(system(r"C:/Windows/System32/lsass.exe", None));
        assert!(system(
            r"C:\Program Files\WindowsApps\Microsoft.Todos_2.1\Todo.exe",
            None
        ));
        assert!(system(r"D:\WINNT\System32\svchost.exe", Some(r"D:\WINNT")));
        assert!(!system(r"D:\WINNT\System32\svchost.exe", None));
        assert!(!system(r"C:\WindowsTools\api.exe", None));
        assert!(!system(r"C:\Program Files\nodejs\node.exe", None));
    }

    #[test]
    fn windows_store_apps_and_bundles_are_desktop_apps() {
        let home = Path::new(r"C:\Users\me");
        for app in [
            r"C:\Program Files\WindowsApps\Spotify\Spotify.exe",
            r"C:\Program Files\WindowsApps\Raycast.Raycast_2.18.1.0_x64__qypenmj9wpt2a\Raycast\Raycast.exe",
            r"C:\Program Files\WindowsApps\SpotifyAB.SpotifyMusic_1.314.3042.0_x64__zpdnekdrzrea0\Spotify.exe",
            r"C:\Program Files\WindowsApps\Raycast.Raycast_2.18.1.0_x64__qypenmj9wpt2a\Raycast\backend\node.exe",
        ] {
            assert!(
                super::windows::is_desktop_app(Path::new(app), home),
                "{app}"
            );
        }
        for tool in [
            r"C:\Program Files\nodejs\node.exe",
            r"C:\Users\me\AppData\Local\Programs\Python\Python313\python.exe",
            r"C:\Users\me\.local\bin\claude.exe",
        ] {
            assert!(
                !super::windows::is_desktop_app(Path::new(tool), home),
                "{tool}"
            );
        }

        let dir = crate::core::test_dir("platform-windows-bundle");
        let file = |path: &str| {
            let path = dir.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, "").unwrap();
            path
        };
        file("Discord/app-1.0.9275/icudtl.dat");
        file("Discord/app-1.0.9275/resources/app.asar");
        file("Slack/resources/app.asar");
        let discord = file("Discord/app-1.0.9275/Discord.exe");
        let slack = file("Slack/slack.exe");
        let node = file("nodejs/node.exe");
        assert!(super::windows::is_desktop_app(&discord, home));
        assert!(super::windows::is_desktop_app(&slack, home));
        assert!(!super::windows::is_desktop_app(&node, home));
    }

    #[test]
    fn windows_store_runtimes_are_neither_system_nor_apps() {
        let home = Path::new(r"C:\Users\me");
        let python = r"C:\Program Files\WindowsApps\PythonSoftwareFoundation.Python.3.12_3.12.2800.0_x64__qbz5n2kfra8p0";
        for file in [
            "python3.12.exe",
            "python.exe",
            "python3.exe",
            "pythonw.exe",
            "pythonw3.12.exe",
            "PYTHON3.12.EXE",
        ] {
            let exe = format!(r"{python}\{file}");
            assert!(
                !super::windows::is_system_in(Path::new(&exe), None),
                "{exe}"
            );
            assert!(
                !super::windows::is_desktop_app(Path::new(&exe), home),
                "{exe}"
            );
        }
        for exe in [
            r"C:\Program Files\WindowsApps\Example.Runtimes_1.0.0.0_x64__abc\node.exe",
            r"C:\Program Files\WindowsApps\Example.Runtimes_1.0.0.0_x64__abc\deno.exe",
            r"C:\Program Files\WindowsApps\Example.Runtimes_1.0.0.0_x64__abc\bun.exe",
        ] {
            assert!(!super::windows::is_system_in(Path::new(exe), None), "{exe}");
            assert!(
                !super::windows::is_desktop_app(Path::new(exe), home),
                "{exe}"
            );
        }
        for app in [
            r"C:\Program Files\WindowsApps\Raycast.Raycast_2.18.1.0_x64__qypenmj9wpt2a\Raycast\Raycast.exe",
            r"C:\Program Files\WindowsApps\SpotifyAB.SpotifyMusic_1.314.3042.0_x64__zpdnekdrzrea0\Spotify.exe",
            r"C:\Program Files\WindowsApps\Raycast.Raycast_2.18.1.0_x64__qypenmj9wpt2a\Raycast\backend\node.exe",
            &format!(r"{python}\pythonista.exe"),
            &format!(r"{python}\python3.x.exe"),
        ] {
            assert!(super::windows::is_system_in(Path::new(app), None), "{app}");
            assert!(
                super::windows::is_desktop_app(Path::new(app), home),
                "{app}"
            );
        }
    }

    #[test]
    fn windows_docker_is_its_backend_or_install() {
        for docker in [
            r"C:\Program Files\Docker\Docker\resources\com.docker.backend.exe",
            r"C:\Program Files\Docker\Docker\Docker Desktop.exe",
            r"D:\apps\COM.DOCKER.BACKEND.EXE",
        ] {
            assert!(super::windows::is_docker(Path::new(docker)), "{docker}");
        }
        assert!(!super::windows::is_docker(Path::new(
            r"C:\Program Files\nodejs\node.exe"
        )));
        assert!(!super::windows::is_docker(Path::new(
            r"C:\Users\me\docker\api.exe"
        )));
    }

    #[test]
    fn windows_wsl_is_its_relay_host_or_install() {
        let wsl = |exe: &str, program_files: &str| {
            super::windows::is_wsl_in(Path::new(exe), program_files)
        };
        let default = super::windows::DEFAULT_PROGRAM_FILES;
        for exe in [
            r"C:\Program Files\WSL\wslrelay.exe",
            r"C:\Program Files\WSL\wslhost.exe",
            r"C:\Program Files\WSL\wslservice.exe",
            r"c:\program files\wsl\WSLRELAY.EXE",
            r"D:\elsewhere\wslrelay.exe",
        ] {
            assert!(wsl(exe, default), "{exe}");
        }
        assert!(wsl(r"D:\Apps\WSL\wslservice.exe", r"D:\Apps\"));
        assert!(!wsl(r"D:\Apps\WSL\wslservice.exe", default));
        for other in [
            r"C:\Program Files\nodejs\node.exe",
            r"C:\Program Files\Docker\Docker\resources\com.docker.backend.exe",
            r"C:\Users\me\wsl\tools\api.exe",
            r"C:\code\wsl\server.exe",
            r"C:\Program Files\WSLtools\server.exe",
        ] {
            assert!(!wsl(other, default), "{other}");
        }
    }

    #[test]
    fn windows_paths_are_the_same_in_any_case_and_separator() {
        assert!(super::windows::same_path(
            r"C:\Users\me\proj",
            "c:/users/me/proj/"
        ));
        assert!(super::windows::same_path(r"C:\Users\me", r"C:\Users\me\"));
        assert!(!super::windows::same_path(
            r"C:\Users\me\proj",
            r"C:\Users\me\project"
        ));
        assert!(!super::windows::same_path(
            r"C:\Users\me\proj",
            r"D:\Users\me\proj"
        ));
    }

    #[test]
    fn a_windows_path_is_inside_a_folder_whatever_the_case_or_separators() {
        let inside = super::windows::path_starts_with;
        assert!(inside(r"c:\users\me\wt\feat\src", r"C:\Users\me\wt\feat"));
        assert!(inside("c:/users/me/wt/feat", r"C:\Users\me\wt\feat\"));
        assert!(inside(r"C:\", r"c:\"));
        assert!(!inside(r"C:\Users\me\wt\feature", r"C:\Users\me\wt\feat"));
        assert!(!inside(r"C:\Users\me", r"C:\Users\me\wt"));
        assert!(!inside(r"D:\Users\me\wt", r"C:\Users\me"));
    }

    #[cfg(unix)]
    #[test]
    fn a_unix_path_is_inside_a_folder_only_in_its_exact_case() {
        assert!(super::path_starts_with(
            Path::new("/wt/feat/src"),
            Path::new("/wt/feat")
        ));
        assert!(!super::path_starts_with(
            Path::new("/wt/Feat/src"),
            Path::new("/wt/feat")
        ));
        assert!(!super::path_starts_with(
            Path::new("/wt/feature"),
            Path::new("/wt/feat")
        ));
    }

    #[cfg(unix)]
    #[test]
    fn unix_paths_are_the_same_only_when_equal() {
        assert!(super::same_path(Path::new("/p/proj"), Path::new("/p/proj")));
        assert!(!super::same_path(
            Path::new("/p/proj"),
            Path::new("/p/Proj")
        ));
    }

    #[test]
    fn only_windows_drops_exe_from_a_program_name() {
        assert_eq!(
            super::program_name_on(true, r"C:\Program Files\nodejs\node.exe"),
            "node"
        );
        assert_eq!(super::program_name_on(true, "Spotify.EXE"), "Spotify");
        assert_eq!(super::program_name_on(true, "C:/tools/hugo"), "hugo");
        assert_eq!(super::program_name_on(true, ".exe"), ".exe");
        assert_eq!(super::program_name_on(false, "/usr/local/bin/node"), "node");
        assert_eq!(super::program_name_on(false, "/opt/x/tool.exe"), "tool.exe");
        assert_eq!(super::program_name_on(false, r"/opt/a\b"), r"a\b");
    }

    mod props {
        use crate::core::platform::windows;
        use proptest::prelude::*;

        /// A Windows path from its folders, each separator either slash, each letter in either
        /// case, with or without a trailing separator.
        fn spelled(folders: &[String]) -> impl Strategy<Value = String> + use<> {
            let joined = format!("C:\\{}", folders.join("\\"));
            let len = joined.chars().count();
            (
                prop::collection::vec(any::<bool>(), len),
                any::<bool>(),
                any::<bool>(),
            )
                .prop_map(move |(flips, slash, trailing)| {
                    let mut text: String = joined
                        .chars()
                        .zip(&flips)
                        .map(|(ch, &flip)| match ch {
                            '\\' if flip => '/',
                            ch if flip => ch.to_ascii_uppercase(),
                            ch => ch,
                        })
                        .collect();
                    if trailing {
                        text.push(if slash { '/' } else { '\\' });
                    }
                    text
                })
        }

        fn folders() -> impl Strategy<Value = Vec<String>> {
            prop::collection::vec(
                prop::sample::select(vec!["wt", "feat", "feature", "src", "me", "é"])
                    .prop_map(String::from),
                0..4,
            )
        }

        proptest! {
            #[test]
            fn a_windows_path_is_inside_a_folder_exactly_when_the_folders_lead_it(
                (path, base, spelled_path, spelled_base) in (folders(), folders())
                    .prop_flat_map(|(path, base)| (Just(path.clone()), Just(base.clone()), spelled(&path), spelled(&base))),
            ) {
                let inside = path.len() >= base.len() && path[..base.len()] == base[..];
                prop_assert_eq!(windows::path_starts_with(&spelled_path, &spelled_base), inside, "{} in {}", spelled_path, spelled_base);
                prop_assert_eq!(windows::same_path(&spelled_path, &spelled_base), path == base);
            }
        }
    }
}
