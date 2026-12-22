//! Stands in for llama.cpp's `llama-server` in tests. Never part of a release.
//! It takes the same options, lists a graphics card and answers like a small model.
//! A model file containing the word `broken` makes it stop at once.

#[path = "../tests/support/mod.rs"]
#[allow(dead_code)]
mod support;

use std::time::{Duration, Instant};
use support::{chat_reply, read, respond, serve};

#[tokio::main]
async fn main() {
    let a: Vec<String> = std::env::args().collect();
    if a.contains(&"--list-devices".into()) {
        println!("Available devices:\n  Vulkan0: NVIDIA GeForce RTX 3060 (12288 MiB, 11500 MiB free)");
        return;
    }
    let option = |name: &str| a[a.iter().position(|x| x == name).unwrap() + 1].clone();
    let model = std::fs::read(option("--model")).unwrap();
    if model.windows(6).any(|w| w == b"broken") {
        eprintln!("error: failed to load model");
        std::process::exit(1);
    }
    let key = std::env::var("LLAMA_API_KEY").unwrap();
    let begun = Instant::now();
    serve(option("--port").parse().unwrap(), move |mut s| {
        let key = key.clone();
        async move {
            let Some(r) = read(&mut s).await else { return };
            if r.head.starts_with("GET /health") {
                let status = if begun.elapsed() < Duration::from_millis(400) { 503 } else { 200 };
                return respond(&mut s, status, "", b"{}").await;
            }
            if !r.head.contains(&format!("Bearer {key}")) {
                return respond(&mut s, 401, "", b"{}").await;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
            respond(&mut s, 200, "", chat_reply(&r.body).to_string().as_bytes()).await;
        }
    })
    .await;
    std::future::pending().await
}
