//! Where each OS keeps its own services, its desktop apps and Docker, so a listener under them is
//! told apart from a server someone ran.

#[cfg(target_os = "linux")]
pub use linux::{SYSTEM_PREFIXES, is_desktop_app, is_docker};
#[cfg(target_os = "macos")]
pub use macos::{SYSTEM_PREFIXES, is_desktop_app, is_docker};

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
    /// Where packaged desktop apps live: vendor bundles, distro packages' private directories,
    /// snaps, and flatpaks seen from outside (`/var/lib/flatpak`, the user's) or inside (`/app`).
    const APP_DIRS: &[&str] = &[
        "/opt/",
        "/usr/lib/",
        "/usr/share/",
        "/snap/",
        "/var/lib/flatpak/",
        "/app/",
    ];
    const USER_FLATPAKS: &str = ".local/share/flatpak/";
    /// Java runtimes sit under `/usr/lib/` but run servers someone started.
    const RUNTIMES: &str = "/usr/lib/jvm/";
    const DOCKER_DESKTOP: &str = "/docker-desktop/";
    /// Rootless Docker's port forwarder; rootful Docker's `docker-proxy` runs as root.
    const ROOTLESS_DOCKER: &str = "rootlesskit";

    pub fn is_desktop_app(exe: &Path, home: &Path) -> bool {
        let text = exe.to_string_lossy();
        let packaged = APP_DIRS.iter().any(|dir| text.starts_with(dir))
            || exe.starts_with(home.join(USER_FLATPAKS));
        packaged && !text.starts_with(RUNTIMES)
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
    fn linux_desktop_apps_are_told_from_dev_tools() {
        let home = Path::new("/home/me");
        for app in [
            "/opt/Slack/slack",
            "/usr/lib/code/code",
            "/snap/spotify/80/usr/share/spotify/spotify",
            "/app/bin/discord",
            "/var/lib/flatpak/app/x/current/active/files/bin/y",
            "/home/me/.local/share/flatpak/app/x/bin/y",
        ] {
            assert!(super::linux::is_desktop_app(Path::new(app), home), "{app}");
        }
        for tool in [
            "/usr/bin/python3",
            "/home/me/.nvm/versions/node/v22/bin/node",
            "/usr/local/bin/node",
            "/usr/lib/jvm/java-21-openjdk/bin/java",
        ] {
            assert!(
                !super::linux::is_desktop_app(Path::new(tool), home),
                "{tool}"
            );
        }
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
    fn each_os_names_its_system_directories() {
        assert!(super::macos::SYSTEM_PREFIXES.contains(&"/System/"));
        assert!(super::linux::SYSTEM_PREFIXES.contains(&"/usr/lib/systemd/"));
    }
}
