use std::io;

use baseline::Cli;
use baseline::github::rest::{self, RestOrg};
use baseline::monitoring;
use clap::Parser;

/// The org whose repos the check keeps in line.
const ORG: &str = "whmade";

fn main() -> anyhow::Result<()> {
    let cli = Cli::parse();
    monitoring::init();
    let result = run(cli).inspect_err(monitoring::report_failed_run);
    monitoring::flush();
    result
}

fn run(cli: Cli) -> anyhow::Result<()> {
    let mut github = RestOrg::new(ORG, rest::token()?, cli.dry_run());
    baseline::run(cli, &mut github, &mut io::stdout().lock())
}
