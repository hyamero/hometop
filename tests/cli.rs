use std::process::Command;

#[test]
fn prints_version() {
    let output = Command::new(env!("CARGO_BIN_EXE_hometop"))
        .arg("--version")
        .output()
        .expect("run hometop");
    assert_eq!(String::from_utf8_lossy(&output.stdout), "0.2.0\n");
}
