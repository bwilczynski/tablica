//! Twydo tasks, read through the gateway's WebSocket JSON-RPC as a read-only display device.

pub mod client;

use std::collections::HashSet;

use chrono::{DateTime, FixedOffset, NaiveDate};
use serde::{Deserialize, Serialize};

/// What went wrong reading Twydo. Messages never carry the key or task titles.
#[derive(Debug, Clone, PartialEq)]
pub enum TwydoError {
    Connect(String),
    /// The gateway refused a request: the JSON-RPC code and, when it is a short
    /// token, `error.data.kind`. The gateway's message text is never kept.
    Rpc {
        code: i64,
        kind: Option<String>,
    },
    /// `POST /pair` answered with a non-200 status.
    PairRefused {
        status: u16,
        reason: &'static str,
    },
    Protocol(&'static str),
    /// The three views came from different states of the daemon.
    Incoherent,
}

impl std::fmt::Display for TwydoError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Connect(m) => write!(f, "twydo connection failed: {m}"),
            Self::Rpc {
                code,
                kind: Some(kind),
            } => write!(f, "twydo refused ({code}, {kind})"),
            Self::Rpc { code, kind: None } => write!(f, "twydo refused ({code})"),
            Self::PairRefused { status, reason } => {
                write!(f, "twydo pairing refused ({status}): {reason}")
            }
            Self::Protocol(m) => write!(f, "twydo protocol error: {m}"),
            Self::Incoherent => write!(f, "twydo views were not from one state"),
        }
    }
}

impl std::error::Error for TwydoError {}

/// `views.get` result; unknown fields are ignored.
#[derive(Debug, Clone, Deserialize)]
pub(crate) struct ViewsGetResult {
    pub epoch: String,
    pub revision: u64,
    /// Absent from older daemons; then derived from `now`.
    #[serde(default)]
    pub today: Option<NaiveDate>,
    pub now: DateTime<FixedOffset>,
    pub sections: Vec<ViewSection>,
    #[serde(default)]
    pub sync: Option<SyncSummary>,
}

impl ViewsGetResult {
    fn today(&self) -> NaiveDate {
        self.today.unwrap_or_else(|| self.now.date_naive())
    }
}

#[derive(Debug, Clone, Deserialize)]
pub(crate) struct ViewSection {
    /// Open set, so a string.
    pub group: String,
    #[serde(default)]
    pub date: Option<NaiveDate>,
    pub rows: Vec<ViewRow>,
}

#[derive(Debug, Clone, Deserialize)]
pub(crate) struct ViewRow {
    pub uid: String,
    pub title: String,
    pub depth: u8,
    pub kind: String,
    #[serde(default)]
    pub due: Option<String>,
    pub completed: bool,
}

#[derive(Debug, Clone, Deserialize)]
pub(crate) struct SyncSummary {
    pub attention: bool,
    #[serde(default)]
    pub headline: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TaskKind {
    Task,
    Checklist,
    Project,
}

impl TaskKind {
    fn parse(s: &str) -> Self {
        match s {
            "Checklist" => Self::Checklist,
            "Project" => Self::Project,
            _ => Self::Task,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TaskRow {
    pub uid: String,
    pub title: String,
    pub kind: TaskKind,
    pub due: Option<String>,
    pub completed: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TwydoSnapshot {
    pub today: NaiveDate,
    pub overdue: Vec<TaskRow>,
    /// Today, tomorrow, the day after (open rows only).
    pub days: [Vec<TaskRow>; 3],
    pub completed_today: Vec<TaskRow>,
    /// `Some(headline or "")` when sync needs attention.
    pub sync_attention: Option<String>,
}

const DAY_GROUPS: [&str; 3] = ["today", "tomorrow", "day_after_tomorrow"];

/// Top-level rows of the sections accepted by `keep`, skipping uids already `seen`.
fn collect(
    sections: &[ViewSection],
    seen: &mut HashSet<String>,
    open_only: bool,
    keep: impl Fn(&ViewSection) -> bool,
) -> Vec<TaskRow> {
    let mut out = Vec::new();
    for row in sections
        .iter()
        .filter(|s| keep(s))
        .flat_map(|s| &s.rows)
        .filter(|r| r.depth == 0 && !(open_only && r.completed))
    {
        if seen.insert(row.uid.clone()) {
            out.push(TaskRow {
                uid: row.uid.clone(),
                title: row.title.clone(),
                kind: TaskKind::parse(&row.kind),
                due: row.due.clone(),
                completed: row.completed,
            });
        }
    }
    out
}

/// Combine the `next_3_days`, `today` and `done` views of one daemon state.
pub(crate) fn assemble(
    next3: ViewsGetResult,
    today_view: ViewsGetResult,
    done: ViewsGetResult,
) -> Result<TwydoSnapshot, TwydoError> {
    let today = next3.today();
    let same = |v: &ViewsGetResult| {
        v.epoch == next3.epoch && v.revision == next3.revision && v.today() == today
    };
    if !same(&today_view) || !same(&done) {
        return Err(TwydoError::Incoherent);
    }

    // Precedence completed > overdue > day section: collect in that order.
    let mut seen = HashSet::new();
    let completed_today = collect(&done.sections, &mut seen, false, |s| {
        s.group == "completed" && s.date == Some(today)
    });
    let overdue = collect(&today_view.sections, &mut seen, true, |s| {
        s.group == "overdue"
    });
    let days = DAY_GROUPS.map(|g| collect(&next3.sections, &mut seen, true, |s| s.group == g));

    let sync_attention = [&next3, &today_view, &done]
        .into_iter()
        .filter_map(|v| v.sync.as_ref())
        .find(|s| s.attention)
        .map(|s| s.headline.clone().unwrap_or_default());

    Ok(TwydoSnapshot {
        today,
        overdue,
        days,
        completed_today,
        sync_attention,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(s: &str) -> NaiveDate {
        s.parse().unwrap()
    }

    fn row(uid: &str, depth: u8) -> ViewRow {
        ViewRow {
            uid: uid.into(),
            title: format!("title {uid}"),
            depth,
            kind: "Task".into(),
            due: None,
            completed: false,
        }
    }

    fn section(group: &str, date: Option<&str>, rows: Vec<ViewRow>) -> ViewSection {
        ViewSection {
            group: group.into(),
            date: date.map(d),
            rows,
        }
    }

    fn view(revision: u64, today: &str, sections: Vec<ViewSection>) -> ViewsGetResult {
        ViewsGetResult {
            epoch: "e1".into(),
            revision,
            today: Some(d(today)),
            now: "2026-11-29T08:00:00+01:00".parse().unwrap(),
            sections,
            sync: None,
        }
    }

    fn empty(revision: u64, today: &str) -> ViewsGetResult {
        view(revision, today, vec![])
    }

    fn uids(rows: &[TaskRow]) -> Vec<&str> {
        rows.iter().map(|r| r.uid.as_str()).collect()
    }

    #[test]
    fn assemble_maps_sections_to_days() {
        let next3 = view(
            5,
            "2026-11-29",
            vec![
                section("today", Some("2026-11-29"), vec![row("a", 0)]),
                section("tomorrow", Some("2026-11-30"), vec![row("b", 0)]),
                section("day_after_tomorrow", Some("2026-12-01"), vec![row("c", 0)]),
                section("later", None, vec![row("z", 0)]),
            ],
        );
        let snap = assemble(next3, empty(5, "2026-11-29"), empty(5, "2026-11-29")).unwrap();
        assert_eq!(snap.today, d("2026-11-29"));
        assert_eq!(uids(&snap.days[0]), ["a"]);
        assert_eq!(uids(&snap.days[1]), ["b"]);
        assert_eq!(uids(&snap.days[2]), ["c"]);
        assert!(snap.overdue.is_empty() && snap.completed_today.is_empty());
    }

    #[test]
    fn assemble_skips_child_rows() {
        let next3 = view(
            5,
            "2026-11-29",
            vec![section(
                "today",
                None,
                vec![row("a", 0), row("child", 1), row("b", 0)],
            )],
        );
        let snap = assemble(next3, empty(5, "2026-11-29"), empty(5, "2026-11-29")).unwrap();
        assert_eq!(uids(&snap.days[0]), ["a", "b"]);
    }

    #[test]
    fn completed_today_only() {
        let done = view(
            5,
            "2026-11-29",
            vec![
                section("completed", Some("2026-11-28"), vec![row("old", 0)]),
                section("completed", Some("2026-11-29"), vec![row("new", 0)]),
            ],
        );
        let snap = assemble(empty(5, "2026-11-29"), empty(5, "2026-11-29"), done).unwrap();
        assert_eq!(uids(&snap.completed_today), ["new"]);
    }

    #[test]
    fn dedupe_prefers_overdue_over_day() {
        let next3 = view(
            5,
            "2026-11-29",
            vec![section("today", None, vec![row("x", 0), row("y", 0)])],
        );
        let today_view = view(
            5,
            "2026-11-29",
            vec![section("overdue", None, vec![row("x", 0)])],
        );
        let snap = assemble(next3, today_view, empty(5, "2026-11-29")).unwrap();
        assert_eq!(uids(&snap.overdue), ["x"]);
        assert_eq!(uids(&snap.days[0]), ["y"]);
    }

    #[test]
    fn dedupe_prefers_completed() {
        let mut finished = row("x", 0);
        finished.completed = true;
        let next3 = view(
            5,
            "2026-11-29",
            vec![section("today", None, vec![row("x", 0)])],
        );
        let today_view = view(
            5,
            "2026-11-29",
            vec![section("overdue", None, vec![row("x", 0), row("o", 0)])],
        );
        let done = view(
            5,
            "2026-11-29",
            vec![section("completed", Some("2026-11-29"), vec![finished])],
        );
        let snap = assemble(next3, today_view, done).unwrap();
        assert_eq!(uids(&snap.completed_today), ["x"]);
        assert_eq!(uids(&snap.overdue), ["o"]);
        assert!(snap.days[0].is_empty());
    }

    #[test]
    fn incoherent_revision_is_rejected() {
        let r = assemble(
            empty(5, "2026-11-29"),
            empty(6, "2026-11-29"),
            empty(5, "2026-11-29"),
        );
        assert_eq!(r.unwrap_err(), TwydoError::Incoherent);
    }

    #[test]
    fn incoherent_today_is_rejected() {
        let r = assemble(
            empty(5, "2026-11-29"),
            empty(5, "2026-11-29"),
            empty(5, "2026-11-30"),
        );
        assert_eq!(r.unwrap_err(), TwydoError::Incoherent);
    }

    #[test]
    fn sync_attention_carries_headline() {
        let mut next3 = empty(5, "2026-11-29");
        next3.sync = Some(SyncSummary {
            attention: true,
            headline: Some("Sync stalled".into()),
        });
        let snap = assemble(next3, empty(5, "2026-11-29"), empty(5, "2026-11-29")).unwrap();
        assert_eq!(snap.sync_attention.as_deref(), Some("Sync stalled"));
    }

    #[test]
    fn missing_today_falls_back_to_now() {
        let mut v = empty(5, "2026-11-29");
        v.today = None;
        assert_eq!(v.today(), d("2026-11-29"));
    }
}
