//! The items of a ruleset, each its own check id `ruleset:<item>`:
//! `enforcement` (whether it applies), `conditions` (the branches it
//! targets), each rule by its `type`, and `bypass_actors`. Rulesets are
//! given as GitHub's REST API reads and writes them.

use std::iter;

use serde_json::Value;

use crate::github::{Repo, Ruleset};

const ENFORCEMENT: &str = "enforcement";
const CONDITIONS: &str = "conditions";
const BYPASS_ACTORS: &str = "bypass_actors";
const REQUIRED_STATUS_CHECKS: &str = "required_status_checks";

/// How to give a repo the `standard` ruleset: create it, or replace the
/// repo's ruleset of the same name, whose id is `existing`.
#[derive(Clone)]
pub struct Fix {
    pub standard: Value,
    pub existing: Option<u64>,
}

impl Fix {
    /// The command that creates or replaces the ruleset of `repo`; it sends
    /// the standard ruleset as JSON on stdin.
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

/// The ruleset among `rulesets` that has the `standard` ruleset's name.
pub fn find<'a>(standard: &Value, rulesets: &'a [Ruleset]) -> Option<&'a Ruleset> {
    rulesets
        .iter()
        .find(|ruleset| ruleset.body["name"] == standard["name"])
}
