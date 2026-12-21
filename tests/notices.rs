use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::process::Command;

const TARGETS: [&str; 6] = [
    "aarch64-apple-darwin",
    "x86_64-apple-darwin",
    "aarch64-unknown-linux-musl",
    "x86_64-unknown-linux-musl",
    "x86_64-pc-windows-msvc",
    "aarch64-pc-windows-msvc",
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

fn target_cfgs(target: &str) -> BTreeSet<String> {
    let output = Command::new("rustc")
        .args(["--print", "cfg", "--target", target])
        .output()
        .expect("rustc --print cfg");
    String::from_utf8(output.stdout)
        .expect("utf8")
        .lines()
        .map(|line| line.replace('"', ""))
        .collect()
}

/// Splits `a, b(c, d), e` at the commas that sit outside parentheses.
fn split_args(args: &str) -> Vec<&str> {
    let (mut parts, mut depth, mut start) = (Vec::new(), 0, 0);
    for (i, c) in args.char_indices() {
        match c {
            '(' => depth += 1,
            ')' => depth -= 1,
            ',' if depth == 0 => {
                parts.push(args[start..i].trim());
                start = i + 1;
            }
            _ => {}
        }
    }
    parts.push(args[start..].trim());
    parts.retain(|part| !part.is_empty());
    parts
}

fn cfg_matches(expr: &str, target: &str, cfgs: &BTreeSet<String>) -> bool {
    let expr = expr.trim();
    let call = |name: &str| {
        expr.strip_prefix(name)
            .and_then(|rest| rest.strip_prefix('('))
            .and_then(|rest| rest.strip_suffix(')'))
    };
    if let Some(inner) = call("cfg") {
        cfg_matches(inner, target, cfgs)
    } else if let Some(inner) = call("all") {
        split_args(inner)
            .iter()
            .all(|part| cfg_matches(part, target, cfgs))
    } else if let Some(inner) = call("any") {
        split_args(inner)
            .iter()
            .any(|part| cfg_matches(part, target, cfgs))
    } else if let Some(inner) = call("not") {
        !cfg_matches(inner, target, cfgs)
    } else if expr.contains('(') {
        panic!("unsupported cfg expression {expr}")
    } else if expr.contains('=') || !expr.contains('-') {
        cfgs.contains(&expr.replace(" = ", "=").replace(['"', ' '], ""))
    } else {
        expr == target
    }
}

/// The crates `cargo about` lists: `hometop`'s normal dependency graph over every `TARGETS` entry
/// at once, an edge kept when its platform matches any of them.
fn generator_crates() -> BTreeSet<String> {
    let output = Command::new(env!("CARGO"))
        .args(["metadata", "--offline", "--format-version", "1"])
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .expect("cargo metadata");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let metadata: serde_json::Value = serde_json::from_slice(&output.stdout).expect("json");
    let names: BTreeMap<&str, String> = metadata["packages"]
        .as_array()
        .expect("packages")
        .iter()
        .map(|package| {
            let name = package["name"].as_str().expect("name");
            let version = package["version"].as_str().expect("version");
            (
                package["id"].as_str().expect("id"),
                format!("{name} {version}"),
            )
        })
        .collect();
    let targets: Vec<_> = TARGETS
        .iter()
        .map(|target| (*target, target_cfgs(target)))
        .collect();
    let edges: BTreeMap<&str, &Vec<serde_json::Value>> = metadata["resolve"]["nodes"]
        .as_array()
        .expect("nodes")
        .iter()
        .map(|node| {
            (
                node["id"].as_str().expect("id"),
                node["deps"].as_array().expect("deps"),
            )
        })
        .collect();
    let root = metadata["resolve"]["root"].as_str().expect("root");
    let mut seen = BTreeSet::from([root]);
    let mut pending = vec![root];
    while let Some(id) = pending.pop() {
        for dep in edges[id] {
            let kept = dep["dep_kinds"]
                .as_array()
                .expect("dep_kinds")
                .iter()
                .any(|kind| {
                    kind["kind"].is_null()
                        && kind["target"].as_str().is_none_or(|platform| {
                            targets
                                .iter()
                                .any(|(target, cfgs)| cfg_matches(platform, target, cfgs))
                        })
                });
            let pkg = dep["pkg"].as_str().expect("pkg");
            if kept && seen.insert(pkg) {
                pending.push(pkg);
            }
        }
    }
    seen.into_iter()
        .filter(|id| *id != root)
        .map(|id| names[id].clone())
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
    // cargo-about keeps an edge whose cfg matches any listed target, so a crate can be listed that no single binary links.
    let all = generator_crates();
    let stale: Vec<_> = listed.difference(&all).collect();
    assert!(
        stale.is_empty(),
        "crates in THIRD_PARTY_NOTICES that no listed target's build reaches any more, regenerate it: {stale:?}"
    );
}
