use dotenvy::dotenv;
use std::collections::VecDeque;
use std::env;
use std::fs;
use std::io::{self, Write};
use std::path::Path;
use std::process::Command;
use std::thread;
use std::time::{Duration, SystemTime};

mod llm;
mod app;
mod ui;
mod tui;
mod tools;

use crate::llm::LLMProvider;

struct TPMLimiter {
    max_tpm: u32,
    min_interval: Duration,
    token_usage: VecDeque<(SystemTime, u32)>,
    last_request: Option<SystemTime>,
    total_tokens_used: u32,
}

impl TPMLimiter {
    fn new(max_tpm: u32, min_interval_secs: u64) -> Self {
        Self {
            max_tpm,
            min_interval: Duration::from_secs(min_interval_secs),
            token_usage: VecDeque::new(),
            last_request: None,
            total_tokens_used: 0,
        }
    }

    fn get_current_tpm(&self) -> u32 {
        let now = SystemTime::now();
        let one_minute_ago = now - Duration::from_secs(60);

        self.token_usage
            .iter()
            .filter(|(time, _)| *time >= one_minute_ago)
            .map(|(_, tokens)| tokens)
            .sum()
    }

    fn add_token_usage(&mut self, tokens: u32) {
        let now = SystemTime::now();
        self.token_usage.push_back((now, tokens));
        self.total_tokens_used += tokens;

        // Clean old entries
        let one_minute_ago = now - Duration::from_secs(60);
        while let Some((time, _)) = self.token_usage.front() {
            if *time < one_minute_ago {
                self.token_usage.pop_front();
            } else {
                break;
            }
        }
    }

    fn wait_if_needed(&mut self) {
        let now = SystemTime::now();

        // First, enforce minimum interval between requests
        if let Some(last_req) = self.last_request {
            if let Ok(elapsed) = last_req.elapsed() {
                if elapsed < self.min_interval {
                    let wait_time = self.min_interval - elapsed;
                    println!(
                        "[RATE LIMIT] Minimum {} second interval",
                        self.min_interval.as_secs()
                    );
                    thread::sleep(wait_time);
                }
            }
        }

        // Check TPM limit
        let current_tpm = self.get_current_tpm();

        // If we're at the limit, wait
        if current_tpm >= self.max_tpm {
            if let Some((oldest_time, _)) = self.token_usage.front() {
                if let Ok(elapsed) = oldest_time.elapsed() {
                    if elapsed < Duration::from_secs(60) {
                        let wait_time =
                            Duration::from_secs(60) - elapsed + Duration::from_millis(100);
                        println!(
                            "[TPM LIMIT] {}/{} tokens, waiting...",
                            current_tpm, self.max_tpm
                        );
                        thread::sleep(wait_time);
                    }
                }
            }
        }

        self.last_request = Some(now);
    }
}

fn count_tokens(text: &str) -> u32 {
    (text.len() / 4) as u32
}

fn filter_thinking_tokens(text: &str) -> String {
    text.replace("<|start|>assistant<|channel|>", "")
        .replace("<|message|>", "")
        .replace("<|end|>", "")
        .trim()
        .to_string()
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    dotenv().ok();

    println!("=== RUST CODE AGENT (TUI MODE) ===");
    println!("Launching UI...");

    tui::run_app().await?;

    Ok(())
    }
