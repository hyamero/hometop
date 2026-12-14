#![cfg(target_os = "macos")]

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
    let mut command = Command::new("npm");
    command.current_dir(dir).env("npm_config_cache", cache);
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
        .args([&dist.display().to_string(), binary, binary]));

    let host = if cfg!(target_arch = "aarch64") {
        "darwin-arm64"
    } else {
        "darwin-x64"
    };
    for package in ["darwin-arm64", "darwin-x64", "hometop"] {
        let manifest = fs::read_to_string(dist.join(package).join("package.json")).unwrap();
        let manifest: serde_json::Value = serde_json::from_str(&manifest).unwrap();
        assert_eq!(
            manifest["repository"]["url"], "git+https://github.com/hyamero/hometop.git",
            "{package}"
        );
    }
    let mut tarball_args = vec!["install".to_owned()];
    for package in ["darwin-arm64", "darwin-x64", "hometop"] {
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
        if package == "hometop" || package == host {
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
