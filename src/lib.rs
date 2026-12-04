//! botcoder — General Bots Vibe CLI library.

pub mod app;
pub mod approval;
pub mod attach;
pub mod automation;
pub mod browser;
pub mod cli;
pub mod commands;
pub mod compaction;
pub mod config;
pub mod format;
pub mod frontmatter;
pub mod git;
pub mod headless;
pub mod keybind;
pub mod llm;
pub mod lsp;
pub mod mcp;
pub mod mission;
pub mod mode;
pub mod permissions;
pub mod plugins;
pub mod prompt;
pub mod providers;
pub mod reload;
pub mod routing;
pub mod server;
pub mod session;
pub mod skills;
pub mod snapshot;
pub mod subagents;
pub mod team;
pub mod testrunner;
pub mod theme;
pub mod tools;
pub mod tui;
pub mod ui;
pub mod usage;
pub mod websearch;

use std::error::Error;

/// Shared entry point for both binaries.
pub async fn run_cli() -> Result<(), Box<dyn Error>> {
    dotenvy::dotenv().ok();

    let options = match cli::parse(std::env::args().skip(1)) {
        Ok(options) => options,
        Err(error) => {
            eprintln!("error: {error}\n\n{}", cli::USAGE);
            std::process::exit(2);
        }
    };

    if options.help {
        print!("{}", cli::USAGE);
        return Ok(());
    }
    if options.version {
        println!("{}", cli::version_line());
        return Ok(());
    }

    let mut config = config::Config::load();

    if let Some(project) = &options.project {
        config.project_root = project.clone();
    }
    if let Some(provider) = &options.provider {
        if !config.set_active(provider) {
            eprintln!(
                "warning: unknown provider `{provider}`; available: {}",
                config.provider_names().join(", ")
            );
        }
    }

    if options.serve {
        return server::serve(config, &options).await;
    }

    if let Some(action) = options.config_action.clone() {
        handle_config(&config, &action, options.config_key.as_deref())?;
        return Ok(());
    }

    if let Some(action) = options.automate.clone() {
        headless::handle_automate(
            &config,
            &action,
            options.name.as_deref(),
            options.every.as_deref(),
            options.prompt.as_deref(),
            options.auto_approve,
        )
        .await?;
        return Ok(());
    }

    if options.run {
        let goal = options
            .goal
            .clone()
            .ok_or("run requires --goal <definition of done>")?;
        headless::run_mission(
            &config,
            &goal,
            options.max_turns.unwrap_or(20),
            options.judge_model.as_deref(),
            options.auto_approve,
        )
        .await?;
        return Ok(());
    }

    if options.daemon {
        headless::run_daemon(&config, options.auto_approve).await?;
        return Ok(());
    }

    if options.list_providers {
        println!("{}", providers::render());
        return Ok(());
    }

    if options.list_sessions {
        let store = session::SessionStore::default_store();
        let sessions = store.list();
        if sessions.is_empty() {
            println!("no saved sessions");
        }
        for meta in sessions {
            let id = &meta.id[..8.min(meta.id.len())];
            println!("{id}  {}  {}  {}", meta.updated_at, meta.model, meta.title);
        }
        return Ok(());
    }

    tui::run_app(config, options).await
}
fn handle_config(config: &config::Config, action: &str, key: Option<&str>) -> Result<(), String> {
    let dir = config::config_dir();
    match action {
        "layers" => {
            for path in [
                dir.join("providers.json"),
                dir.join("config.json"),
                std::path::PathBuf::from("providers.json"),
            ] {
                println!(
                    "{} {}",
                    if path.exists() { "loaded " } else { "missing" },
                    path.display()
                );
            }
            if let Ok(home) = std::env::var("HOME") {
                let path = std::path::PathBuf::from(home).join(".config/vibe/config.json");
                println!(
                    "{} {} (user)",
                    if path.exists() { "loaded " } else { "missing" },
                    path.display()
                );
            }
            if let Ok(team) = std::env::var("VIBE_TEAM_PROFILE") {
                println!("team profile: {team}");
            }
            Ok(())
        }
        "explain" => {
            let key = key.ok_or_else(|| "explain requires --key <path>".to_string())?;
            let pointer = format!("/{}", key.replace('.', "/"));
            match config.raw.pointer(&pointer) {
                Some(value) => println!("{key} = {value}"),
                None => println!("{key} is not set"),
            }
            Ok(())
        }
        "validate" => {
            let mut errors = 0usize;
            for path in [dir.join("providers.json"), dir.join("config.json")] {
                if !path.exists() {
                    continue;
                }
                match std::fs::read_to_string(&path)
                    .map_err(|error| error.to_string())
                    .and_then(|text| {
                        serde_json::from_str::<serde_json::Value>(&text)
                            .map(|_| ())
                            .map_err(|error| error.to_string())
                    }) {
                    Ok(()) => println!("ok      {}", path.display()),
                    Err(error) => {
                        errors += 1;
                        println!("invalid {}: {error}", path.display());
                    }
                }
            }
            if errors == 0 {
                println!("configuration valid");
                Ok(())
            } else {
                Err(format!("{errors} invalid configuration file(s)"))
            }
        }
        other => Err(format!("unknown config action `{other}`")),
    }
}
