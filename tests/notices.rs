use std::collections::BTreeSet;
use std::path::Path;
use std::process::Command;

const TARGETS: [&str; 4] = [
    "aarch64-apple-darwin",
    "x86_64-apple-darwin",
    "aarch64-unknown-linux-musl",
    "x86_64-unknown-linux-musl",
];

/// Every crate the binary is built from on `target`, as `name version`: the normal dependencies of
/// the `hometop` package, which is what `about.toml` asks `cargo about` to list. `cargo metadata`
/// would also count crates that only the xtask's features switch on.
fn linked_crates(target: &str) -> BTreeSet<String> {
    let output = Command::new(env!("CARGO"))
        .args([
            "tree",
            "-p",
            "hometop",
            "--offline",
            "--edges",
            "normal",
            "--prefix",
            "none",
            "--format",
            "{p}",
            "--target",
            target,
        ])
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .expect("cargo tree");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout)
        .expect("utf8")
        .lines()
        .filter_map(|line| {
            let mut words = line.split(' ');
            let (name, version) = (words.next()?, words.next()?.strip_prefix('v')?);
            Some(format!("{name} {version}"))
        })
        .filter(|entry| !entry.starts_with("hometop "))
        .collect()
}

/// The `name version` of each `  * name version (url)` line under a "Used by:" heading.
fn listed_crates(notices: &str) -> BTreeSet<String> {
    notices
        .lines()
        .filter_map(|line| line.strip_prefix("  * "))
        .filter_map(|entry| {
            let mut words = entry.split(' ');
            let (name, version) = (words.next()?, words.next()?);
            version
                .starts_with(|c: char| c.is_ascii_digit())
                .then(|| format!("{name} {version}"))
        })
        .collect()
}

#[test]
fn third_party_notices_list_every_crate_in_the_binary() {
    let notices =
        std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("THIRD_PARTY_NOTICES"))
            .expect("THIRD_PARTY_NOTICES");
    let listed = listed_crates(&notices);
    for target in TARGETS {
        let linked = linked_crates(target);
        let missing: Vec<_> = linked.difference(&listed).collect();
        assert!(
            missing.is_empty(),
            "{target}: crates missing from THIRD_PARTY_NOTICES, run `cargo about generate about.hbs -o THIRD_PARTY_NOTICES`: {missing:?}"
        );
    }
    let all: BTreeSet<_> = TARGETS
        .iter()
        .flat_map(|target| linked_crates(target))
        .collect();
    let stale: Vec<_> = listed.difference(&all).collect();
    assert!(
        stale.is_empty(),
        "crates in THIRD_PARTY_NOTICES that the binary no longer links, regenerate it: {stale:?}"
    );
}
