//! The asynchronous command seam for SSH storage calls (D-14).
//!
//! A command submits one [`IoJob`] through [`IoSubmit`]. A worker runs the
//! blocking storage call and answers one [`IoReply`]. The view matches the
//! reply with its tab, pane, session, and generation.

use std::sync::Mutex;

use bower_shared::{Listing, Location, OwnerNames, PaneId, SshSession, TabId};

use crate::plan::Plan;

/// One asynchronous storage job for the view worker (D-14).
pub struct IoJob {
    /// The tab that waits for the reply.
    pub tab: TabId,
    /// The pane that waits for the reply.
    pub pane: PaneId,
    /// The tab session that owns the connection.
    pub session: SshSession,
    /// The slot generation of the job.
    pub generation: u64,
    /// The blocking storage work.
    pub work: Box<dyn FnOnce() -> IoReply + Send>,
}

/// The submit seam that a command uses for SSH storage calls (D-14).
pub trait IoSubmit: Send + Sync {
    /// Send one job to the worker.
    fn submit(&self, job: IoJob);
}

#[derive(Clone, Debug, PartialEq)]
/// One reply from the view worker (D-14).
pub enum IoReply {
    /// One directory listing.
    Listing {
        tab: TabId,
        pane: PaneId,
        session: SshSession,
        at: Location,
        listing: Listing,
        generation: u64,
    },
    /// One plan that the command built.
    Plan {
        tab: TabId,
        pane: PaneId,
        session: SshSession,
        plan: Plan,
        generation: u64,
    },
    /// One failed call.
    Error {
        tab: TabId,
        pane: PaneId,
        session: SshSession,
        message: String,
        generation: u64,
    },
    /// One owner name lookup reply (R-12, D-9).
    Owners {
        tab: TabId,
        pane: PaneId,
        session: SshSession,
        names: OwnerNames,
        generation: u64,
    },
}

impl IoReply {
    /// The tab, pane, session, and generation of the reply.
    pub fn tag(&self) -> (TabId, PaneId, SshSession, u64) {
        match self {
            IoReply::Listing {
                tab,
                pane,
                session,
                generation,
                ..
            }
            | IoReply::Plan {
                tab,
                pane,
                session,
                generation,
                ..
            }
            | IoReply::Error {
                tab,
                pane,
                session,
                generation,
                ..
            }
            | IoReply::Owners {
                tab,
                pane,
                session,
                generation,
                ..
            } => (*tab, *pane, *session, *generation),
        }
    }

    /// True when the reply matches the waiting job identity (R-15, N-1).
    pub fn matches(&self, tab: TabId, pane: PaneId, session: SshSession, generation: u64) -> bool {
        self.tag() == (tab, pane, session, generation)
    }

    /// Give the reply when it matches the waiting job, or drop it as stale.
    pub fn accept(
        self,
        tab: TabId,
        pane: PaneId,
        session: SshSession,
        generation: u64,
    ) -> Option<Self> {
        self.matches(tab, pane, session, generation).then_some(self)
    }
}

/// An inline test submit that runs each job and keeps its reply (D-14).
#[derive(Default)]
pub struct InlineSubmit {
    replies: Mutex<Vec<IoReply>>,
}

impl InlineSubmit {
    /// One inline submit with no reply.
    pub fn new() -> Self {
        Self::default()
    }

    /// Take every reply in submission order.
    pub fn take(&self) -> Vec<IoReply> {
        let mut guard = self
            .replies
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        std::mem::take(&mut *guard)
    }
}

impl IoSubmit for InlineSubmit {
    fn submit(&self, job: IoJob) {
        let reply = (job.work)();
        let mut guard = self
            .replies
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        guard.push(reply);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reply(plan_reply: bool) -> IoReply {
        let at = Location::new_local("/tmp");
        if plan_reply {
            IoReply::Plan {
                tab: TabId(1),
                pane: PaneId(2),
                session: SshSession(4),
                plan: Plan {
                    kind: crate::plan::PlanKind::Copy,
                    items: Vec::new(),
                    total_bytes: None,
                },
                generation: 5,
            }
        } else {
            IoReply::Listing {
                tab: TabId(1),
                pane: PaneId(2),
                session: SshSession(4),
                listing: Listing::empty(at.clone(), 1),
                at,
                generation: 5,
            }
        }
    }

    #[test]
    fn io_submit_inline_runs_a_job_and_returns_the_reply() {
        let inline = InlineSubmit::new();
        let at = Location::new_local("/tmp");
        inline.submit(IoJob {
            tab: TabId(1),
            pane: PaneId(2),
            session: SshSession(4),
            generation: 5,
            work: Box::new(move || IoReply::Listing {
                tab: TabId(1),
                pane: PaneId(2),
                session: SshSession(4),
                listing: Listing::empty(at.clone(), 1),
                at,
                generation: 5,
            }),
        });
        let replies = inline.take();
        assert_eq!(replies.len(), 1);
        let reply = &replies[0];
        assert!(reply.matches(TabId(1), PaneId(2), SshSession(4), 5));
        assert_eq!(reply.tag(), (TabId(1), PaneId(2), SshSession(4), 5));
        match reply {
            IoReply::Listing { at, listing, .. } => {
                assert_eq!(at, &Location::new_local("/tmp"));
                assert!(listing.is_empty());
            }
            other => panic!("expected a listing reply, got {other:?}"),
        }
    }

    #[test]
    fn io_submit_drops_a_stale_reply() {
        for stale in [false, true] {
            let reply = reply(stale);
            assert!(reply.matches(TabId(1), PaneId(2), SshSession(4), 5));
            assert!(
                reply
                    .clone()
                    .accept(TabId(1), PaneId(2), SshSession(4), 5)
                    .is_some()
            );
            for tag in [
                (TabId(9), PaneId(2), SshSession(4), 5),
                (TabId(1), PaneId(9), SshSession(4), 5),
                (TabId(1), PaneId(2), SshSession(9), 5),
                (TabId(1), PaneId(2), SshSession(4), 6),
            ] {
                assert!(!reply.matches(tag.0, tag.1, tag.2, tag.3));
                assert!(reply.clone().accept(tag.0, tag.1, tag.2, tag.3).is_none());
            }
        }
    }
}
