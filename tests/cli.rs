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
