use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn run(command: &mut Command) -> String {
    let output = command.output().expect("spawn");
    assert!(
        output.status.success(),
        "{command:?} failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).expect("utf8")
}

fn npm(dir: &Path, cache: &Path) -> Command {
    let mut command = Command::new(if cfg!(windows) { "npm.cmd" } else { "npm" });
    command
        .current_dir(dir)
        .env("npm_config_cache", cache)
        .env("npm_config_offline", "true")
        .env("npm_config_update_notifier", "false");
    command
}

/// `npm pack --json` prints an array on npm 11 and an object keyed by package name on npm 12.
fn first_pack(json: &str) -> serde_json::Value {
    let value: serde_json::Value = serde_json::from_str(json).expect("npm pack json");
    match value {
        serde_json::Value::Array(mut packs) => packs.swap_remove(0),
        serde_json::Value::Object(packs) => packs.into_iter().next().expect("one pack").1,
        other => panic!("unexpected npm pack output: {other}"),
    }
}

fn packed_filename(json: &str) -> String {
    first_pack(json)["filename"]
        .as_str()
        .expect("filename")
        .to_owned()
}

fn packed_files(json: &str) -> Vec<String> {
    first_pack(json)["files"]
        .as_array()
        .expect("files")
        .iter()
        .map(|file| file["path"].as_str().expect("path").to_owned())
        .collect()
}

const PLATFORMS: [&str; 6] = [
    "darwin-arm64",
    "darwin-x64",
    "linux-arm64",
    "linux-x64",
    "win32-arm64",
    "win32-x64",
];

fn binary_file(platform: &str) -> &'static str {
    if platform.starts_with("win32") {
        "bin/hometop.exe"
    } else {
        "bin/hometop"
    }
}

/// Removed when dropped, so a failed assertion doesn't leave it behind.
struct TempDir(PathBuf);

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn launcher_runs_the_binary() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let temp = TempDir(std::env::temp_dir().join(format!("hometop-npm-{}", std::process::id())));
    let _ = fs::remove_dir_all(&temp.0);
    let (dist, tarballs, project, cache) = (
        temp.0.join("dist"),
        temp.0.join("tarballs"),
        temp.0.join("project"),
        temp.0.join("cache"),
    );
    for dir in [&tarballs, &project, &cache] {
        fs::create_dir_all(dir).unwrap();
    }

    let binary = env!("CARGO_BIN_EXE_hometop");
    run(Command::new("sh")
        .arg(root.join("scripts/stage-npm.sh"))
        .arg(dist.display().to_string())
        .args(PLATFORMS.map(|platform| format!("{platform}={binary}"))));

    let host = format!(
        "{}-{}",
        if cfg!(target_os = "macos") {
            "darwin"
        } else if cfg!(windows) {
            "win32"
        } else {
            "linux"
        },
        if cfg!(target_arch = "aarch64") {
            "arm64"
        } else {
            "x64"
        }
    );
    for platform in PLATFORMS {
        let manifest = fs::read_to_string(dist.join(platform).join("package.json")).unwrap();
        let manifest: serde_json::Value = serde_json::from_str(&manifest).unwrap();
        let (os, cpu) = platform.split_once('-').unwrap();
        assert_eq!(manifest["name"], format!("@hyamero/hometop-{platform}"));
        assert_eq!(manifest["os"], serde_json::json!([os]), "{platform}");
        assert_eq!(manifest["cpu"], serde_json::json!([cpu]), "{platform}");
        assert_eq!(manifest["version"], env!("CARGO_PKG_VERSION"), "{platform}");
        assert_eq!(manifest["files"][0], binary_file(platform), "{platform}");
        assert!(
            dist.join(platform).join(binary_file(platform)).is_file(),
            "{platform}"
        );
    }
    for package in PLATFORMS.iter().chain(&["hometop"]) {
        let manifest = fs::read_to_string(dist.join(package).join("package.json")).unwrap();
        let manifest: serde_json::Value = serde_json::from_str(&manifest).unwrap();
        assert_eq!(
            manifest["repository"]["url"], "git+https://github.com/hyamero/hometop.git",
            "{package}"
        );
        let readme = fs::read_to_string(dist.join(package).join("README.md")).unwrap();
        let relative = [
            "](.github/",
            "\".github/",
            "](docs/",
            "](CONTRIBUTING.md)",
            "](LICENSE)",
        ];
        assert!(
            relative.iter().all(|link| !readme.contains(link))
                && readme.contains(
                    "](https://raw.githubusercontent.com/hyamero/hometop/main/.github/assets/"
                )
                && readme.contains(
                    "srcset=\"https://raw.githubusercontent.com/hyamero/hometop/main/.github/assets/"
                )
                && readme.contains("](https://github.com/hyamero/hometop/blob/main/docs/wallpapers.md)"),
            "{package} README keeps repo-relative images or links"
        );
    }
    let mut tarball_args = vec!["install".to_owned()];
    for package in PLATFORMS.iter().chain(&["hometop"]) {
        let json = run(npm(&dist.join(package), &cache).args([
            "pack",
            "--json",
            "--silent",
            "--pack-destination",
            &tarballs.display().to_string(),
        ]));
        let files = packed_files(&json);
        for notice in ["NOTICE", "THIRD_PARTY_NOTICES"] {
            assert!(
                files.iter().any(|file| file == notice),
                "{package} lacks {notice}: {files:?}"
            );
        }
        if *package == "hometop" || *package == host {
            tarball_args.push(tarballs.join(packed_filename(&json)).display().to_string());
        }
    }
    fs::write(project.join("package.json"), "{\"private\":true}").unwrap();
    run(npm(&project, &cache).args(&tarball_args).args([
        "--offline",
        "--no-audit",
        "--no-fund",
        "--ignore-scripts",
    ]));

    let version = run(npm(&project, &cache).args([
        "exec",
        "--offline",
        "--no",
        "hometop",
        "--",
        "--version",
    ]));
    assert_eq!(version, format!("{}\n", env!("CARGO_PKG_VERSION")));
}

#[test]
fn staging_refuses_an_unknown_platform() {
    let dist = std::env::temp_dir().join(format!("hometop-npm-bad-{}", std::process::id()));
    let _clean = TempDir(dist.clone());
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let output = Command::new("sh")
        .arg(root.join("scripts/stage-npm.sh"))
        .arg(&dist)
        .arg(format!("windows-x64={}", env!("CARGO_BIN_EXE_hometop")))
        .output()
        .expect("spawn");
    assert!(!output.status.success());
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("windows-x64"),
        "{output:?}"
    );
}

#[test]
fn staging_refuses_an_unsupported_windows_arch() {
    let dist = std::env::temp_dir().join(format!("hometop-npm-ia32-{}", std::process::id()));
    let _clean = TempDir(dist.clone());
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let output = Command::new("sh")
        .arg(root.join("scripts/stage-npm.sh"))
        .arg(&dist)
        .arg(format!("win32-ia32={}", env!("CARGO_BIN_EXE_hometop")))
        .output()
        .expect("spawn");
    assert!(!output.status.success());
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("win32-ia32"),
        "{output:?}"
    );
}

#[test]
fn launcher_resolves_the_exe_on_windows() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let temp =
        TempDir(std::env::temp_dir().join(format!("hometop-npm-win-{}", std::process::id())));
    let _ = fs::remove_dir_all(&temp.0);
    let dist = temp.0.join("dist");
    run(Command::new("sh")
        .arg(root.join("scripts/stage-npm.sh"))
        .arg(dist.display().to_string())
        .arg(format!("win32-x64={}", env!("CARGO_BIN_EXE_hometop"))));

    let installed = temp.0.join("node_modules/@hyamero/hometop-win32-x64");
    fs::create_dir_all(installed.join("bin")).unwrap();
    fs::copy(
        dist.join("win32-x64/package.json"),
        installed.join("package.json"),
    )
    .unwrap();
    fs::write(installed.join("bin/hometop.exe"), "").unwrap();
    let launcher = temp.0.join("node_modules/hometop/bin");
    fs::create_dir_all(&launcher).unwrap();
    fs::copy(
        dist.join("hometop/bin/hometop.js"),
        launcher.join("hometop.js"),
    )
    .unwrap();

    let script = "Object.defineProperty(process,'platform',{value:'win32'});\
        Object.defineProperty(process,'arch',{value:'x64'});\
        require('node:child_process').spawn=(binary)=>{console.log(binary);process.exit(0)};\
        require(process.argv[1])";
    let printed = run(Command::new("node")
        .args(["-e", script])
        .arg(launcher.join("hometop.js")));
    assert!(
        printed
            .trim_end()
            .ends_with("hometop-win32-x64/bin/hometop.exe")
            || printed
                .trim_end()
                .ends_with("hometop-win32-x64\\bin\\hometop.exe"),
        "{printed}"
    );
}

#[test]
fn npm_pack_output_reads_from_npm_11_and_12() {
    let npm_11 = r#"[{"filename":"a-1.0.0.tgz","files":[{"path":"NOTICE"}]}]"#;
    let npm_12 = r#"{"a":{"filename":"a-1.0.0.tgz","files":[{"path":"NOTICE"}]}}"#;
    for json in [npm_11, npm_12] {
        assert_eq!(packed_filename(json), "a-1.0.0.tgz", "{json}");
        assert_eq!(packed_files(json), ["NOTICE"], "{json}");
    }
}

#[test]
fn a_release_stops_on_a_staged_package_of_another_version() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let temp =
        TempDir(std::env::temp_dir().join(format!("hometop-npm-versions-{}", std::process::id())));
    let _ = fs::remove_dir_all(&temp.0);
    let tag = format!("v{}", env!("CARGO_PKG_VERSION"));
    let check = |staged_version: &str| {
        let package = temp.0.join("hometop");
        fs::create_dir_all(&package).unwrap();
        fs::write(
            package.join("package.json"),
            format!("{{\"version\":\"{staged_version}\"}}"),
        )
        .unwrap();
        Command::new("sh")
            .arg(root.join("scripts/check-versions.sh"))
            .arg(&tag)
            .arg(&temp.0)
            .output()
            .expect("spawn")
    };
    let agreeing = check(env!("CARGO_PKG_VERSION"));
    assert!(agreeing.status.success(), "{agreeing:?}");
    let stale = check("0.0.1");
    assert!(!stale.status.success(), "{stale:?}");
    assert!(
        String::from_utf8_lossy(&stale.stdout).contains("is 0.0.1 but Cargo.toml is"),
        "{stale:?}"
    );
}

/// Writes from a child `sh`, so no test thread forking meanwhile inherits the write handle and makes
/// running the script fail with ETXTBSY.
#[cfg(unix)]
fn write_executable(path: &Path, script: &str) {
    use std::io::Write;
    let mut sh = Command::new("/bin/sh")
        .args(["-c", "cat > \"$1\" && chmod 755 \"$1\"", "sh"])
        .arg(path)
        .stdin(std::process::Stdio::piped())
        .spawn()
        .expect("spawn sh");
    sh.stdin
        .take()
        .expect("sh stdin")
        .write_all(script.as_bytes())
        .expect("write script");
    assert!(sh.wait().expect("wait for sh").success(), "write {path:?}");
}

#[cfg(unix)]
#[test]
fn the_launcher_passes_term_hup_and_int_on_to_hometop() {
    use std::io::{BufRead, BufReader};
    use std::process::Stdio;

    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let temp =
        TempDir(std::env::temp_dir().join(format!("hometop-npm-signals-{}", std::process::id())));
    let _ = fs::remove_dir_all(&temp.0);
    let launcher = temp.0.join("node_modules/hometop/bin/hometop.js");
    fs::create_dir_all(launcher.parent().unwrap()).unwrap();
    fs::copy(root.join("npm/hometop/bin/hometop.js"), &launcher).unwrap();
    let caught = temp.0.join("caught");
    let stand_in = format!(
        "#!/bin/sh\n\
         for signal in TERM HUP INT; do trap \"echo $signal > '{}'; exit 0\" $signal; done\n\
         echo ready\n\
         i=0\n\
         while [ $i -lt 200 ]; do sleep 0.05; i=$((i + 1)); done\n",
        caught.display()
    );
    for platform in ["darwin-arm64", "darwin-x64", "linux-arm64", "linux-x64"] {
        let package = temp
            .0
            .join(format!("node_modules/@hyamero/hometop-{platform}"));
        fs::create_dir_all(package.join("bin")).unwrap();
        fs::write(package.join("package.json"), "{\"version\":\"0.0.0\"}").unwrap();
        write_executable(&package.join("bin/hometop"), &stand_in);
    }

    for (name, signal) in [
        ("TERM", libc::SIGTERM),
        ("HUP", libc::SIGHUP),
        ("INT", libc::SIGINT),
    ] {
        let _ = fs::remove_file(&caught);
        let mut node = Command::new("node")
            .arg(&launcher)
            .stdout(Stdio::piped())
            .spawn()
            .expect("node");
        let mut ready = String::new();
        BufReader::new(node.stdout.take().unwrap())
            .read_line(&mut ready)
            .unwrap();
        assert_eq!(ready, "ready\n");
        let pid = i32::try_from(node.id()).unwrap();
        assert_eq!(unsafe { libc::kill(pid, signal) }, 0);
        let status = node.wait().unwrap();
        assert_eq!(
            fs::read_to_string(&caught).ok().as_deref(),
            Some(format!("{name}\n").as_str()),
            "hometop never got SIG{name}"
        );
        assert!(status.success(), "SIG{name}: {status:?}");
    }
}
