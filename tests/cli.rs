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
