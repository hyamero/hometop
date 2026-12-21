//! Where each OS keeps its own services, its desktop apps and Docker, so a listener under them is
//! told apart from a server someone ran; and the shells and terminal hosts a job runs under.

#[cfg(target_os = "linux")]
pub use linux::{SYSTEM_PREFIXES, is_desktop_app, is_docker};
#[cfg(target_os = "macos")]
pub use macos::{SYSTEM_PREFIXES, is_desktop_app, is_docker};
#[cfg(windows)]
pub use windows::{SYSTEM_PREFIXES, is_desktop_app, is_docker};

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

#[cfg(windows)]
mod windows {
    use std::path::Path;

    pub const SYSTEM_PREFIXES: &[&str] = &[];

    pub fn is_desktop_app(_exe: &Path, _home: &Path) -> bool {
        false
    }

    pub fn is_docker(_exe: &Path) -> bool {
        false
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
    /// Beside the binary: ICU's data in Chromium and every Electron app, an Electron app's packed
    /// sources, and a Mozilla app's `application.ini`.
    const BUNDLE_MARKERS: &[&str] = &["icudtl.dat", "resources/app.asar", "application.ini"];
    /// At a JetBrains install's top, above `bin/` and its bundled runtime's `jbr/bin/`.
    const JETBRAINS_MARKER: &str = "product-info.json";
    const DOCKER_DESKTOP: &str = "/docker-desktop/";
    /// Rootless Docker's port forwarder; rootful Docker's `docker-proxy` runs as root.
    const ROOTLESS_DOCKER: &str = "rootlesskit";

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

    pub fn is_desktop_app(exe: &Path, home: &Path) -> bool {
        let text = exe.to_string_lossy();
        let packaged = PACKAGED.iter().any(|dir| text.starts_with(dir))
            || exe.starts_with(home.join(USER_FLATPAKS))
            || (text.starts_with(FLATPAK_APP) && Path::new(FLATPAK_INFO).exists());
        packaged || (BUNDLE_DIRS.iter().any(|dir| text.starts_with(dir)) && is_app_bundle(exe))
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
            assert!(super::linux::is_app_bundle(&file(app)), "{app}");
        }
        assert!(!super::linux::is_app_bundle(&file("node/bin/node")));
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
    }
}
