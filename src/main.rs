use std::io;

use baseline::github::rest::{self, RestOrg};
use clap::Parser;

/// The org whose repos the check keeps in line.
const ORG: &str = "whmade";

fn main() -> anyhow::Result<()> {
    let cli = baseline::Cli::parse();
    let mut github = RestOrg::new(ORG, rest::token()?, cli.dry_run());
    baseline::run(cli, &mut github, &mut io::stdout().lock())
}
