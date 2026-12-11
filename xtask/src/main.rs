//! Maintenance tasks: `cargo xtask update-prices`.

use icu_collator::Collator;
use icu_collator::options::CollatorOptions;
use serde_json::{Map, Value};
use std::cmp::Ordering;
use std::path::Path;
use std::process::ExitCode;
use ureq::tls::{RootCerts, TlsConfig, TlsProvider};

const SOURCE: &str =
    "https://raw.githubusercontent.com/BerriAI/litellm/main/model_prices_and_context_window.json";
const PROVIDERS: [&str; 3] = ["anthropic", "openai", "gemini"];

fn main() -> ExitCode {
    match std::env::args().nth(1).as_deref() {
        Some("update-prices") => match update_prices() {
            Ok(count) => {
                println!("wrote {count} prices");
                ExitCode::SUCCESS
            }
            Err(error) => {
                eprintln!("update-prices: {error}");
                ExitCode::FAILURE
            }
        },
        _ => {
            eprintln!("usage: cargo xtask update-prices");
            ExitCode::FAILURE
        }
    }
}

fn fetch(url: &str) -> Result<String, String> {
    let tls = TlsConfig::builder()
        .provider(TlsProvider::NativeTls)
        .root_certs(RootCerts::PlatformVerifier)
        .build();
    let agent = ureq::Agent::config_builder()
        .tls_config(tls)
        .build()
        .new_agent();
    let mut response = agent
        .get(url)
        .call()
        .map_err(|error| format!("{url}: {error}"))?;
    response
        .body_mut()
        .with_config()
        .limit(256 * 1024 * 1024)
        .read_to_string()
        .map_err(|error| format!("{url}: {error}"))
}

/// `model.replace(/^[a-z_]+\//, "")`.
fn without_provider(model: &str) -> &str {
    match model.find('/') {
        Some(slash)
            if slash > 0
                && model[..slash]
                    .bytes()
                    .all(|byte| byte.is_ascii_lowercase() || byte == b'_') =>
        {
            &model[slash + 1..]
        }
        _ => model,
    }
}

/// A defined price field, which must be a number to land in the table.
fn price_field(
    entry: &Map<String, Value>,
    model: &str,
    field: &str,
) -> Result<Option<f64>, String> {
    match entry.get(field) {
        None | Some(Value::Null) => Ok(None),
        Some(value) => value
            .as_f64()
            .map(Some)
            .ok_or_else(|| format!("{model}: {field} is not a number")),
    }
}

/// The same filtering as 0.1.0's `scripts/update-prices.ts`: chat models of the three providers with input and
/// output prices, unprefixed names before prefixed ones and each name kept once, in `localeCompare` order.
fn select(
    table: &Map<String, Value>,
    collator: &impl Fn(&str, &str) -> Ordering,
) -> Result<Vec<(String, [f64; 4])>, String> {
    let is_prefixed = |model: &str| without_provider(model) != model;
    let mut ordered: Vec<(&String, &Value)> = table.iter().collect();
    ordered.sort_by(|(a, _), (b, _)| {
        is_prefixed(a)
            .cmp(&is_prefixed(b))
            .then_with(|| collator(a, b))
    });

    let mut prices: Vec<(String, [f64; 4])> = Vec::new();
    for (model, entry) in ordered {
        let Some(entry) = entry.as_object() else {
            continue;
        };
        let provider = entry
            .get("litellm_provider")
            .and_then(Value::as_str)
            .unwrap_or("");
        if entry.get("mode").and_then(Value::as_str) != Some("chat")
            || !PROVIDERS.contains(&provider)
        {
            continue;
        }
        if !entry.contains_key("input_cost_per_token")
            || !entry.contains_key("output_cost_per_token")
        {
            continue;
        }
        let key = without_provider(model);
        if prices.iter().any(|(name, _)| name == key) {
            continue;
        }
        let input = price_field(entry, model, "input_cost_per_token")?
            .ok_or_else(|| format!("{model}: input_cost_per_token is null"))?;
        let output = price_field(entry, model, "output_cost_per_token")?
            .ok_or_else(|| format!("{model}: output_cost_per_token is null"))?;
        let cache_write =
            price_field(entry, model, "cache_creation_input_token_cost")?.unwrap_or(input);
        let cache_read = price_field(entry, model, "cache_read_input_token_cost")?.unwrap_or(input);
        prices.push((key.to_string(), [input, output, cache_write, cache_read]));
    }
    prices.sort_by(|(a, _), (b, _)| collator(a, b));
    Ok(prices)
}

/// One model per line, numbers written as JavaScript writes them, so a regenerated file diffs cleanly.
fn render(prices: &[(String, [f64; 4])]) -> String {
    let number = |n: f64| ryu_js::Buffer::new().format(n).to_string();
    let lines: Vec<String> = prices
        .iter()
        .map(|(model, [input, output, cache_write, cache_read])| {
            format!(
                "  {}: {{\"input\":{},\"output\":{},\"cacheWrite\":{},\"cacheRead\":{}}}",
                Value::String(model.clone()),
                number(*input),
                number(*output),
                number(*cache_write),
                number(*cache_read)
            )
        })
        .collect();
    format!("{{\n{}\n}}\n", lines.join(",\n"))
}

fn update_prices() -> Result<usize, String> {
    let table: Map<String, Value> =
        serde_json::from_str(&fetch(SOURCE)?).map_err(|error| format!("{SOURCE}: {error}"))?;
    let collator = Collator::try_new(Default::default(), CollatorOptions::default())
        .map_err(|error| error.to_string())?;
    let prices = select(&table, &|a, b| collator.compare(a, b))?;
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../data/prices.json");
    std::fs::write(&path, render(&prices))
        .map_err(|error| format!("{}: {error}", path.display()))?;
    Ok(prices.len())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn entry(provider: &str, input: f64) -> Value {
        json!({ "mode": "chat", "litellm_provider": provider, "input_cost_per_token": input, "output_cost_per_token": input * 2.0 })
    }

    #[test]
    fn selects_like_the_0_1_0_script() {
        let mut table = Map::new();
        table.insert("anthropic/claude-x".into(), entry("anthropic", 9.0));
        table.insert("claude-x".into(), entry("anthropic", 1.0));
        table.insert("Claude-y".into(), entry("anthropic", 2.0));
        table.insert("o9".into(), json!({ "mode": "chat", "litellm_provider": "openai", "input_cost_per_token": 3e-7, "output_cost_per_token": 0.000005, "cache_read_input_token_cost": null }));
        table.insert("embed".into(), json!({ "mode": "embedding", "litellm_provider": "openai", "input_cost_per_token": 1.0, "output_cost_per_token": 1.0 }));
        table.insert("mistral/m".into(), entry("mistral", 1.0));
        table.insert("Vertex/claude-z".into(), entry("anthropic", 4.0));
        table.insert(
            "no-output".into(),
            json!({ "mode": "chat", "litellm_provider": "openai", "input_cost_per_token": 1.0 }),
        );
        let collator = Collator::try_new(Default::default(), CollatorOptions::default())
            .expect("root collation");
        let prices = select(&table, &|a, b| collator.compare(a, b)).expect("select");
        assert_eq!(
            render(&prices),
            "{\n  \"claude-x\": {\"input\":1,\"output\":2,\"cacheWrite\":1,\"cacheRead\":1},\n  \"Claude-y\": {\"input\":2,\"output\":4,\"cacheWrite\":2,\"cacheRead\":2},\n  \"o9\": {\"input\":3e-7,\"output\":0.000005,\"cacheWrite\":3e-7,\"cacheRead\":3e-7},\n  \"Vertex/claude-z\": {\"input\":4,\"output\":8,\"cacheWrite\":4,\"cacheRead\":4}\n}\n"
        );
    }
}
