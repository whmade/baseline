use clap::Parser;

fn main() -> anyhow::Result<()> {
    baseline::Cli::parse();
    anyhow::bail!("there is no GitHub port for real orgs yet")
}
