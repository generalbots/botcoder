//! Mission mode: a goal loop judged by an independent model turn.

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Judge {
    pub done: bool,
    pub reason: String,
    pub next: String,
}

/// Parse the strict JSON reply from the judge.
pub fn parse_judge(text: &str) -> Result<Judge, String> {
    let start = text
        .find('{')
        .ok_or_else(|| "judge reply has no JSON".to_string())?;
    let end = text
        .rfind('}')
        .ok_or_else(|| "judge reply has no closing brace".to_string())?;
    if end < start {
        return Err("judge reply is malformed".to_string());
    }
    let value: serde_json::Value =
        serde_json::from_str(&text[start..=end]).map_err(|error| error.to_string())?;
    let done = value
        .get("done")
        .and_then(|value| value.as_bool())
        .ok_or_else(|| "judge reply is missing `done`".to_string())?;
    Ok(Judge {
        done,
        reason: value
            .get("reason")
            .and_then(|value| value.as_str())
            .unwrap_or("")
            .to_string(),
        next: value
            .get("next")
            .and_then(|value| value.as_str())
            .unwrap_or("")
            .to_string(),
    })
}

/// System and user messages for the judge call.
pub fn judge_request(goal: &str, last_turn: &str) -> (String, String) {
    let system = "You judge whether a coding goal is complete. Reply with strict JSON only: {\"done\": bool, \"reason\": string, \"next\": string}. `next` is the next concrete instruction when not done.".to_string();
    let user = format!("Goal:\n{goal}\n\nLast turn:\n{last_turn}");
    (system, user)
}

pub fn should_continue(done: bool, turn: u32, max_turns: u32) -> bool {
    !done && turn < max_turns
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_done_true() {
        let judge = parse_judge("{\"done\":true,\"reason\":\"tests pass\",\"next\":\"\"}").unwrap();
        assert!(judge.done);
        assert_eq!(judge.reason, "tests pass");
    }

    #[test]
    fn strips_surrounding_text() {
        let judge = parse_judge("here you go: {\"done\":false} thanks").unwrap();
        assert!(!judge.done);
    }

    #[test]
    fn malformed_judge_is_an_error() {
        assert!(parse_judge("not json").is_err());
        assert!(parse_judge("{\"reason\":\"x\"}").is_err());
    }

    #[test]
    fn stops_at_max_turns() {
        assert!(should_continue(false, 1, 3));
        assert!(!should_continue(false, 3, 3));
        assert!(!should_continue(true, 1, 3));
    }

    #[test]
    fn request_contains_goal() {
        let (_, user) = judge_request("make tests green", "ran tests");
        assert!(user.contains("make tests green"));
    }
}
