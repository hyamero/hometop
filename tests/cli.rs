use std::process::Command;

#[test]
fn prints_version() {
    let output = Command::new(env!("CARGO_BIN_EXE_hometop"))
        .arg("--version")
        .output()
        .expect("run hometop");
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        format!("{}\n", env!("CARGO_PKG_VERSION"))
    );
}

#[test]
fn says_plainly_when_there_is_no_terminal() {
    let home = std::env::temp_dir().join("hometop-cli");
    let output = Command::new(env!("CARGO_BIN_EXE_hometop"))
        .env("HOME", &home)
        .env("XDG_CONFIG_HOME", home.join("config"))
        .env("XDG_CACHE_HOME", home.join("cache"))
        .output()
        .expect("run hometop");
    assert!(!output.status.success());
    assert!(output.stdout.is_empty());
    assert_eq!(
        String::from_utf8_lossy(&output.stderr),
        "hometop: needs a terminal to draw on; run it without redirecting its output\n"
    );
}

#[cfg(unix)]
#[test]
fn says_plainly_when_its_input_is_not_a_terminal() {
    use std::os::fd::{FromRawFd, OwnedFd};
    use std::process::Stdio;

    let (mut leader, mut follower) = (0, 0);
    // SAFETY: openpty fills in two descriptors it opened; the null pointers ask for no name, termios or size.
    let opened = unsafe {
        libc::openpty(
            &mut leader,
            &mut follower,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    };
    assert_eq!(opened, 0, "openpty");
    // SAFETY: both descriptors were just opened by openpty and nothing else owns them.
    let (_leader, follower) =
        unsafe { (OwnedFd::from_raw_fd(leader), OwnedFd::from_raw_fd(follower)) };
    let home = std::env::temp_dir().join("hometop-cli-stdin");
    let output = Command::new(env!("CARGO_BIN_EXE_hometop"))
        .env("HOME", &home)
        .env("XDG_CONFIG_HOME", home.join("config"))
        .env("XDG_CACHE_HOME", home.join("cache"))
        .stdin(Stdio::null())
        .stdout(Stdio::from(follower))
        .stderr(Stdio::piped())
        .output()
        .expect("run hometop");
    assert!(!output.status.success());
    assert_eq!(
        String::from_utf8_lossy(&output.stderr),
        "hometop: needs a terminal to read keys from; run it without redirecting its input\n"
    );
}

#[test]
fn demo_still_needs_a_terminal_and_leaves_home_alone() {
    let home = std::env::temp_dir().join(format!("hometop-cli-demo-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&home);
    std::fs::create_dir_all(&home).expect("a home");
    let output = Command::new(env!("CARGO_BIN_EXE_hometop"))
        .arg("--demo")
        .env("HOME", &home)
        .env("XDG_CONFIG_HOME", home.join("config"))
        .env("XDG_CACHE_HOME", home.join("cache"))
        .output()
        .expect("run hometop");
    assert!(!output.status.success());
    assert_eq!(
        String::from_utf8_lossy(&output.stderr),
        "hometop: needs a terminal to draw on; run it without redirecting its output\n"
    );
    let left: Vec<_> = std::fs::read_dir(&home).expect("the home").collect();
    assert!(left.is_empty(), "{left:?}");
    let _ = std::fs::remove_dir_all(&home);
}

/// Runs hometop with its config in a fresh folder of its own, its output piped as an agent's is.
struct Sandbox(std::path::PathBuf);

impl Sandbox {
    fn new(name: &str) -> Sandbox {
        let home = std::env::temp_dir().join(format!("hometop-cli-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        std::fs::create_dir_all(&home).expect("a home");
        Sandbox(home)
    }

    fn run(&self, args: &[&str]) -> std::process::Output {
        Command::new(env!("CARGO_BIN_EXE_hometop"))
            .args(args)
            .current_dir(&self.0)
            .env("HOME", &self.0)
            .env("XDG_CONFIG_HOME", self.0.join("config"))
            .env("XDG_CACHE_HOME", self.0.join("cache"))
            .output()
            .expect("run hometop")
    }

    fn stdout(&self, args: &[&str]) -> String {
        let output = self.run(args);
        assert!(
            output.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8(output.stdout).expect("utf8")
    }
}

impl Drop for Sandbox {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn short_version_and_help_print_without_a_terminal() {
    let sandbox = Sandbox::new("help");
    assert_eq!(
        sandbox.stdout(&["-v"]),
        format!("{}\n", env!("CARGO_PKG_VERSION"))
    );
    let help = sandbox.stdout(&["--help"]);
    assert_eq!(sandbox.stdout(&["-h"]), help);
    for command in [
        "--demo",
        "config path",
        "wallpaper list",
        "wallpaper dir",
        "wallpaper new",
        "wallpaper check",
        "wallpaper preview",
        "wallpaper set",
        "wallpaper guide",
    ] {
        assert!(help.contains(&format!("hometop {command}")), "{command}");
    }
}

#[test]
fn a_mistake_exits_2_and_points_at_help() {
    let sandbox = Sandbox::new("mistake");
    for args in [
        &["--nope"][..],
        &["paint"],
        &["wallpaper"],
        &["wallpaper", "new"],
    ] {
        let output = sandbox.run(args);
        assert_eq!(output.status.code(), Some(2), "{args:?}");
        assert!(output.stdout.is_empty());
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(stderr.starts_with("hometop: "), "{stderr}");
        assert!(
            stderr.ends_with("Run `hometop --help` for usage.\n"),
            "{stderr}"
        );
    }
}

#[test]
fn an_agent_can_make_check_look_at_and_pick_a_wallpaper_through_pipes() {
    let sandbox = Sandbox::new("wallpaper");
    let config = sandbox.0.join("config").join("hometop");
    assert_eq!(
        sandbox.stdout(&["config", "path"]),
        format!("{}\n", config.join("config.json").display())
    );
    let dir = config.join("wallpapers");
    assert_eq!(
        sandbox.stdout(&["wallpaper", "dir"]),
        format!("{}\n", dir.display())
    );
    assert!(dir.is_dir());
    assert!(
        sandbox
            .stdout(&["wallpaper", "guide"])
            .contains(&dir.display().to_string())
    );

    let made = sandbox.stdout(&["wallpaper", "new", "tide"]);
    assert!(made.starts_with(&format!("{}\n", dir.join("tide.luau").display())));
    let checked = sandbox.stdout(&["wallpaper", "check", "tide"]);
    assert!(checked.contains("pass  custom:tide"), "{checked}");

    let shown = sandbox.stdout(&["wallpaper", "preview", "tide", "--width", "20"]);
    assert_eq!(shown.lines().count(), 2, "{shown}");
    assert!(shown.contains("\x1b[38;2;"));
    let wrote = sandbox.stdout(&[
        "wallpaper",
        "preview",
        "custom:tide",
        "--png",
        "tide.png",
        "--at",
        "1.5",
    ]);
    assert!(
        wrote.starts_with("wrote tide.png: 928×208 pixels"),
        "{wrote}"
    );
    let png = std::fs::read(sandbox.0.join("tide.png")).expect("the png");
    assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
    assert!(
        sandbox
            .stdout(&["wallpaper", "preview", "zip", "--png", "zip.png"])
            .starts_with("wrote zip.png")
    );

    let set = sandbox.stdout(&["wallpaper", "set", "custom:tide"]);
    assert!(
        set.starts_with("wallpaper: sandcastle → custom:tide\n"),
        "{set}"
    );
    let listed: serde_json::Value =
        serde_json::from_str(&sandbox.stdout(&["wallpaper", "list", "--json"])).expect("json");
    let current: Vec<&str> = listed
        .as_array()
        .expect("an array")
        .iter()
        .filter(|entry| entry["current"] == true)
        .map(|entry| entry["id"].as_str().unwrap())
        .collect();
    assert_eq!(current, ["custom:tide"]);

    std::fs::write(
        dir.join("tide.luau"),
        "return { draw = function() error('ebb') end }\n",
    )
    .expect("break it");
    let output = sandbox.run(&["wallpaper", "check", "tide"]);
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(
        String::from_utf8_lossy(&output.stderr),
        "hometop: custom:tide fails the check: tide stopped: tide.luau:1: ebb\n"
    );
}
