//! Reports to Sentry what nobody would notice in an unattended run: that it
//! failed, or a problem it survived. Off unless `SENTRY_DSN` is set. Sentry
//! isn't public, so it also gets what a run hides of private repos.
//!
//! Fingerprints group the events by kind of problem and repo, not by text.

use std::io::{self, Write};
use std::time::Duration;
use std::{env, fmt, mem};

use sentry::protocol::Event;
use sentry::types::ParseDsnError;
use sentry::{ClientOptions, Hub};

use crate::github::Repo;

/// What a run was doing on a repo when it failed, the outermost context of
/// its error.
#[derive(Debug)]
struct FailedOn {
    doing: &'static str,
    repo: String,
}

impl fmt::Display for FailedOn {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} {}", self.doing, self.repo)
    }
}

/// The error of a run that failed on a repo its output must hide. It has no
/// `source`, so printing it shows nothing of the repo.
#[derive(Debug)]
struct FailedOnHidden {
    doing: &'static str,
    /// The whole error, for Sentry.
    error: anyhow::Error,
}

impl fmt::Display for FailedOnHidden {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{} a private repo failed: Sentry, if on, or a local --dry-run without \
             --hide-private has the details",
            self.doing
        )
    }
}

impl std::error::Error for FailedOnHidden {}

/// Turns Sentry on if `SENTRY_DSN` is valid. From then on panics are
/// reported too, each sent before it unwinds.
pub fn init() {
    let var = |name| env::var(name).unwrap_or_default();
    match options(&var("SENTRY_DSN"), &var("SENTRY_ENVIRONMENT")) {
        Ok(None) => {}
        // Dropping the guard would wait without a limit for a Sentry that
        // doesn't answer; `flush` has one.
        Ok(Some(options)) => mem::forget(sentry::init(options)),
        // Without the DSN: the workflows copy stderr to a public summary.
        Err(error) => eprintln!("Sentry is off, SENTRY_DSN is invalid: {error}"),
    }
}

/// Waits until the reported events are sent, at most the shutdown timeout.
pub fn flush() {
    if let Some(client) = Hub::current().client() {
        client.flush(None);
    }
}

/// The options for `dsn` and `environment`, `None` if `dsn` is empty: a
/// workflow passes a missing secret as an empty string.
fn options(dsn: &str, environment: &str) -> Result<Option<ClientOptions>, ParseDsnError> {
    if dsn.is_empty() {
        return Ok(None);
    }
    let environment = Some(environment).filter(|name| !name.is_empty());
    let mut options = ClientOptions::new()
        .environment(environment.unwrap_or("production").to_string())
        .shutdown_timeout(Duration::from_secs(5));
    options.dsn = Some(dsn.parse()?);
    Ok(Some(options))
}

/// Does `work` on `repo`, with what it is `doing` there (such as `checking`)
/// as the context of its error, and groups its panics by repo. `work` writes
/// to `out`, unless `repo` is `hidden`: then its output goes nowhere and only
/// Sentry gets to see its error.
pub(crate) fn on_repo<T>(
    doing: &'static str,
    repo: &Repo,
    hidden: bool,
    out: &mut impl Write,
    work: impl FnOnce(&mut dyn Write) -> anyhow::Result<T>,
) -> anyhow::Result<T> {
    let mut nowhere = io::sink();
    let out: &mut dyn Write = if hidden { &mut nowhere } else { out };
    let repo = format!("{}/{}", repo.owner, repo.name);
    // Only panics have no fingerprint of their own; the default is their place.
    let fingerprint = ["{{ default }}", &repo];
    let group = |scope: &mut sentry::Scope| scope.set_fingerprint(Some(&fingerprint));
    sentry::with_scope(group, || work(out)).map_err(|error| {
        let error = error.context(FailedOn { doing, repo });
        if hidden {
            FailedOnHidden { doing, error }.into()
        } else {
            error
        }
    })
}

/// Reports `error`, which ended the run.
pub fn report_failed_run(error: &anyhow::Error) {
    let hidden = error.downcast_ref::<FailedOnHidden>();
    let error = hidden.map_or(error, |hidden| &hidden.error);
    let mut event = sentry::event_from_error::<dyn std::error::Error>(error.as_ref());
    let mut fingerprint = vec!["failed run".into()];
    if let Some(FailedOn { doing, repo }) = error.downcast_ref() {
        fingerprint.extend([(*doing).into(), repo.clone().into()]);
    }
    event.fingerprint = fingerprint.into();
    sentry::capture_event(event);
}

/// Reports that the merger tried to merge PR `number` of `repo` and failed
/// for `reason`. The run goes on, so its job stays green.
pub(crate) fn report_failed_merge(repo: &Repo, number: u64, reason: &str) {
    let repo = format!("{}/{}", repo.owner, repo.name);
    sentry::capture_event(Event {
        message: Some(format!("merging {repo}#{number} failed: {reason}")),
        fingerprint: vec!["failed merge".into(), repo.into()].into(),
        ..Event::default()
    });
}

#[cfg(test)]
mod tests {
    use super::options;

    #[test]
    fn a_dsn_turns_sentry_on_in_production_unless_another_environment_is_set() {
        let environment = |dsn, environment| {
            let options = options(dsn, environment).expect("a DSN or none");
            options.map(|options| options.environment.expect("an environment"))
        };

        let dsn = "https://key@sentry.invalid/1";
        assert_eq!(environment(dsn, "").as_deref(), Some("production"));
        assert_eq!(environment(dsn, "ci").as_deref(), Some("ci"));
        assert_eq!(environment("", "ci"), None);
    }
}
