//! Command-line argument parsing.
//!
//! Hand-rolled so the CLI has no dependency on an argument crate.

use std::fmt;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Options {
    pub project: Option<String>,
    pub provider: Option<String>,
    pub model: Option<String>,
    pub plan: bool,
    pub resume: Option<String>,
    pub list_sessions: bool,
    pub list_providers: bool,
    pub read_only: bool,
    pub auto_approve: bool,
    pub json_events: bool,
    pub format: bool,
    pub snapshots: bool,
    pub help: bool,
    pub version: bool,
    pub serve: bool,
    pub host: Option<String>,
    pub port: Option<u16>,
    pub token: Option<String>,
    pub allow_remote: bool,
    pub run: bool,
    pub goal: Option<String>,
    pub max_turns: Option<u32>,
    pub judge_model: Option<String>,
    pub automate: Option<String>,
    pub name: Option<String>,
    pub every: Option<String>,
    pub prompt: Option<String>,
    pub daemon: bool,
    pub config_action: Option<String>,
    pub config_key: Option<String>,
}

impl Options {
    pub fn defaults() -> Self {
        Self {
            format: true,
            snapshots: true,
            ..Self::default()
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArgError(pub String);

impl fmt::Display for ArgError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

impl std::error::Error for ArgError {}

pub const USAGE: &str = "\
General Bots Vibe CLI

Usage: vibe [OPTIONS]

Options:
  --project <PATH>     Project root the agent may modify
  --provider <NAME>    Provider to use
  --model <NAME>       Model to use
  --plan               Start in read-only plan mode
  --resume [ID]        Resume the latest session, or one by id prefix
  --list-sessions      List saved sessions and exit
  --list-providers     List built-in providers and exit
  --read-only          Deny every edit, shell and network action
  --yes                Auto-approve permission prompts
  --json-events        Never prompt; deny asks and print JSON events
  --no-format          Do not run formatters after edits
  --no-snapshots       Do not record file snapshots
  --serve              Start the HTTP API server
  --host <ADDR>        Server bind address (default 127.0.0.1)
  --port <PORT>        Server port (default 8787)
  --token <TOKEN>      Server bearer token (auto-generated when omitted)
  --allow-remote       Allow binding the server to a non-loopback address
  run --goal <GOAL>    Run a goal loop until a judge says it is done
  --max-turns <N>      Mission turn budget (default 20)
  --judge-model <ID>   Model used to judge mission completion
  automate <ACTION>    list | add | remove | run
  --name <NAME>        Automation job name
  --every <DURATION>   Automation interval, e.g. 30m
  --prompt <TEXT>      Automation prompt
  daemon               Run the automation scheduler in the foreground
  config <ACTION>      layers | explain --key <K> | validate
  --version            Print version and exit
  --help               Print this help and exit
";

/// Parse arguments that do not include the program name.
pub fn parse<I: IntoIterator<Item = String>>(args: I) -> Result<Options, ArgError> {
    let mut options = Options::defaults();
    let mut iterator = args.into_iter();

    while let Some(arg) = iterator.next() {
        match arg.as_str() {
            "--project" => options.project = Some(take_value(&mut iterator, "--project")?),
            "--provider" => options.provider = Some(take_value(&mut iterator, "--provider")?),
            "--model" => options.model = Some(take_value(&mut iterator, "--model")?),
            "--plan" => options.plan = true,
            "--resume" => {
                let value = iterator.next();
                options.resume = Some(value.unwrap_or_else(|| "latest".to_string()));
            }
            "--list-sessions" => options.list_sessions = true,
            "--list-providers" => options.list_providers = true,
            "--read-only" => options.read_only = true,
            "--yes" | "-y" => options.auto_approve = true,
            "--json-events" => options.json_events = true,
            "--no-format" => options.format = false,
            "--no-snapshots" => options.snapshots = false,
            "--version" | "-V" => options.version = true,
            "--help" | "-h" => options.help = true,
            "serve" => options.serve = true,
            "run" => options.run = true,
            "daemon" => options.daemon = true,
            "automate" => {
                options.automate = Some(iterator.next().unwrap_or_else(|| "list".to_string()))
            }
            "config" => {
                options.config_action =
                    Some(iterator.next().unwrap_or_else(|| "layers".to_string()))
            }
            "--key" => options.config_key = Some(take_value(&mut iterator, "--key")?),
            "--goal" => options.goal = Some(take_value(&mut iterator, "--goal")?),
            "--max-turns" => {
                let value = take_value(&mut iterator, "--max-turns")?;
                options.max_turns = Some(
                    value
                        .parse()
                        .map_err(|_| ArgError(format!("invalid --max-turns `{value}`")))?,
                );
            }
            "--judge-model" => {
                options.judge_model = Some(take_value(&mut iterator, "--judge-model")?)
            }
            "--name" => options.name = Some(take_value(&mut iterator, "--name")?),
            "--every" => options.every = Some(take_value(&mut iterator, "--every")?),
            "--prompt" => options.prompt = Some(take_value(&mut iterator, "--prompt")?),
            "--host" => options.host = Some(take_value(&mut iterator, "--host")?),
            "--port" => {
                let value = take_value(&mut iterator, "--port")?;
                options.port = Some(
                    value
                        .parse()
                        .map_err(|_| ArgError(format!("invalid port `{value}`")))?,
                );
            }
            "--token" => options.token = Some(take_value(&mut iterator, "--token")?),
            "--allow-remote" => options.allow_remote = true,
            other
                if options.config_action.is_some()
                    && options.config_key.is_none()
                    && !other.starts_with('-') =>
            {
                options.config_key = Some(other.to_string());
            }
            other => return Err(ArgError(format!("unknown argument `{other}`; try --help"))),
        }
    }

    Ok(options)
}

fn take_value<I: Iterator<Item = String>>(
    iterator: &mut I,
    flag: &str,
) -> Result<String, ArgError> {
    iterator
        .next()
        .ok_or_else(|| ArgError(format!("{flag} requires a value")))
}

pub fn version_line() -> String {
    format!("General Bots Vibe CLI {}", env!("CARGO_PKG_VERSION"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(values: &[&str]) -> Vec<String> {
        values.iter().map(|value| value.to_string()).collect()
    }

    #[test]
    fn parses_project_and_provider() {
        let parsed = parse(args(&["--project", "repo", "--provider", "fast"])).unwrap();
        assert_eq!(parsed.project.as_deref(), Some("repo"));
        assert_eq!(parsed.provider.as_deref(), Some("fast"));
    }

    #[test]
    fn rejects_unknown_flag() {
        let error = parse(args(&["--bogus"])).unwrap_err();
        assert!(error.0.contains("unknown argument"));
    }

    #[test]
    fn missing_value_is_an_error() {
        assert!(parse(args(&["--model"])).is_err());
    }

    #[test]
    fn version_flag() {
        assert!(parse(args(&["--version"])).unwrap().version);
    }

    #[test]
    fn list_providers_flag() {
        assert!(parse(args(&["--list-providers"])).unwrap().list_providers);
    }

    #[test]
    fn resume_without_id_means_latest() {
        assert_eq!(
            parse(args(&["--resume"])).unwrap().resume.as_deref(),
            Some("latest")
        );
    }

    #[test]
    fn booleans_have_safe_defaults() {
        let parsed = parse(Vec::<String>::new()).unwrap();
        assert!(parsed.format);
        assert!(parsed.snapshots);
        assert!(!parsed.plan);
    }
}
