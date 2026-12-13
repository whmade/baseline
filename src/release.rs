//! The baseline releases.

/// The org's repo holding the reusable workflows; callers pin one of its
/// releases.
pub const BASELINE_REPO: &str = "baseline";

/// The numbers of a release tag like `v1.2.3`, `None` for anything else.
pub fn version(tag: &str) -> Option<[u64; 3]> {
    let numbers: Option<Vec<u64>> = tag
        .strip_prefix('v')?
        .split('.')
        .map(|number| {
            let digits = number.bytes().all(|byte| byte.is_ascii_digit());
            number.parse().ok().filter(|_| digits)
        })
        .collect();
    numbers?.try_into().ok()
}
