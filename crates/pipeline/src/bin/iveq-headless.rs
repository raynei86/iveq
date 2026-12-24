//! Translates one book without the app, for testing.
//!
//! iveq-headless INPUT OUTPUT.epub ja|zh|ko [--mock MILLISECONDS] [--stop-after-first]
//!               [--limit DOLLARS] [--no-critic] [--earlier VOLUME.txt,...] [--approve-names]
//!               [--into zh-Hans]
//!
//! `--earlier` adds earlier volumes, in the language of the translation. The run stops once their names
//! are matched and prints them; `--approve-names` approves them all and goes on.
//!
//! Progress is kept in OUTPUT.iveq; run it again to continue. Without `--mock` it
//! uses IVEQ_BASE_URL and IVEQ_API_KEY, and IVEQ_MODEL if set.

use iveq_ingest::book::{TextRules, import_epub, import_html, import_text};
use iveq_llm::{
    client::HttpChat,
    cost::{Price, known_price},
    models,
};
use iveq_pipeline::{
    Engine, Outcome, Settings, StageModel,
    book::{ExportMode, export_book, save_new},
    mock::Mock,
    series,
};
use iveq_store::{Store, repo, series as volumes};
use iveq_types::*;
use std::{path::Path, sync::Arc, time::Duration};
use tokio_util::sync::CancellationToken;

type AnyError = Box<dyn std::error::Error>;

#[tokio::main]
async fn main() -> Result<(), AnyError> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let option = |name: &str| args.iter().position(|a| a == name).and_then(|i| args.get(i + 1));
    let flag = |name: &str| args.iter().any(|a| a == name);
    let [input, output, lang] = args.get(..3).ok_or("usage: INPUT OUTPUT.epub ja|zh|ko [options]")? else {
        unreachable!()
    };
    let (input, output, lang) = (Path::new(input), Path::new(output), lang.parse::<SourceLang>()?);

    let into = option("--into").map_or(Ok(TargetLang::En), |t| t.parse())?;
    if !into.suits(lang) {
        return Err("a Chinese book cannot be translated into Chinese".into());
    }

    let store = Store::open(&output.with_extension("iveq"))?;
    if store.read(|db| Ok(db.query_row("SELECT count(*) FROM projects", [], |r| r.get::<_, u32>(0))?))? == 0 {
        let bytes = std::fs::read(input)?;
        let name = input.file_stem().unwrap_or_default().to_string_lossy();
        let folder = input.parent().unwrap_or(Path::new("")).to_path_buf();
        let book = match input.extension().and_then(|e| e.to_str()) {
            Some("epub") => import_epub(bytes)?,
            Some("txt") => import_text(&bytes, &name, &TextRules::default())?,
            _ => import_html(bytes, &name, &|p| {
                let safe = Path::new(p).components().all(|c| matches!(c, std::path::Component::Normal(_)));
                safe.then(|| std::fs::read(folder.join(p)).ok())?
            })?,
        };
        let left_out: Vec<u32> =
            (0..).zip(&book.chapters).filter(|(_, c)| c.left_out.is_some()).map(|(n, _)| n).collect();
        if !left_out.is_empty() {
            println!("{} page(s) are not part of the story and stay in the original language", left_out.len());
        }
        save_new(&store, "book", (lang, into), book, &left_out).await?;
        let mut earlier = vec![];
        for path in option("--earlier").iter().flat_map(|o| o.split(',')) {
            let title = Path::new(path).file_stem().unwrap_or_default().to_string_lossy();
            let book = import_text(&std::fs::read(path)?, &title, &TextRules::default())?;
            earlier.push(series::volume(&book, into).map_err(|e| format!("{title} cannot be used: {e:?}"))?);
        }
        if !earlier.is_empty() {
            series::set_volumes(&store, earlier).await?;
        }
    }

    let mock = option("--mock").map(|ms| ms.parse()).transpose()?.map(Duration::from_millis);
    let translator = match mock {
        Some(delay) => StageModel {
            chat: Arc::new(Mock { delay, imperfect: true, ..Mock::default() }),
            model: "mock".into(),
            thinking: false,
            temperature: None,
            price: None,
        },
        None => {
            let url = std::env::var("IVEQ_BASE_URL")?;
            let kind = match &url {
                u if u.contains("deepseek.com") => ProviderKind::Deepseek,
                u if u.contains("opencode.ai/inference/go") => ProviderKind::OpencodeGo,
                u if u.contains("opencode.ai") => ProviderKind::Opencode,
                u if u.contains(":11434") => ProviderKind::Ollama,
                _ => ProviderKind::OpenaiCompatible,
            };
            let opencode = matches!(kind, ProviderKind::Opencode | ProviderKind::OpencodeGo);
            let default = if opencode { "deepseek-v4.1-flash" } else { "deepseek-flash" };
            let model = std::env::var("IVEQ_MODEL").unwrap_or_else(|_| default.into());
            // OpenCode publishes its prices with its model list; `--limit` needs them.
            let price = if opencode {
                let listed = models::list(kind, &url, None).await?.into_iter().find(|m| m.id == model);
                listed.and_then(|m| {
                    Some(Price {
                        input: m.input_price?,
                        cached: m.cached_price?,
                        output: m.output_price?,
                        deepseek_peak: 1.0,
                    })
                })
            } else {
                known_price(kind, &model)
            };
            if price.is_none() && option("--limit").is_some() {
                return Err(format!("no price is known for {model}, so --limit cannot work").into());
            }
            StageModel {
                price,
                chat: Arc::new(HttpChat::new(kind, &url, std::env::var("IVEQ_API_KEY").ok())?),
                model,
                thinking: false,
                temperature: None,
            }
        }
    };
    let mut settings = Settings::new(translator);
    let waiting = store.read(volumes::waiting)?;
    let stop = flag("--stop-after-first");
    settings.pause_after_first_chapter = stop || waiting;
    if let Some(limit) = option("--limit") {
        settings.spending_limit_micros = Some((limit.parse::<f64>()? * 1e6) as i64);
    }
    if flag("--no-critic") {
        settings.critic = None;
    }

    let cancel = CancellationToken::new();
    let new_engine = |settings| {
        Engine::new(store.clone(), settings, cancel.clone(), |e| {
            if let AppEvent::JobProgress { done, total, .. } = e {
                eprintln!("{done}/{total}");
            }
        })
    };
    let mut outcome = new_engine(settings.clone()).run().await?;
    if matches!(outcome, Outcome::Paused(PauseReason::SeriesReview, _)) {
        let (matches, lore) = store.read(|db| Ok((volumes::matches(db)?, repo::lore(db)?)))?;
        for m in &matches {
            let Some(l) = lore.iter().find(|l| l.id == m.entry_id) else { continue };
            let options: Vec<&str> = m.options.iter().map(|o| o.name.as_str()).collect();
            println!("{} {} = {}", if m.sure { "sure  " } else { "unsure" }, l.source_term, options.join(" / "));
        }
        if flag("--approve-names") {
            let ids: Vec<String> = matches.into_iter().map(|m| m.entry_id).collect();
            store.write(move |tx| ids.iter().try_for_each(|id| repo::review_lore(tx, id, true))).await?;
            settings.pause_after_first_chapter = stop;
            outcome = new_engine(settings).run().await?;
        }
    } else if waiting && !stop && matches!(outcome, Outcome::Paused(PauseReason::QuestionsAfterChapterOne, _)) {
        // No names matched, so the only pause was one nobody asked for.
        settings.pause_after_first_chapter = false;
        outcome = new_engine(settings).run().await?;
    }
    let (spent, uncertain) = store.read(|db| Ok((repo::spent(db)?, repo::uncertain(db)?.len())))?;
    println!("{outcome:?}; ${:.4} so far; {uncertain} uncertain remarks", spent as f64 / 1e6);
    if outcome == (Outcome::Finished { failed: 0 }) {
        std::fs::write(output, export_book(&store, ExportMode::AcceptAsReader, true, None).await?)?;
        println!("wrote {}", output.display());
        return Ok(());
    }
    std::process::exit(3)
}
