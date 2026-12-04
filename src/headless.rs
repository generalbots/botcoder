//! Headless execution used by mission mode and automation.

use crate::automation::{cron_time_from_unix, Job, JobStore};
use crate::config::Config;
use crate::format::FormatterSet;
use crate::git::Git;
use crate::llm::{self, Message};
use crate::lsp::LspConfig;
use crate::mcp::{McpConfig, McpRegistry};
use crate::mission;
use crate::mode::Mode;
use crate::permissions::Engine;
use crate::plugins::{PluginConfig, PluginRegistry};
use crate::session::{now_rfc3339, Session, SessionStore};
use crate::skills::SkillSet;
use crate::snapshot::SnapshotStore;
use crate::subagents::AgentSet;
use crate::testrunner;
use crate::tools::{self, ToolContext};
use crate::websearch::{WebSearchClient, WebSearchConfig};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub fn build_context(
    config: &Config,
    session_id: &str,
    turn: u32,
    auto_approve: bool,
    read_only: bool,
) -> ToolContext {
    let root = config.project_path();
    let mode = if read_only { Mode::Plan } else { Mode::Build };
    let permissions = Engine::from_config(&config.raw, mode, auto_approve, read_only);
    let permissions = if auto_approve {
        permissions
    } else {
        permissions.with_json_events()
    };
    let formatters = FormatterSet::from_config(&config.raw, true);
    let snapshots = Arc::new(Mutex::new(SnapshotStore::new(
        crate::config::snapshots_dir(),
        session_id,
        turn,
        true,
    )));

    let config_dir = crate::config::config_dir();
    let skills = Arc::new(SkillSet::load(&config_dir.join("skills")));
    let web =
        WebSearchConfig::from_config(&config.raw).map(|web| Arc::new(WebSearchClient::new(web)));
    let test_command = testrunner::detect(&root, &config.raw);
    let lsp = Arc::new(LspConfig::from_raw(&config.raw));
    let mcp_config = McpConfig::load(&config.raw);
    let mcp = if mcp_config.is_empty() {
        None
    } else {
        Some(Arc::new(McpRegistry::new(&root, mcp_config)))
    };
    let plugin_config = PluginConfig::load();
    let plugins = if plugin_config.plugins.is_empty() {
        None
    } else {
        Some(Arc::new(PluginRegistry::new(&root, plugin_config)))
    };
    let agents = Arc::new(AgentSet::load(&config_dir.join("agents")));

    let mut context = ToolContext::new(root.clone(), mode, permissions, snapshots, formatters)
        .with_raw(config.raw.clone())
        .with_git(Git::new(&root));

    if !skills.names().is_empty() {
        context = context.with_skills(skills);
    }
    if let Some(web) = web {
        context = context.with_web(web);
    }
    if let Some(command) = test_command {
        context = context.with_tests(command);
    }
    if !lsp.servers.is_empty() {
        context = context.with_lsp(lsp);
    }
    if let Some(mcp) = mcp {
        context = context.with_mcp(mcp);
    }
    if let Some(plugins) = plugins {
        context = context.with_plugins(plugins);
    }
    context = context.with_config(config.clone()).with_model(
        &config
            .active()
            .map(|provider| provider.default_model.clone())
            .unwrap_or_default(),
    );
    if !agents.agents().is_empty() {
        context = context.with_agents(agents);
    }
    if let Some(config) = crate::browser::BrowserConfig::load() {
        context = context.with_browser(config);
    }
    context
}

/// Run up to `max_steps` provider/tool iterations and return the final text.
pub async fn run_turn(
    config: &Config,
    model: &str,
    messages: &mut Vec<Message>,
    context: &ToolContext,
    max_steps: u32,
) -> Result<String, String> {
    let provider_config = config
        .active()
        .cloned()
        .ok_or_else(|| "no provider configured".to_string())?;
    let provider = llm::build(
        &provider_config.api_type,
        &provider_config.base_url,
        &provider_config.api_key,
    );
    let tools = context.available_definitions().await;

    for _ in 0..max_steps.max(1) {
        let completion = provider
            .complete(model, messages, &tools)
            .await
            .map_err(|error| error.to_string())?;

        if !completion.content.is_empty() || !completion.tool_calls.is_empty() {
            messages.push(Message::assistant_tool_calls(
                completion.content.clone(),
                completion.tool_calls.clone(),
            ));
        }

        if completion.tool_calls.is_empty() {
            return Ok(completion.content);
        }

        for call in completion.tool_calls {
            let arguments = call.parsed_arguments();
            let result = tools::execute(&call.name, &arguments, context).await;
            messages.push(Message::tool(call.id.clone(), result.output));
        }
    }

    Err("step budget exhausted".to_string())
}

pub async fn run_mission(
    config: &Config,
    goal: &str,
    max_turns: u32,
    judge_model: Option<&str>,
    auto_approve: bool,
) -> Result<(), String> {
    let provider_config = config
        .active()
        .cloned()
        .ok_or_else(|| "no provider configured".to_string())?;
    let model = provider_config.default_model.clone();
    let judge_model = judge_model.unwrap_or(&model).to_string();

    let mut session = Session::new(&provider_config.name, &model, &config.project_root);
    session.ensure_title(goal);
    let store = SessionStore::default_store();

    let mut messages = vec![
        Message::system(crate::prompt::SYSTEM_PROMPT),
        Message::user(goal),
    ];
    let context = build_context(config, &session.id, 1, auto_approve, false);
    let judge = llm::build(
        &provider_config.api_type,
        &provider_config.base_url,
        &provider_config.api_key,
    );

    for turn in 1..=max_turns.max(1) {
        let answer = run_turn(config, &model, &mut messages, &context, 8).await?;
        println!("turn {turn}: {answer}");

        let (system, user) = mission::judge_request(goal, &answer);
        let judge_reply = judge
            .complete(
                &judge_model,
                &[Message::system(system), Message::user(user)],
                &[],
            )
            .await
            .map_err(|error| error.to_string())?;
        let verdict = mission::parse_judge(&judge_reply.content)?;
        println!("judge: done={} reason={}", verdict.done, verdict.reason);

        session.messages = messages.clone();
        let _ = store.save(&mut session);

        if verdict.done {
            println!("mission complete: {}", verdict.reason);
            return Ok(());
        }

        let next = if verdict.next.trim().is_empty() {
            "Continue working towards the goal.".to_string()
        } else {
            verdict.next
        };
        messages.push(Message::user(next));
    }

    Err(format!("mission budget of {max_turns} turns exhausted"))
}

pub async fn handle_automate(
    config: &Config,
    action: &str,
    name: Option<&str>,
    every: Option<&str>,
    prompt: Option<&str>,
    auto_approve: bool,
) -> Result<(), String> {
    let mut store = JobStore::load();
    match action {
        "list" => {
            if store.jobs().is_empty() {
                println!("no automation jobs");
            }
            for job in store.jobs() {
                let trigger = match &job.trigger {
                    crate::automation::Trigger::Every { every } => format!("every {every}"),
                    crate::automation::Trigger::Cron { cron } => format!("cron {cron}"),
                };
                println!(
                    "{} [{}] enabled={} {}",
                    job.name, trigger, job.enabled, job.prompt
                );
            }
            Ok(())
        }
        "add" => {
            let name = name.ok_or_else(|| "--name is required".to_string())?;
            let every = every.ok_or_else(|| "--every is required".to_string())?;
            if crate::automation::parse_duration(every).is_none() {
                return Err(format!("invalid duration `{every}`"));
            }
            let prompt = prompt.ok_or_else(|| "--prompt is required".to_string())?;
            store.add(Job {
                name: name.to_string(),
                trigger: crate::automation::Trigger::Every {
                    every: every.to_string(),
                },
                prompt: prompt.to_string(),
                provider: String::new(),
                model: String::new(),
                max_turns: 8,
                enabled: true,
            })?;
            println!("added job {name}");
            Ok(())
        }
        "remove" => {
            let name = name.ok_or_else(|| "--name is required".to_string())?;
            store.remove(name)?;
            println!("removed job {name}");
            Ok(())
        }
        "run" => {
            let name = name.ok_or_else(|| "--name is required".to_string())?;
            let job = store
                .get(name)
                .cloned()
                .ok_or_else(|| format!("no job named `{name}`"))?;
            run_job(config, &job, auto_approve).await
        }
        other => Err(format!(
            "unknown automate action `{other}`; use list, add, remove or run"
        )),
    }
}

pub async fn run_daemon(config: &Config, auto_approve: bool) -> Result<(), String> {
    let store = JobStore::load();
    let mut last_runs: HashMap<String, u64> = HashMap::new();
    println!(
        "automation daemon started with {} job(s)",
        store.jobs().len()
    );

    loop {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|value| value.as_secs())
            .unwrap_or(0);
        let time = cron_time_from_unix(now);

        for job in store.jobs() {
            if !job.enabled {
                continue;
            }
            let last = last_runs.get(&job.name).copied().unwrap_or(0);
            if job.trigger.is_due(last, now, time) {
                if last != 0 && now.saturating_sub(last) < 30 {
                    continue;
                }
                last_runs.insert(job.name.clone(), now);
                println!("running job {}", job.name);
                if let Err(error) = run_job(config, job, auto_approve).await {
                    eprintln!("job {} failed: {error}", job.name);
                }
            }
        }

        tokio::time::sleep(Duration::from_secs(20)).await;
    }
}

pub async fn run_job(config: &Config, job: &Job, auto_approve: bool) -> Result<(), String> {
    let provider_config = config
        .active()
        .cloned()
        .ok_or_else(|| "no provider configured".to_string())?;
    let model = provider_config.default_model.clone();
    let mut session = Session::new(&provider_config.name, &model, &config.project_root);
    session.ensure_title(&job.prompt);

    let mut messages = vec![
        Message::system(crate::prompt::SYSTEM_PROMPT),
        Message::user(job.prompt.clone()),
    ];
    let context = build_context(config, &session.id, 1, auto_approve, false);
    let answer = run_turn(config, &model, &mut messages, &context, job.max_turns).await?;

    session.messages = messages;
    let _ = SessionStore::default_store().save(&mut session);

    let dir = crate::config::logs_dir();
    std::fs::create_dir_all(&dir).map_err(|error| error.to_string())?;
    let stamp = now_rfc3339().replace(':', "-");
    let path = dir.join(format!("{}-{stamp}.log", job.name));
    std::fs::write(&path, &answer).map_err(|error| error.to_string())?;
    println!("job {} finished: {}", job.name, path.display());
    Ok(())
}
