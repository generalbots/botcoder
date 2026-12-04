//! Cost-aware provider routing.

use serde_json::Value;

#[derive(Debug, Clone)]
pub struct Candidate {
    pub name: String,
    pub model: String,
    pub estimated_cost: Option<f64>,
    pub tools: bool,
    pub vision: bool,
    pub quota_remaining: u32,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct Requirements {
    pub tools: bool,
    pub vision: bool,
}

#[derive(Debug, Clone)]
pub struct RoutingConfig {
    pub mode: String,
    pub daily_budget_usd: f64,
    pub fallback: bool,
    pub allow_over_budget: bool,
    pub requirements: Requirements,
}

impl RoutingConfig {
    pub fn from_config(raw: &Value) -> Self {
        let section = raw.get("routing");
        let requirements = section.and_then(|value| value.get("requirements"));
        Self {
            mode: section
                .and_then(|value| value.get("mode"))
                .and_then(|value| value.as_str())
                .unwrap_or("manual")
                .to_string(),
            daily_budget_usd: section
                .and_then(|value| value.get("daily_budget_usd"))
                .and_then(|value| value.as_f64())
                .unwrap_or(f64::INFINITY),
            fallback: section
                .and_then(|value| value.get("fallback"))
                .and_then(|value| value.as_bool())
                .unwrap_or(false),
            allow_over_budget: section
                .and_then(|value| value.get("allow_over_budget"))
                .and_then(|value| value.as_bool())
                .unwrap_or(false),
            requirements: Requirements {
                tools: requirements
                    .and_then(|value| value.get("tools"))
                    .and_then(|value| value.as_bool())
                    .unwrap_or(false),
                vision: requirements
                    .and_then(|value| value.get("vision"))
                    .and_then(|value| value.as_bool())
                    .unwrap_or(false),
            },
        }
    }
}

/// Return candidates in preference order, already filtered by capability,
/// quota and budget.
pub fn select(
    candidates: &[Candidate],
    config: &RoutingConfig,
    spent_today: f64,
) -> Result<Vec<Candidate>, String> {
    let mut eligible: Vec<Candidate> = candidates
        .iter()
        .filter(|candidate| candidate.quota_remaining > 0)
        .filter(|candidate| !config.requirements.tools || candidate.tools)
        .filter(|candidate| !config.requirements.vision || candidate.vision)
        .cloned()
        .collect();

    if eligible.is_empty() {
        return Err("no provider satisfies the requirements and quotas".to_string());
    }

    eligible.sort_by(
        |left, right| match (left.estimated_cost, right.estimated_cost) {
            (Some(a), Some(b)) => a.partial_cmp(&b).unwrap_or(std::cmp::Ordering::Equal),
            (Some(_), None) => std::cmp::Ordering::Less,
            (None, Some(_)) => std::cmp::Ordering::Greater,
            (None, None) => left.name.cmp(&right.name),
        },
    );

    if config.allow_over_budget || !config.daily_budget_usd.is_finite() {
        return Ok(eligible);
    }

    let within: Vec<Candidate> = eligible
        .iter()
        .filter(|candidate| match candidate.estimated_cost {
            Some(cost) => spent_today + cost <= config.daily_budget_usd,
            None => false,
        })
        .cloned()
        .collect();

    if within.is_empty() {
        return Err(format!(
            "daily budget ${:.4} exhausted (spent ${:.4})",
            config.daily_budget_usd, spent_today
        ));
    }
    Ok(within)
}

/// Whether a failure should trigger a fallback attempt.
pub fn should_fallback(status: u16) -> bool {
    status == 429 || (500..=599).contains(&status)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn candidate(name: &str, cost: Option<f64>) -> Candidate {
        Candidate {
            name: name.to_string(),
            model: "m".to_string(),
            estimated_cost: cost,
            tools: true,
            vision: false,
            quota_remaining: 10,
        }
    }

    fn config() -> RoutingConfig {
        RoutingConfig {
            mode: "auto".to_string(),
            daily_budget_usd: 10.0,
            fallback: true,
            allow_over_budget: false,
            requirements: Requirements::default(),
        }
    }

    #[test]
    fn cheapest_first() {
        let selected = select(
            &[candidate("b", Some(2.0)), candidate("a", Some(1.0))],
            &config(),
            0.0,
        )
        .unwrap();
        assert_eq!(selected[0].name, "a");
    }

    #[test]
    fn unknown_price_last() {
        let selected = select(
            &[candidate("unknown", None), candidate("known", Some(5.0))],
            &config(),
            0.0,
        )
        .unwrap();
        assert_eq!(selected[0].name, "known");
    }

    #[test]
    fn budget_excludes_candidate() {
        let mut config = config();
        config.daily_budget_usd = 1.0;
        let error = select(&[candidate("a", Some(5.0))], &config, 0.0).unwrap_err();
        assert!(error.contains("budget"));
    }

    #[test]
    fn requirements_filter_vision() {
        let mut config = config();
        config.requirements.vision = true;
        assert!(select(&[candidate("a", Some(1.0))], &config, 0.0).is_err());
    }

    #[test]
    fn no_fallback_on_401() {
        assert!(!should_fallback(401));
        assert!(should_fallback(429));
        assert!(should_fallback(503));
    }

    #[test]
    fn quota_zero_is_excluded() {
        let mut item = candidate("a", Some(1.0));
        item.quota_remaining = 0;
        assert!(select(&[item], &config(), 0.0).is_err());
    }
}
