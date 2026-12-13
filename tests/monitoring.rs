#[allow(
    dead_code,
    reason = "each test crate uses its own subset of the helpers"
)]
mod common;

use std::io::{self, Read, Write};
use std::net::TcpListener;
use std::panic;
use std::process::Command;

use baseline::Cli;
use baseline::github::fake::{FakeOrg, FakeRepo};
use baseline::monitoring;
use clap::Parser;
use common::DefinitionDir;
use sentry::ClientOptions;
use sentry::test::{with_captured_events, with_captured_events_options};

#[test]
fn a_failed_run_is_one_event_grouped_by_its_repo_or_as_outside_any() {
    // A `Cargo.toml` asks for a `rust` layer this definition lacks.
    let definition = DefinitionDir::new().file("layers/base/synced/LICENSE", "Apache License\n");
    let app = FakeRepo::new("app").with_file("Cargo.toml", "[package]\n");
    let mut org = FakeOrg::new("whmade").with_repo(app);
    let mut report = |args: &[&str]| {
        let (result, _) = definition.run_check(&mut org, args);
        monitoring::report_failed_run(&result.expect_err("the run fails"));
    };

    let events = with_captured_events(|| {
        report(&[]);
        report(&["--repo", "gone"]);
    });

    let [in_app, outside] = events.try_into().expect("an event per run");

    let chain = in_app.exception.iter().flat_map(|error| &error.value);
    let cause = "the baseline definition has no layer rust";
    assert!(chain.eq([cause, "checking whmade/app"]), "{in_app:?}");
    let groups = [&*in_app.fingerprint, &*outside.fingerprint].map(|group| group.join("/"));
    assert_eq!(groups, ["failed run/checking/whmade/app", "failed run"]);
}

/// Output that panics on the first write.
struct Panicking;

impl Write for Panicking {
    fn write(&mut self, _: &[u8]) -> io::Result<usize> {
        panic!("oh no");
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[test]
fn a_panic_is_one_event_grouped_by_its_place_and_the_repo() {
    let run = || {
        let cli = Cli::parse_from(["baseline", "automerge", "--releases", "unused"]);
        let mut org = FakeOrg::new("whmade").with_repo(FakeRepo::new("app"));
        baseline::run(cli, &mut org, &mut Panicking).expect("a panic");
    };

    // `sentry::init` applies the defaults too.
    let options = sentry::apply_defaults(ClientOptions::new());
    let events = with_captured_events_options(|| drop(panic::catch_unwind(run)), options);

    let [event] = events.try_into().expect("one event");
    assert_eq!(event.exception[0].value.as_deref(), Some("oh no"));
    assert_eq!(*event.fingerprint, ["{{ default }}", "whmade/app"]);
}

/// What `assert_check_fails` expects on stderr, Sentry or not.
const FAILURE: &str = "Error: reading /missing/layers\n\nCaused by:\n    \
                       No such file or directory (os error 2)\n";

/// Asserts that a `baseline check` with `env`, which fails before it reads
/// GitHub, prints only `stderr`.
fn assert_check_fails(env: &[(&str, &str)], stderr: &str) {
    let output = Command::new(env!("CARGO_BIN_EXE_baseline"))
        .args(["--definition", "/missing", "check", "--dry-run"])
        .env_clear()
        .env("GH_TOKEN", "unused")
        .envs(env.iter().copied())
        .output()
        .expect("baseline starts");
    assert_eq!(String::from_utf8_lossy(&output.stderr), stderr);
    assert_eq!(String::from_utf8_lossy(&output.stdout), "");
    assert_eq!(output.status.code(), Some(1));
}

#[test]
fn without_a_valid_dsn_a_failed_run_exits_as_it_would_without_sentry() {
    assert_check_fails(&[], FAILURE);
    assert_check_fails(&[("SENTRY_DSN", "")], FAILURE);
    let stderr = format!("Sentry is off, SENTRY_DSN is invalid: no valid url provided\n{FAILURE}");
    assert_check_fails(&[("SENTRY_DSN", "https://secret@/1")], &stderr);
}

#[test]
fn a_failed_run_sends_its_event_before_the_process_exits() {
    let listener = TcpListener::bind("127.0.0.1:0").expect("a free port");
    let dsn = format!("http://key@{}/1", listener.local_addr().expect("address"));

    // Nobody answers: what the process sent before it gave up stays queued.
    assert_check_fails(&[("SENTRY_DSN", &dsn)], FAILURE);

    listener.set_nonblocking(true).expect("nonblocking");
    let (mut stream, _) = listener.accept().expect("a connection");
    let mut request = String::new();
    stream.read_to_string(&mut request).expect("a request");
    assert_eq!(request.matches(r#""type":"event""#).count(), 1, "{request}");
    assert!(request.contains("reading /missing/layers"), "{request}");
}
