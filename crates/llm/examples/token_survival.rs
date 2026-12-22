//! Spike 2: how often do models keep the markup tokens intact?
//!
//! IVEQ_API_KEY=... cargo run --release -p iveq-llm --example token_survival -- MODEL [MODEL...]
//! IVEQ_BASE_URL overrides the default (OpenCode, pay-as-you-go).
//! Suffixes on a model name: "+stored" sends [[TAG_01]] markers instead of <t1>;
//! "+thinking" turns on DeepSeek's thinking mode. IVEQ_ROUNDS sets the sample size.
//! The key is read from the environment and never printed.

use iveq_llm::{translate::*, wire::Wire};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    time::{Duration, Instant},
};

fn rounds() -> usize {
    std::env::var("IVEQ_ROUNDS").ok().and_then(|r| r.parse().ok()).unwrap_or(3)
}

/// Original sentences written for this test: light to heavy markup in each language.
const SAMPLES: &[(&str, &[&str])] = &[
    (
        "Japanese",
        &[
            "「[[TAG_01]]待て[[/TAG_01]]」と彼は言った。",
            "雨は[[TAG_01]]三日三晩[[/TAG_01]]降り続き、村の橋は[[TAG_02]]とうとう[[/TAG_02]]流された。",
            "古い手紙[[TAG_01/]]には、[[TAG_02]]祖母の[[TAG_03]]本当の[[/TAG_03]]名前[[/TAG_02]]が書かれていた。",
            "[[TAG_01/]]彼女は窓を閉め、[[TAG_02]]二度と[[/TAG_02]]振り返らなかった。[[TAG_03/]]",
            "「[[TAG_01]]兄さん[[/TAG_01]]、[[TAG_02]]それ[[/TAG_02]]は[[TAG_03]]私[[/TAG_03]]の[[TAG_04]]剣[[/TAG_04]]だ[[TAG_05/]]」",
            "一行目[[TAG_01/]]二行目[[TAG_02/]]三行目は[[TAG_03]]少し[[TAG_04/]]長い[[/TAG_03]]。",
            "誰もいない駅で、時計だけが動いていた。",
        ],
    ),
    (
        "Chinese",
        &[
            "“[[TAG_01]]别动[[/TAG_01]]，”老人低声说。",
            "他把[[TAG_01]]那封信[[/TAG_01]]烧了，却留下了[[TAG_02]]信封[[/TAG_02]][[TAG_03/]]。",
            "[[TAG_01]]山门[[TAG_02]]第七层[[/TAG_02]]弟子[[/TAG_01]]不得[[TAG_03]]私自[[/TAG_03]]下山。",
            "灯灭了。[[TAG_01/]]风从门缝里钻进来，[[TAG_02]]像一声叹息[[/TAG_02]]。",
            "[[TAG_01]]一[[/TAG_01]]、[[TAG_02]]二[[/TAG_02]]、[[TAG_03]]三[[/TAG_03]]，她[[TAG_04]]慢慢[[/TAG_04]]数着台阶[[TAG_05/]]。",
            "没有人知道那条河通向哪里。",
        ],
    ),
    (
        "Korean",
        &[
            "\"[[TAG_01]]기다려[[/TAG_01]],\" 그가 말했다.",
            "그녀는 [[TAG_01]]낡은 열쇠[[/TAG_01]]를 [[TAG_02]]끝내[[/TAG_02]] 버리지 못했다[[TAG_03/]].",
            "[[TAG_01]]검은 [[TAG_02]]숲[[/TAG_02]]의 주인[[/TAG_01]]은 겨울에만 [[TAG_03]]깨어난다[[/TAG_03]].",
            "문이 닫혔다.[[TAG_01/]]그리고 [[TAG_02]]아무 소리도[[/TAG_02]] 들리지 않았다.",
            "[[TAG_01]]형[[/TAG_01]]은 [[TAG_02]]바다[[/TAG_02]]를, [[TAG_03]]나[[/TAG_03]]는 [[TAG_04]]산[[/TAG_04]]을 골랐다[[TAG_05/]].",
            "마을에는 오래된 우물이 하나 있었다.",
        ],
    ),
];

fn main() {
    let key = std::env::var("IVEQ_API_KEY").unwrap_or_default();
    let base = std::env::var("IVEQ_BASE_URL").unwrap_or("https://opencode.ai/inference/openai/v1".into());
    let models: Vec<String> = std::env::args().skip(1).collect();
    if models.is_empty() || (key.is_empty() && !base.contains("localhost") && !base.contains("127.0.0.1")) {
        eprintln!("Set IVEQ_API_KEY and name at least one model.");
        std::process::exit(2);
    }
    let http = reqwest::blocking::Client::builder()
        .user_agent(concat!("iveq/", env!("CARGO_PKG_VERSION")))
        .timeout(Duration::from_secs(120))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .unwrap();
    println!(
        "{:<28}{:<10}{:<12}{:>6}{:>9}{:>9}{:>9}{:>8}",
        "model", "language", "output", "sent", "intact", "damaged", "missing", "sec"
    );
    // Models run side by side; each model's own requests stay sequential.
    std::thread::scope(|s| {
        for model in &models {
            let (http, key, base) = (&http, &key, &base);
            s.spawn(move || run(http, base, key, model));
        }
    });
}

fn run(http: &reqwest::blocking::Client, base: &str, key: &str, model: &str) {
    let mut mode = "json_schema";
    let (mut inp, mut out) = (0, 0);
    let mut problems: BTreeMap<String, usize> = BTreeMap::new();
    for (lang, texts) in SAMPLES {
        let sent: Vec<_> = texts
            .iter()
            .enumerate()
            .map(|(i, t)| SourceParagraph { id: iveq_types::paragraph_id(1, i as u32 + 1), text: t.to_string() })
            .collect();
        let (mut good, mut damaged, mut missing) = (0, 0, 0);
        let start = Instant::now();
        for _ in 0..rounds() {
            let reply = match ask(http, base, key, model, mode, &sent) {
                Err((400 | 422, _)) if mode == "json_schema" => {
                    mode = "json_mode";
                    ask(http, base, key, model, mode, &sent)
                }
                r => r,
            };
            let body = match reply {
                Ok(b) => b,
                Err((status, text)) => {
                    println!(
                        "{model:<28}{lang:<10}{mode:<12} request failed ({status}): {}",
                        text.chars().take(200).collect::<String>()
                    );
                    if matches!(status, 401..=404) {
                        return;
                    }
                    missing += sent.len();
                    continue;
                }
            };
            inp += body["usage"]["prompt_tokens"].as_u64().unwrap_or(0);
            out += body["usage"]["completion_tokens"].as_u64().unwrap_or(0);
            match check_reply(&sent, body["choices"][0]["message"]["content"].as_str().unwrap_or("")) {
                Ok(c) => {
                    good += c.good.len();
                    damaged += c.damaged.len();
                    missing += c.missing.len() + c.duplicated.len();
                    for (id, issues) in c.damaged {
                        *problems.entry(format!("{lang} {id}: {issues:?}")).or_default() += 1;
                    }
                }
                Err(e) => {
                    missing += sent.len();
                    *problems.entry(format!("{lang}: {e:?}")).or_default() += 1;
                }
            }
        }
        println!(
            "{model:<28}{lang:<10}{mode:<12}{:>6}{good:>9}{damaged:>9}{missing:>9}{:>8.1}",
            sent.len() * rounds(),
            start.elapsed().as_secs_f32() / rounds() as f32
        );
    }
    println!("{model:<28}used {inp} input and {out} output tokens");
    for (p, n) in problems {
        println!("    {n}x {p}");
    }
}

fn ask(
    http: &reqwest::blocking::Client,
    base: &str,
    key: &str,
    model: &str,
    mode: &str,
    sent: &[SourceParagraph],
) -> Result<Value, (u16, String)> {
    let format = match mode {
        "json_schema" => {
            json!({"type": "json_schema", "json_schema": {"name": "translation", "strict": true, "schema": reply_schema()}})
        }
        _ => json!({"type": "json_object"}),
    };
    let name = model.split('+').next().unwrap();
    let on = |flag: &str| model.split('+').skip(1).any(|f| f == flag);
    let wire = if on("stored") { Wire::Stored } else { Wire::Xml };
    let system = wire.encode(RULES);
    let encoded: Vec<_> =
        sent.iter().map(|p| SourceParagraph { id: p.id.clone(), text: wire.encode(&p.text) }).collect();
    let mut body = json!({
        "model": name,
        "messages": [
            {"role": "system", "content": system},
            {"role": "user", "content": json!({"translate": encoded}).to_string()},
        ],
        "response_format": format,
        "max_tokens": 8000,
    });
    if base.contains("api.deepseek.com") {
        body["thinking"] = json!({"type": if on("thinking") { "enabled" } else { "disabled" }});
    }
    let mut req = http.post(format!("{}/chat/completions", base.trim_end_matches('/'))).json(&body);
    if !key.is_empty() {
        req = req.bearer_auth(key)
    }
    let r = req.send().map_err(|e| (0, e.without_url().to_string()))?;
    let status = r.status().as_u16();
    let text = r.text().map_err(|e| (status, e.without_url().to_string()))?;
    if status != 200 {
        return Err((status, text));
    }
    let mut v: Value = serde_json::from_str(&text).map_err(|e| (status, e.to_string()))?;
    let content = &mut v["choices"][0]["message"]["content"];
    *content = wire.decode(content.as_str().unwrap_or("")).into();
    Ok(v)
}
