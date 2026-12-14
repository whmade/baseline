//! Names the checks a PR renames although the repo's rulesets require them:
//! the old name never reports on the PR, so GitHub blocks its merge.

/// Starts the section about renamed checks, which ends at the next
/// heading: none of its other lines starts with `#`.
const HEADING: &str = "### Renamed required checks";

/// The PR body `body`, with LF line endings, without the section about
/// renamed checks.
pub fn without_section(body: &str) -> String {
    let body = body.replace("\r\n", "\n");
    if let Some((before, rest)) = body.split_once(&format!("\n{HEADING}\n"))
        && let Some(end) = rest.find("\n#")
    {
        return format!("{before}{}", &rest[end..]);
    }
    body
}
