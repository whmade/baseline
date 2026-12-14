Added `cargo-flags` to `.github/baseline.yml`: the flags a repo adds to
`cargo fmt`, `cargo clippy` and `cargo test` in the Rust checks, none by default.
On Windows, clippy and the tests now run in bash instead of PowerShell in every
repo, so they find the tools of Git Bash first in `PATH`.
