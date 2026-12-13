//! Report markers: a hidden HTML comment at the end of every PR and issue
//! the check opens, naming the check ids it reports, so later runs find it.
//!
//! ```text
//! <!-- baseline-report bundle
//! file:LICENSE
//! file:README.md
//! -->
//! ```
//!
//! The first word is the scope: `bundle` for a new repo's bundle, `item`
//! for the report of one drifted item of an adopted repo and for its update
//! to a release.

use std::fmt;

use crate::check_id::CheckId;

const START: &str = "<!-- baseline-report ";
const END: &str = "-->";

/// What a report covers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope {
    /// The one PR or issue a new repo gets for all its drift.
    Bundle,
    /// The PR or issue an adopted repo gets for one drifted item, and its
    /// update PR.
    Item,
}

/// Whether a report is a PR or an issue.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    PullRequest,
    Issue,
}

pub struct Marker {
    pub scope: Scope,
    pub check_ids: Vec<CheckId>,
}

/// The open PRs and issues of a repo that carry a marker. Reports without
/// one were not opened by the check and are none of its business.
pub struct OpenReports(Vec<(Kind, u64, Marker)>);

impl Marker {
    /// The marker in a PR or issue body, if it has one.
    pub fn find(body: &str) -> Option<Self> {
        let (_, rest) = body.split_once(START)?;
        let (inside, _) = rest.split_once(END)?;
        let mut lines = inside.lines().map(str::trim);
        let scope = match lines.next()? {
            "bundle" => Scope::Bundle,
            "item" => Scope::Item,
            _ => return None,
        };
        let check_ids = lines
            .filter(|line| !line.is_empty())
            .map(CheckId::from_text)
            .collect();
        Some(Self { scope, check_ids })
    }
}

impl OpenReports {
    /// Indexes open PRs and issues, given as (kind, number, body).
    pub fn new<'a>(reports: impl IntoIterator<Item = (Kind, u64, &'a str)>) -> Self {
        Self(
            reports
                .into_iter()
                .filter_map(|(kind, number, body)| Some((kind, number, Marker::find(body)?)))
                .collect(),
        )
    }

    /// The number of the open bundle PR or bundle issue, if there is one.
    pub fn bundle(&self, kind: Kind) -> Option<u64> {
        self.0
            .iter()
            .find(|(of, _, marker)| *of == kind && marker.scope == Scope::Bundle)
            .map(|(_, number, _)| *number)
    }

    /// The number of an open report that covers `check_id`.
    pub fn covering(&self, check_id: &CheckId) -> Option<u64> {
        self.0
            .iter()
            .find(|(_, _, marker)| marker.check_ids.contains(check_id))
            .map(|(_, number, _)| *number)
    }
}

impl fmt::Display for Marker {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let scope = match self.scope {
            Scope::Bundle => "bundle",
            Scope::Item => "item",
        };
        writeln!(f, "{START}{scope}")?;
        for check_id in &self.check_ids {
            writeln!(f, "{check_id}")?;
        }
        writeln!(f, "{END}")
    }
}
