use std::fs;

use baseline::Cli;
use baseline::github::fake::FakeOrg;
use clap::Parser;
use tempfile::TempDir;

/// A baseline definition directory in a temp dir.
pub struct DefinitionDir {
    dir: TempDir,
}

impl DefinitionDir {
    pub fn new() -> Self {
        Self {
            dir: TempDir::new().expect("temp dir"),
        }
    }

    /// Adds a file at `path`, relative to the definition root.
    pub fn file(self, path: &str, content: &str) -> Self {
        let path = self.dir.path().join(path);
        fs::create_dir_all(path.parent().expect("file has a parent dir")).expect("create dirs");
        fs::write(path, content).expect("write file");
        self
    }

    /// Runs `baseline check <args>` against `org` and returns its output.
    pub fn check(&self, org: &mut FakeOrg, args: &[&str]) -> String {
        let (result, out) = self.run_check(org, args);
        result.expect("check succeeds");
        out
    }

    /// Runs `baseline check <args>` against `org`, expecting it to fail, and
    /// returns the error.
    pub fn check_error(&self, org: &mut FakeOrg, args: &[&str]) -> String {
        let (result, _) = self.run_check(org, args);
        format!("{:#}", result.expect_err("check fails"))
    }

    fn run_check(&self, org: &mut FakeOrg, args: &[&str]) -> (anyhow::Result<()>, String) {
        let definition = self.dir.path().to_str().expect("utf-8 temp path");
        let argv = ["baseline", "--definition", definition, "check"]
            .into_iter()
            .chain(args.iter().copied());
        let cli = Cli::try_parse_from(argv).expect("valid command line");
        let mut out = Vec::new();
        let result = baseline::run(cli, org, &mut out);
        (result, String::from_utf8(out).expect("utf-8 output"))
    }
}
