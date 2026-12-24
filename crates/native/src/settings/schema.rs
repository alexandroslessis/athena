//! Which keys of the config record the settings screens write, and what each accepts: the one
//! place a typed value is checked before the core stores it. The meaning of a key is the core's
//! (`athena_core::config::defaults`, `Core::apply_settings`, `athena_runtime::budget`); this only
//! refuses what the core would silently drop or misread, with the core's own text where it has
//! one (the budget knobs ask `athena_runtime::budget::check_config_value`).
//!
//! A key that is not listed is refused: the screens never write a key the runtime does not read.
//! `terminal.env_passthrough` names variables the shell keeps even though they look like secrets
//! (`athena_tools::set_env_passthrough` drops the names it will not pass whatever is written); the
//! list is checked for well-formed names only.
//!
//! The bounds of the memory sizes are ours.

use std::path::Path;

use serde_json::{Value, json};

/// What a key holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Bool,
    /// One of these (`""` is allowed where it is listed).
    Choice(&'static [&'static str]),
    /// A whole number in `min..=max`.
    Count(u64, u64),
    /// A list of absolute folders that exist.
    Folders,
    /// A list of environment variable names.
    Names,
    /// A budget knob: the runtime's own check, on the key without `budget.`.
    Budget,
}

/// The kind of `key`, `None` for one the screens do not write.
pub fn kind_of(key: &str) -> Option<Kind> {
    Some(match key {
        // The composer's mode ids (`Mode::id`, `ApprovalStore::set_setting`).
        "approvals.mode" => Kind::Choice(&["manual", "accept_edits", "plan", "auto", "yolo"]),
        "agent.reasoning_effort" => Kind::Choice(&["", "none", "minimal", "low", "medium", "high", "xhigh"]),
        // `Core::sends_images`: anything else is "auto".
        "agent.image_input_mode" => Kind::Choice(&["auto", "native", "text"]),
        "checkpoints.enabled" | "curator.auto_apply" | "sessions.auto_archive" => Kind::Bool,
        // The composer queue's Steer switch as a new queued prompt starts (`Core::enqueue`).
        "queue.steer_by_default" => Kind::Bool,
        "subagents.choose_models" => Kind::Bool,
        athena_core::wake::SETTING => Kind::Bool,
        "sessions.auto_archive_days" => Kind::Count(1, 3650),
        "memory.memory_enabled" | "memory.user_profile_enabled" | "memory.write_approval" => {
            Kind::Bool
        }
        "memory.memory_char_limit" | "memory.user_char_limit" => Kind::Count(100, 200_000),
        "memory.project_char_limit" => Kind::Count(
            athena_memory::PROJECT_LIMIT_MIN as u64,
            athena_memory::PROJECT_LIMIT_MAX as u64,
        ),
        "terminal.sandbox" => Kind::Choice(&["off", "low"]),
        "terminal.sandbox_grants" => Kind::Folders,
        "terminal.env_passthrough" => Kind::Names,
        k if k.starts_with("budget.") => Kind::Budget,
        _ => return None,
    })
}

/// Checks `value` for `key` and gives what is stored (text trimmed, numbers as whole numbers).
/// `Null` clears a key where the core treats unset as "the default" (a budget override, the
/// reasoning effort).
pub fn check(key: &str, value: &Value) -> Result<Value, String> {
    let Some(kind) = kind_of(key) else {
        return Err(format!("{key} is not a setting this screen changes."));
    };
    match kind {
        Kind::Bool => value
            .as_bool()
            .map(Value::Bool)
            .ok_or_else(|| format!("{key} is on or off.")),
        Kind::Choice(options) => {
            let text = value.as_str().unwrap_or("").trim();
            if options.contains(&text) {
                Ok(json!(text))
            } else {
                let shown: Vec<&str> = options.iter().copied().filter(|o| !o.is_empty()).collect();
                Err(format!("{key} must be one of: {}.", shown.join(", ")))
            }
        }
        Kind::Count(min, max) => whole(value)
            .filter(|n| (min..=max).contains(n))
            .map(|n| json!(n))
            .ok_or_else(|| format!("{key} must be a whole number from {min} to {max}.")),
        Kind::Folders => {
            let list = value
                .as_array()
                .ok_or_else(|| format!("{key} is a list of folders."))?;
            let mut folders: Vec<String> = Vec::new();
            for item in list {
                let text = item.as_str().unwrap_or("").trim();
                if text.is_empty() {
                    continue;
                }
                let path = Path::new(text);
                if !path.is_absolute() {
                    return Err(format!("{text} is not an absolute path."));
                }
                if !path.is_dir() {
                    return Err(format!("{text} is not a folder that exists."));
                }
                if !folders.iter().any(|f| f == text) {
                    folders.push(text.to_string());
                }
            }
            Ok(json!(folders))
        }
        Kind::Names => {
            let list = value
                .as_array()
                .ok_or_else(|| format!("{key} is a list of variable names."))?;
            let mut names: Vec<String> = Vec::new();
            for item in list {
                let text = item.as_str().unwrap_or("").trim();
                if text.is_empty() {
                    continue;
                }
                let valid = text
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '_')
                    && !text.chars().next().is_some_and(|c| c.is_ascii_digit());
                if !valid {
                    return Err(format!(
                        "{text} is not a variable name (letters, digits and _, not starting with a digit)."
                    ));
                }
                if !names.iter().any(|n| n == text) {
                    names.push(text.to_string());
                }
            }
            Ok(json!(names))
        }
        Kind::Budget => {
            let knob = &key["budget.".len()..];
            // An empty number or choice clears the override (the profile's own value).
            let value = match value {
                Value::String(text)
                    if text.trim().is_empty()
                        && !matches!(
                            knob,
                            "profile" | "review_mode" | "curator_mode" | "tool_schemas" | "context_pack"
                        ) =>
                {
                    Value::Null
                }
                other => other.clone(),
            };
            athena_runtime::budget::check_config_value(knob, &value)?;
            Ok(value)
        }
    }
}

/// A whole number from a JSON number or a text of digits.
fn whole(value: &Value) -> Option<u64> {
    match value {
        Value::Number(n) => n.as_u64(),
        Value::String(text) => text.trim().parse().ok(),
        _ => None,
    }
}

/// A number typed into a field as the JSON the budget knobs take: a whole number, a decimal
/// (the fractions and minutes), or nothing (clears the override).
pub fn typed_number(text: &str) -> Result<Value, String> {
    let text = text.trim();
    if text.is_empty() {
        return Ok(Value::Null);
    }
    if let Ok(n) = text.parse::<u64>() {
        return Ok(json!(n));
    }
    text.parse::<f64>()
        .ok()
        .filter(|f| f.is_finite())
        .map(|f| json!(f))
        .ok_or_else(|| "Enter a number.".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_the_screens_do_not_write_is_refused() {
        assert!(check("display.timestamps", &json!(true)).is_err());
        assert!(check("model", &json!("x")).is_err());
        for value in ["manual", "accept_edits", "plan", "auto", "yolo"] {
            assert_eq!(check("approvals.mode", &json!(value)), Ok(json!(value)), "{value}");
        }
    }

    #[test]
    fn choices_and_flags_are_checked_with_a_message() {
        assert_eq!(check("approvals.mode", &json!(" auto ")), Ok(json!("auto")));
        let refused = check("approvals.mode", &json!("never")).unwrap_err();
        assert!(refused.contains("manual, accept_edits, plan, auto, yolo"), "{refused}");
        assert_eq!(check("agent.reasoning_effort", &json!("")), Ok(json!("")));
        assert!(check("terminal.sandbox", &json!("high")).is_err());
        assert!(check("checkpoints.enabled", &json!("yes")).is_err());
    }

    #[test]
    fn counts_accept_digits_and_refuse_out_of_range() {
        assert_eq!(check("sessions.auto_archive_days", &json!("7")), Ok(json!(7)));
        assert!(check("sessions.auto_archive_days", &json!(0)).is_err());
        assert!(check("sessions.auto_archive_days", &json!("many")).is_err());
        assert!(check("memory.memory_char_limit", &json!(50)).is_err());
        assert!(check("memory.project_char_limit", &json!(10)).is_err());
    }

    #[test]
    fn budget_knobs_use_the_runtimes_check_and_an_empty_one_clears() {
        assert_eq!(check("budget.profile", &json!("tokens")), Ok(json!("tokens")));
        assert_eq!(
            check("budget.profile", &json!("fast")),
            Err("budget.profile must be requests, balanced or tokens".to_string())
        );
        assert_eq!(check("budget.max_iterations", &json!(120)), Ok(json!(120)));
        let refused = check("budget.max_iterations", &json!(0)).unwrap_err();
        assert!(refused.contains("1 to 10000"), "{refused}");
        assert_eq!(check("budget.max_iterations", &json!("")), Ok(Value::Null));
        assert_eq!(check("budget.review_mode", &json!("")), Ok(json!("")));
        assert!(check("budget.nothing", &json!(1)).is_err());
    }

    #[test]
    fn folders_must_be_absolute_and_exist() {
        let dir = athena_testdir::tempdir().unwrap();
        let ok = dir.path().display().to_string();
        assert_eq!(check("terminal.sandbox_grants", &json!([ok, " ", ok])), Ok(json!([ok])));
        assert!(check("terminal.sandbox_grants", &json!(["relative"])).unwrap_err().contains("absolute"));
        let missing = dir.path().join("nope").display().to_string();
        assert!(check("terminal.sandbox_grants", &json!([missing])).unwrap_err().contains("exists"));
    }

    #[test]
    fn variable_names_are_well_formed() {
        assert_eq!(check("terminal.env_passthrough", &json!(["PATH", "MY_VAR2"])), Ok(json!(["PATH", "MY_VAR2"])));
        assert!(check("terminal.env_passthrough", &json!(["2BAD"])).is_err());
        assert!(check("terminal.env_passthrough", &json!(["A B"])).is_err());
    }

    #[test]
    fn typed_numbers() {
        assert_eq!(typed_number("12"), Ok(json!(12)));
        assert_eq!(typed_number("0.5"), Ok(json!(0.5)));
        assert_eq!(typed_number("  "), Ok(Value::Null));
        assert!(typed_number("x").is_err());
    }
}
