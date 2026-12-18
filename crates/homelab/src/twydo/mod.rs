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
        }
    }
}

impl std::error::Error for TwydoError {}

/// `views.get` result; unknown fields are ignored.
#[derive(Debug, Clone, Deserialize)]
pub(crate) struct ViewsGetResult {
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

    /// A protocol 5 reply, as a 0.7 gateway (which ignores `?generation=`) sends.
    pub(crate) fn is_protocol_5(&self) -> bool {
        self.sections
            .iter()
            .flat_map(|s| &s.rows)
            .any(|r| r.kind.is_some())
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
    #[serde(default)]
    pub due: Option<String>,
    pub completed: bool,
    #[serde(default)]
    pub due_date: Option<NaiveDate>,
    /// Absent or null for a task without subtasks.
    #[serde(default)]
    pub subtasks: Option<SubtaskCount>,
    /// Only protocol 5 rows carry a kind: its presence marks a Twydo older than 0.8.
    #[serde(default)]
    pub kind: Option<serde::de::IgnoredAny>,
}

/// A row's subtasks; only whether there are any is shown.
#[derive(Debug, Clone, Deserialize)]
pub(crate) struct SubtaskCount {
    pub total: u32,
}

#[derive(Debug, Clone, Deserialize)]
pub(crate) struct SyncSummary {
    pub attention: bool,
    #[serde(default)]
    pub headline: Option<String>,
}

/// How a row is drawn. Protocol 6 has no task kinds: a task with subtasks is a
/// `Project`. `Checklist` is kept so snapshots cached by older versions still load.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TaskKind {
    Task,
    Checklist,
    Project,
}

impl TaskKind {
    fn of(row: &ViewRow) -> Self {
        match &row.subtasks {
            Some(s) if s.total > 0 => Self::Project,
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
    #[serde(default)]
    pub due_date: Option<NaiveDate>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TwydoSnapshot {
    pub today: NaiveDate,
    pub overdue: Vec<TaskRow>,
    /// Today, tomorrow, the day after (open rows only).
    pub days: [Vec<TaskRow>; 3],
    pub completed_today: Vec<TaskRow>,
    /// Rows of `next7_days`, `next2_weeks`, `next30_days` and `future`, in received order.
    pub upcoming: Vec<TaskRow>,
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
                kind: TaskKind::of(row),
                due: row.due.clone(),
                completed: row.completed,
                due_date: row.due_date,
            });
        }
    }
    out
}

const UPCOMING_GROUPS: [&str; 4] = ["next7_days", "next2_weeks", "next30_days", "future"];

/// Map the sections of one `dashboard` view to a snapshot.
pub(crate) fn assemble(view: ViewsGetResult) -> TwydoSnapshot {
    let today = view.today();

    // Precedence completed > overdue > day section > upcoming: collect in that order.
    let mut seen = HashSet::new();
    let completed_today = collect(&view.sections, &mut seen, false, |s| {
        s.group == "completed" && s.date == Some(today)
    });
    let overdue = collect(&view.sections, &mut seen, true, |s| s.group == "overdue");
    let days = DAY_GROUPS.map(|g| collect(&view.sections, &mut seen, true, |s| s.group == g));
    let upcoming = collect(&view.sections, &mut seen, true, |s| {
        UPCOMING_GROUPS.contains(&s.group.as_str())
    });

    let sync_attention = view
        .sync
        .as_ref()
        .filter(|s| s.attention)
        .map(|s| s.headline.clone().unwrap_or_default());

    TwydoSnapshot {
        today,
        overdue,
        days,
        completed_today,
        upcoming,
        sync_attention,
    }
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
            due: None,
            completed: false,
            due_date: None,
            subtasks: None,
            kind: None,
        }
    }

    fn section(group: &str, date: Option<&str>, rows: Vec<ViewRow>) -> ViewSection {
        ViewSection {
            group: group.into(),
            date: date.map(d),
            rows,
        }
    }

    fn view(sections: Vec<ViewSection>) -> ViewsGetResult {
        ViewsGetResult {
            today: Some(d("2026-11-29")),
            now: "2026-11-29T08:00:00+01:00".parse().unwrap(),
            sections,
            sync: None,
        }
    }

    fn uids(rows: &[TaskRow]) -> Vec<&str> {
        rows.iter().map(|r| r.uid.as_str()).collect()
    }

    #[test]
    fn assemble_maps_sections_to_fields() {
        let mut far = row("u3", 0);
        far.due_date = Some(d("2027-01-15"));
        let mut near = row("u1", 0);
        near.due_date = Some(d("2026-12-03"));
        let snap = assemble(view(vec![
            section("overdue", None, vec![row("o", 0)]),
            section("today", Some("2026-11-29"), vec![row("a", 0)]),
            section("completed", Some("2026-11-29"), vec![row("c", 0)]),
            section("tomorrow", Some("2026-11-30"), vec![row("b", 0)]),
            section("day_after_tomorrow", Some("2026-12-01"), vec![row("e", 0)]),
            section("next7_days", None, vec![near]),
            section("next2_weeks", None, vec![row("u2", 0)]),
            section("next30_days", None, vec![]),
            section("future", None, vec![far]),
            section("later", None, vec![row("z", 0)]),
        ]));
        assert_eq!(snap.today, d("2026-11-29"));
        assert_eq!(uids(&snap.overdue), ["o"]);
        assert_eq!(uids(&snap.days[0]), ["a"]);
        assert_eq!(uids(&snap.days[1]), ["b"]);
        assert_eq!(uids(&snap.days[2]), ["e"]);
        assert_eq!(uids(&snap.completed_today), ["c"]);
        assert_eq!(uids(&snap.upcoming), ["u1", "u2", "u3"]);
        assert_eq!(snap.upcoming[0].due_date, Some(d("2026-12-03")));
        assert_eq!(snap.upcoming[2].due_date, Some(d("2027-01-15")));
    }

    #[test]
    fn assemble_skips_child_rows() {
        let snap = assemble(view(vec![section(
            "today",
            None,
            vec![row("a", 0), row("child", 1), row("b", 0)],
        )]));
        assert_eq!(uids(&snap.days[0]), ["a", "b"]);
    }

    #[test]
    fn completed_today_only() {
        let snap = assemble(view(vec![
            section("completed", Some("2026-11-28"), vec![row("old", 0)]),
            section("completed", Some("2026-11-29"), vec![row("new", 0)]),
        ]));
        assert_eq!(uids(&snap.completed_today), ["new"]);
    }

    #[test]
    fn sync_attention_carries_headline() {
        let mut v = view(vec![]);
        v.sync = Some(SyncSummary {
            attention: true,
            headline: Some("Sync stalled".into()),
        });
        assert_eq!(assemble(v).sync_attention.as_deref(), Some("Sync stalled"));
    }

    #[test]
    fn missing_today_falls_back_to_now() {
        let mut v = view(vec![]);
        v.today = None;
        assert_eq!(v.today(), d("2026-11-29"));
    }
}
