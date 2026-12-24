//! Which models a provider offers, and what they cost.

use crate::{
    client::{LlmError, classify, connection},
    cost::known_price,
};
use iveq_types::{ModelInfo, ProviderKind};
use serde_json::Value;
use std::time::Duration;

/// Public, and needs no key.
const OPENCODE_LIST: &str = "https://opencode.ai/zen/v1/models";
const OPENCODE_GO_LIST: &str = "https://opencode.ai/inference/go/openai/v1/models";

pub async fn list(kind: ProviderKind, base_url: &str, key: Option<&str>) -> Result<Vec<ModelInfo>, LlmError> {
    let (http, base) = connection(base_url)?;
    let public = matches!(kind, ProviderKind::Opencode | ProviderKind::OpencodeGo);
    let url = match kind {
        ProviderKind::Opencode => OPENCODE_LIST.into(),
        ProviderKind::OpencodeGo => OPENCODE_GO_LIST.into(),
        ProviderKind::Ollama => format!("{base}/api/tags"),
        _ => format!("{base}/models"),
    };
    let mut get = http.get(url).timeout(Duration::from_secs(30));
    if let Some(k) = key.filter(|_| !public) {
        get = get.bearer_auth(k);
    }
    let gone = |e: reqwest::Error| LlmError::Unreachable(e.without_url().to_string());
    let res = get.send().await.map_err(gone)?;
    let status = res.status().as_u16();
    let text = res.text().await.map_err(gone)?;
    if status != 200 {
        return Err(classify(status, &text, None));
    }
    let v: Value = serde_json::from_str(&text).map_err(|_| LlmError::Unreachable("the reply was not JSON".into()))?;
    Ok(parse(kind, &v))
}

fn parse(kind: ProviderKind, v: &Value) -> Vec<ModelInfo> {
    let items = v["data"].as_array().or(v["models"].as_array()).cloned().unwrap_or_default();
    let mut out: Vec<ModelInfo> = items
        .iter()
        .filter_map(|m| match kind {
            ProviderKind::Opencode | ProviderKind::OpencodeGo => opencode(m),
            _ => plain(kind, m),
        })
        .collect();
    // Recommended first, then the cheapest; unusable ones last.
    out.sort_by(|a, b| {
        let price = |m: &ModelInfo| m.output_price.unwrap_or(f64::MAX);
        (!a.recommended, !a.usable).cmp(&(!b.recommended, !b.usable)).then(price(a).total_cmp(&price(b)))
    });
    out
}

fn plain(kind: ProviderKind, m: &Value) -> Option<ModelInfo> {
    let id = m["id"].as_str().or(m["name"].as_str())?.to_string();
    let price = known_price(kind, &id);
    Some(ModelInfo {
        name: id.clone(),
        input_price: price.map(|p| p.input),
        cached_price: price.map(|p| p.cached),
        output_price: price.map(|p| p.output),
        peak_factor: price.map(|p| p.deepseek_peak).filter(|f| *f > 1.0),
        context_tokens: None,
        usable: true,
        unusable_reason: None,
        recommended: kind == ProviderKind::Deepseek && id == "deepseek-flash",
        id,
    })
}

fn opencode(m: &Value) -> Option<ModelInfo> {
    let writes_text = m["modalities"]["output"].as_array().is_some_and(|o| o.iter().any(|x| x == "text"));
    if m["type"] != "chat" || !writes_text {
        return None;
    }
    let id = m["id"].as_str()?.to_string();
    let cost = &m["cost"]["text"];
    let (input, output) = (cost["input"]["price"].as_f64(), cost["output"]["price"].as_f64());
    let context = m["limit"]["context"].as_u64().map(|n| n as u32);
    let reason = if output == Some(0.0) {
        Some("Free models only work inside the OpenCode app.")
    } else if context.is_some_and(|c| c < 32_000) {
        Some("This model's context length is too short.")
    } else {
        None
    };
    // Batch prices do not apply to us; other factors depend on date or time of day.
    let factors = m["cost"]["multipliers"].as_array().into_iter().flatten();
    let peak =
        factors.filter(|x| x["when"]["batch"].is_null()).filter_map(|x| x["factor"].as_f64()).fold(1.0, f64::max);
    Some(ModelInfo {
        name: m["name"].as_str().unwrap_or(&id).into(),
        input_price: input,
        cached_price: cost["input"]["cache"]["read"].as_f64().or(input),
        output_price: output,
        peak_factor: (peak > 1.0).then_some(peak),
        context_tokens: context,
        usable: reason.is_none(),
        unusable_reason: reason.map(Into::into),
        // The family measured in docs/spikes.
        recommended: id == "deepseek-v4.1-flash",
        id,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn opencode_models_are_sorted_and_explained() {
        let m = |id: &str, kind: &str, price: f64| {
            json!({"id": id, "type": kind, "modalities": {"output": ["text"]}, "limit": {"context": 200000},
            "cost": {"text": {"input": {"price": price}, "output": {"price": price}}, "multipliers": [{"when": {"batch": {"equals": true}}, "factor": 9}, {"when": {"date": {}}, "factor": 2}]}})
        };
        let v = json!({"data": [m("free", "chat", 0.0), m("big", "chat", 5.0), m("deepseek-v4.1-flash", "chat", 1.0), m("pic", "image", 1.0), m("small", "chat", 0.2)]});
        let list = parse(ProviderKind::Opencode, &v);
        assert_eq!(
            list.iter().map(|m| m.id.as_str()).collect::<Vec<_>>(),
            ["deepseek-v4.1-flash", "small", "big", "free"]
        );
        assert!(!list[3].usable && list[3].unusable_reason.is_some());
        assert_eq!(list[1].peak_factor, Some(2.0));
        assert_eq!(parse(ProviderKind::OpencodeGo, &v), list);
    }

    #[test]
    fn simple_lists_use_known_prices() {
        let list = parse(ProviderKind::Deepseek, &json!({"data": [{"id": "x"}, {"id": "deepseek-flash"}]}));
        assert!(list[0].recommended && list[0].output_price == Some(0.6) && list[1].output_price.is_none());
        assert_eq!(parse(ProviderKind::Ollama, &json!({"models": [{"name": "qwen3:8b"}]}))[0].id, "qwen3:8b");
    }
}
