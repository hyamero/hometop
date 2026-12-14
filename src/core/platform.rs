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
    /// Snaps and flatpaks, seen from outside (`/var/lib/flatpak`, the user's) or inside (`/app`):
    /// everything in them is an app.
    const PACKAGED: &[&str] = &["/snap/", "/var/lib/flatpak/"];
    /// A flatpak's own files, as seen from inside its sandbox; elsewhere `/app` is often a
    /// container's working folder.
    const FLATPAK_APP: &str = "/app/";
    const FLATPAK_INFO: &str = "/.flatpak-info";
    const USER_FLATPAKS: &str = ".local/share/flatpak/";
    /// Vendor and package folders hold apps and language runtimes alike, so only a Chromium or
    /// Electron bundle there counts as an app.
    const BUNDLE_DIRS: &[&str] = &["/opt/", "/usr/lib/", "/usr/share/"];
    /// Chromium and every Electron app ship ICU's data beside the binary; some Electron apps
    /// only show their packed sources.
    const BUNDLE_MARKERS: &[&str] = &["icudtl.dat", "resources/app.asar"];
    const DOCKER_DESKTOP: &str = "/docker-desktop/";
    /// Rootless Docker's port forwarder; rootful Docker's `docker-proxy` runs as root.
    const ROOTLESS_DOCKER: &str = "rootlesskit";

    pub fn is_app_bundle(dir: &Path) -> bool {
        BUNDLE_MARKERS
            .iter()
            .any(|marker| dir.join(marker).exists())
    }

    pub fn is_desktop_app(exe: &Path, home: &Path) -> bool {
        let text = exe.to_string_lossy();
        let packaged = PACKAGED.iter().any(|dir| text.starts_with(dir))
            || exe.starts_with(home.join(USER_FLATPAKS))
            || (text.starts_with(FLATPAK_APP) && Path::new(FLATPAK_INFO).exists());
        packaged
            || (BUNDLE_DIRS.iter().any(|dir| text.starts_with(dir))
                && exe.parent().is_some_and(is_app_bundle))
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
    fn a_chromium_or_electron_folder_is_an_app_bundle() {
        let dir = crate::core::test_dir("platform-bundle");
        let (chromium, electron, plain) = (dir.join("chrome"), dir.join("slack"), dir.join("node"));
        std::fs::create_dir_all(&chromium).unwrap();
        std::fs::write(chromium.join("icudtl.dat"), "").unwrap();
        std::fs::create_dir_all(electron.join("resources")).unwrap();
        std::fs::write(electron.join("resources/app.asar"), "").unwrap();
        std::fs::create_dir_all(&plain).unwrap();
        assert!(super::linux::is_app_bundle(&chromium));
        assert!(super::linux::is_app_bundle(&electron));
        assert!(!super::linux::is_app_bundle(&plain));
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
