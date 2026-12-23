//! Prints the prompts for Japanese to English as JSON, so the scripts in evals/
//! test what the app really sends.

use iveq_llm::wire::Wire;
use iveq_pipeline::prompt::{critic, default_style, translator_system};
use iveq_types::{SourceLang, TargetLang};

fn main() {
    let (lang, target) = (SourceLang::Ja, TargetLang::En);
    let translator = translator_system(&default_style(lang, target), lang, target, Wire::Xml);
    println!("{}", serde_json::json!({"translator": translator, "critic": critic(target)}));
}
