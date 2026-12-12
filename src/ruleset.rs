//! The items of a ruleset, each its own check id `ruleset:<item>`:
//! `enforcement` (whether it applies), `conditions` (the branches it
//! targets), each rule by its `type`, and `bypass_actors`. Rulesets are
//! given as GitHub's REST API reads and writes them.

use std::{iter, mem};

use serde_json::{Value, json};

use crate::github::{Repo, Ruleset};

const ENFORCEMENT: &str = "enforcement";
const CONDITIONS: &str = "conditions";
const BYPASS_ACTORS: &str = "bypass_actors";
pub const REQUIRED_STATUS_CHECKS: &str = "required_status_checks";

/// How to give a repo the `standard` ruleset: create it, or replace the
/// repo's ruleset of the same name, whose id is `existing`. `standard`
/// has the values the repo's exceptions expect, and keeps the items the
/// repo ignores as the repo has them.
#[derive(Clone)]
pub struct Fix {
    pub standard: Value,
    pub existing: Option<u64>,
}

impl Fix {
    /// The command that creates or replaces the ruleset of `repo`; it sends
    /// `standard` as JSON on stdin.
    pub fn gh_api_command(&self, repo: &Repo) -> String {
        let path = format!("repos/{}/{}/rulesets", repo.owner, repo.name);
        let (method, path) = match self.existing {
            None => ("POST", path),
            Some(id) => ("PUT", format!("{path}/{id}")),
        };
        let json = serde_json::to_string_pretty(&self.standard).expect("JSON values serialize");
        format!("gh api -X {method} {path} --input - <<'EOF'\n{json}\nEOF")
    }
}

/// The command that deletes the ruleset `id` of `repo`, see
/// <https://docs.github.com/en/rest/repos/rules#delete-a-repository-ruleset>.
pub fn delete_command(repo: &Repo, id: u64) -> String {
    format!(
        "gh api -X DELETE repos/{}/{}/rulesets/{id}",
        repo.owner, repo.name
    )
}

/// Every item `ruleset` has, as (name, value): `enforcement`, `conditions`,
/// then each rule in its order, then `bypass_actors`.
pub fn items(ruleset: &Value) -> Vec<(String, Value)> {
    let rules = ruleset["rules"].as_array().into_iter().flatten();
    let rule_types = rules.filter_map(|rule| rule["type"].as_str());
    [ENFORCEMENT, CONDITIONS]
        .into_iter()
        .chain(rule_types)
        .chain(iter::once(BYPASS_ACTORS))
        .filter_map(|name| Some((name.to_string(), item(ruleset, name)?)))
        .collect()
}

/// The value of the item `name` of `ruleset`, `None` if it has none. A
/// rule's value is its parameters, or `true` if it takes none. Required
/// status checks are the list of their names, the value an exception
/// expects for them.
pub fn item(ruleset: &Value, name: &str) -> Option<Value> {
    if name == ENFORCEMENT || name == CONDITIONS || name == BYPASS_ACTORS {
        return ruleset.get(name).cloned();
    }
    let rules = ruleset["rules"].as_array()?;
    let rule = rules.iter().find(|rule| rule["type"] == name)?;
    let Some(parameters) = rule.get("parameters").filter(|value| !value.is_null()) else {
        return Some(Value::Bool(true));
    };
    if name == REQUIRED_STATUS_CHECKS {
        let checks = parameters[REQUIRED_STATUS_CHECKS].as_array()?;
        return Some(
            checks
                .iter()
                .map(|check| check["context"].clone())
                .collect(),
        );
    }
    Some(parameters.clone())
}

/// The required status checks of `ruleset`, as GitHub's REST API has
/// them: each `{"context": <name>}`, plus the `integration_id` of the app
/// that must report it, if any. `None` if it has no such rule.
pub fn required_status_checks(ruleset: &Value) -> Option<&Value> {
    let rules = ruleset["rules"].as_array()?;
    let rule = rules
        .iter()
        .find(|rule| rule["type"] == REQUIRED_STATUS_CHECKS)?;
    rule["parameters"].get(REQUIRED_STATUS_CHECKS)
}

/// Whether an item's `actual` value has what `expected` prescribes: each
/// key of an object, since GitHub returns more than it is given, and
/// exactly the entries of a list, in any order.
pub fn matches(expected: &Value, actual: &Value) -> bool {
    match (expected, actual) {
        (Value::Object(expected), Value::Object(actual)) => {
            expected.iter().all(|(key, expected)| {
                actual
                    .get(key)
                    .is_some_and(|actual| matches(expected, actual))
            })
        }
        (Value::Array(expected), Value::Array(actual)) => {
            let present = |entry| actual.iter().any(|actual| matches(entry, actual));
            let prescribed = |entry| expected.iter().any(|expected| matches(expected, entry));
            expected.iter().all(present) && actual.iter().all(prescribed)
        }
        _ => expected == actual,
    }
}

/// Sets the item `name` of `ruleset` to `value`, as `item` reads it: the
/// names of the required status checks, or else the rule's parameters. A
/// check `ruleset` already requires keeps its entry, such as the app it is
/// pinned to. Returns false, changing nothing, if the item can't have
/// `value`: a rule without parameters is only `true`, any other item keeps
/// the shape of its value in `ruleset`.
pub fn set_item(ruleset: &mut Value, name: &str, value: &Value) -> bool {
    let Some(current) = item(ruleset, name) else {
        return false;
    };
    if current.is_boolean() {
        return *value == current;
    }
    if !shaped_like(value, &current) {
        return false;
    }
    if name == ENFORCEMENT || name == CONDITIONS || name == BYPASS_ACTORS {
        ruleset[name] = value.clone();
    } else if let Some(rules) = ruleset.get_mut("rules").and_then(Value::as_array_mut)
        && let Some(rule) = rules.iter_mut().find(|rule| rule["type"] == name)
    {
        match value {
            Value::Array(contexts) if name == REQUIRED_STATUS_CHECKS => {
                let checks = &mut rule["parameters"][REQUIRED_STATUS_CHECKS];
                let baseline = checks.take();
                let baseline = baseline.as_array().into_iter().flatten();
                let entry = |context: &Value| {
                    let check = baseline.clone().find(|check| check["context"] == *context);
                    check
                        .cloned()
                        .unwrap_or_else(|| json!({"context": context}))
                };
                *checks = contexts.iter().map(entry).collect();
            }
            parameters => rule["parameters"] = parameters.clone(),
        }
    }
    true
}

/// Whether `value` has the JSON type of `model`, each key of an object
/// and, in a list, entries shaped like one of `model`'s.
fn shaped_like(value: &Value, model: &Value) -> bool {
    match (value, model) {
        (Value::Object(value), Value::Object(model)) => model.iter().all(|(key, model)| {
            value
                .get(key)
                .is_some_and(|value| shaped_like(value, model))
        }),
        (Value::Array(value), Value::Array(model)) => {
            model.is_empty()
                || value
                    .iter()
                    .all(|value| model.iter().any(|model| shaped_like(value, model)))
        }
        _ => mem::discriminant(value) == mem::discriminant(model),
    }
}

/// Makes the item `name` of `ruleset` what `actual`, the repo's ruleset,
/// has, or drops it if the repo lacks it. Without a repo ruleset,
/// `conditions` and `enforcement` stay: a ruleset created without
/// conditions targets no branch, and GitHub creates none without
/// enforcement.
pub fn keep_item(ruleset: &mut Value, name: &str, actual: Option<&Value>) {
    if (name == CONDITIONS || name == ENFORCEMENT) && actual.is_none() {
        return;
    }
    if name == ENFORCEMENT || name == CONDITIONS || name == BYPASS_ACTORS {
        let kept = actual.and_then(|actual| actual.get(name)).cloned();
        let Some(ruleset) = ruleset.as_object_mut() else {
            return;
        };
        match kept {
            Some(kept) => ruleset.insert(name.to_string(), kept),
            None => ruleset.remove(name),
        };
        return;
    }
    let actual_rules = actual.and_then(|actual| actual["rules"].as_array());
    let kept = actual_rules.and_then(|rules| rules.iter().find(|rule| rule["type"] == name));
    let Some(rules) = ruleset.get_mut("rules").and_then(Value::as_array_mut) else {
        return;
    };
    let Some(index) = rules.iter().position(|rule| rule["type"] == name) else {
        return;
    };
    match kept {
        Some(kept) => rules[index] = kept.clone(),
        None => {
            rules.remove(index);
        }
    }
}

/// The ruleset among `rulesets` that has the `standard` ruleset's name.
pub fn find<'a>(standard: &Value, rulesets: &'a [Ruleset]) -> Option<&'a Ruleset> {
    rulesets
        .iter()
        .find(|ruleset| ruleset.body["name"] == standard["name"])
}
