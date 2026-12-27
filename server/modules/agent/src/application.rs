//! Domain decisions shared by the ACP adapter and query projections.
#[derive(Debug, Eq, PartialEq)]
pub(crate) enum Strategy {
    Initial,
    Incremental,
    Rebuild,
}
impl Strategy {
    pub fn name(&self) -> &'static str {
        match self {
            Self::Initial => "initial",
            Self::Incremental => "incremental",
            Self::Rebuild => "rebuild",
        }
    }
}
pub(crate) struct HistoryHead {
    pub revision: u64,
    pub target: usize,
}
pub(crate) struct Binding {
    pub revision: u64,
    pub synced: usize,
    pub resumed: bool,
}
impl HistoryHead {
    pub fn plan(&self, binding: Option<Binding>) -> Option<(Strategy, usize)> {
        if self.target == 0 {
            return None;
        }
        match binding {
            Some(b) if b.resumed && b.revision == self.revision && b.synced <= self.target => {
                (b.synced != self.target).then_some((Strategy::Incremental, b.synced))
            }
            None if self.revision <= 1 => Some((Strategy::Initial, 0)),
            _ => Some((Strategy::Rebuild, 0)),
        }
    }
}

/// A submitted request is scoped to a chat, independent of its ACP connection.
pub struct TurnIntent {
    pub request_id: String,
    pub digest: String,
    pub user_text: String,
    pub target: Option<crate::managed::context::ScopeTarget>,
    pub content: String,
    pub prefix: Option<String>,
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub(crate) enum Outcome {
    Completed,
    Cancelled,
    Unknown,
}
impl Outcome {
    pub fn classify(reason: Option<&str>, lost_events: bool) -> Self {
        match reason {
            _ if lost_events => Self::Unknown,
            Some("EndTurn") => Self::Completed,
            Some(r) if r.eq_ignore_ascii_case("cancelled") => Self::Cancelled,
            _ => Self::Unknown,
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Self::Completed => "completed",
            Self::Cancelled => "cancelled",
            Self::Unknown => "outcomeUnknown",
        }
    }
}

/// Storage-independent admission decision. Only the storage implementation may
/// acquire a cross-process lease. A replay carries no executable command.
pub(crate) trait TurnStore {
    type Lease;
    type Existing;
    fn lookup(&self, request: &str, digest: &str) -> anyhow::Result<Option<Self::Existing>>;
    fn acquire(&self, request: String, digest: &str) -> anyhow::Result<Self::Lease>;
}
pub(crate) enum Admission<L, R> {
    New(L),
    Replay(R),
}
pub(crate) fn admit<S: TurnStore>(
    store: &S,
    request: String,
    digest: &str,
    busy: bool,
) -> anyhow::Result<Admission<S::Lease, S::Existing>> {
    if let Some(receipt) = store.lookup(&request, digest)? {
        return Ok(Admission::Replay(receipt));
    }
    anyhow::ensure!(!busy, "当前对话有正在执行的任务");
    match store.acquire(request.clone(), digest) {
        Ok(lease) => Ok(Admission::New(lease)),
        Err(error) => match store.lookup(&request, digest)? {
            Some(r) => Ok(Admission::Replay(r)),
            None => Err(error),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_complete_streams_can_advance() {
        assert_eq!(
            Outcome::classify(Some("EndTurn"), false),
            Outcome::Completed
        );
        assert_eq!(Outcome::classify(Some("EndTurn"), true), Outcome::Unknown);
        assert_eq!(
            Outcome::classify(Some("Cancelled"), false),
            Outcome::Cancelled
        );
        assert_eq!(Outcome::classify(None, false), Outcome::Unknown);
    }
    #[test]
    fn only_confirmed_continuity_can_skip_history() {
        let h = HistoryHead {
            revision: 1,
            target: 4,
        };
        let b = |revision, synced, resumed| {
            Some(Binding {
                revision,
                synced,
                resumed,
            })
        };
        assert_eq!(h.plan(None), Some((Strategy::Initial, 0)));
        assert_eq!(h.plan(b(1, 4, true)), None);
        assert_eq!(h.plan(b(1, 2, true)), Some((Strategy::Incremental, 2)));
        for stale in [b(2, 4, true), b(1, 5, true), b(1, 4, false)] {
            assert_eq!(h.plan(stale), Some((Strategy::Rebuild, 0)));
        }
    }
}
