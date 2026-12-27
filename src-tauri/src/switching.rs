use crate::{
    model::{Phase, Progress, Result},
    processes::Identity,
};
use std::{
    process::Child,
    sync::{Arc, atomic::AtomicBool, mpsc::Receiver},
    time::{Duration, Instant},
};
use uuid::Uuid;

// Each stage carries only the evidence needed by its next transition.
pub enum Stage {
    Create {
        name: String,
        email: String,
        color: u8,
    },
    Validate,
    Close(Identity),
    WaitExit {
        identity: Identity,
        retry_at: Instant,
        retries: u8,
    },
    ReleaseOriginal(Identity),
    Original(Identity, Receiver<Result<()>>),
    Shutdown(Receiver<Result<()>>),
    Release,
    Import(Receiver<Result<()>>, Arc<AtomicBool>),
    FinishImport(Result<()>),
    Launch,
    WaitWindow {
        child: Child,
        identity: Identity,
    },
    Verify(Identity),
}

impl Stage {
    pub fn phase(&self) -> Phase {
        match self {
            Self::Create { .. } => Phase::Creating,
            Self::Validate => Phase::Validating,
            Self::Close(_) => Phase::Closing,
            Self::WaitExit { .. }
            | Self::Shutdown(_)
            | Self::ReleaseOriginal(_)
            | Self::Original(..) => Phase::WaitingForExit,
            Self::Release => Phase::Releasing,
            Self::Import(..) | Self::FinishImport(_) => Phase::Importing,
            Self::Launch => Phase::Launching,
            Self::WaitWindow { .. } => Phase::WaitingForWindow,
            Self::Verify(_) => Phase::Verifying,
        }
    }
}

pub struct Switch {
    pub imported: bool,
    pub import: bool,
    pub target: Option<Uuid>,
    pub source: Option<Uuid>,
    pub queued: Option<Uuid>,
    pub deadline: Instant,
    pub stage: Stage,
}

impl Switch {
    pub fn new(target: Option<Uuid>, source: Option<Uuid>) -> Self {
        Self {
            imported: false,
            import: false,
            target,
            source,
            queued: None,
            deadline: Instant::now() + Duration::from_secs(20),
            stage: Stage::Validate,
        }
    }

    pub fn progress(&self) -> Progress {
        Progress {
            target: self.target,
            source: self.source,
            phase: self.stage.phase(),
            queued: self.queued,
        }
    }

    pub fn choose(&mut self, id: Uuid) {
        self.queued = (self.target != Some(id)).then_some(id);
    }

    pub fn redirect(&mut self) -> bool {
        if let Some(id) = self.queued.take() {
            self.imported = false;
            self.import = false;
            self.target = Some(id);
            self.stage = Stage::Validate;
            self.deadline = Instant::now() + Duration::from_secs(20);
            true
        } else {
            false
        }
    }

    pub fn cancel(&mut self) -> Result<bool> {
        match self.stage {
            Stage::Import(..)
            | Stage::FinishImport(_)
            | Stage::WaitWindow { .. }
            | Stage::Verify(_) => {
                return Err(crate::model::Fault::Busy);
            }
            _ => {}
        }
        self.queued = None;
        self.target = None;
        self.import = false;
        Ok(!matches!(
            self.stage,
            Stage::WaitExit { .. }
                | Stage::Shutdown(_)
                | Stage::Original(..)
                | Stage::ReleaseOriginal(_)
                | Stage::Release
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_the_most_recent_selection_survives() {
        let (a, b, c) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());
        let mut op = Switch::new(Some(a), None);
        op.choose(b);
        op.choose(c);
        assert_eq!(op.queued, Some(c));
        op.choose(a);
        assert_eq!(op.queued, None);
        op.choose(c);
        op.redirect();
        assert_eq!(op.target, Some(c));
        assert!(matches!(op.stage, Stage::Validate));
    }
    #[test]
    fn cancellation_drains_a_close_in_progress_and_accepts_a_new_target() {
        let previous = Uuid::new_v4();
        let destination = Uuid::new_v4();
        let next = Uuid::new_v4();
        let mut op = Switch::new(Some(destination), Some(previous));
        op.stage = Stage::WaitExit {
            identity: Identity {
                pid: 42,
                created: 123,
            },
            retry_at: Instant::now(),
            retries: 0,
        };
        op.choose(next);
        assert_eq!(op.cancel(), Ok(false));
        assert_eq!(
            (op.target, op.queued, op.source),
            (None, None, Some(previous))
        );
        assert!(matches!(op.stage, Stage::WaitExit { .. }));
        op.choose(next);
        assert_eq!(op.progress().queued, Some(next));
    }

    #[test]
    fn rejected_cancellation_preserves_the_queued_account() {
        let next = Uuid::new_v4();
        let mut op = Switch::new(Some(Uuid::new_v4()), None);
        op.stage = Stage::FinishImport(Ok(()));
        op.choose(next);
        assert_eq!(op.cancel(), Err(crate::model::Fault::Busy));
        assert_eq!(op.queued, Some(next));
    }

    #[test]
    fn a_new_target_gets_its_own_deadline() {
        let next = Uuid::new_v4();
        let mut op = Switch::new(Some(Uuid::new_v4()), None);
        op.deadline = Instant::now();
        let old_deadline = op.deadline;
        op.choose(next);
        assert!(op.redirect());
        assert_eq!(op.target, Some(next));
        assert!(op.deadline > old_deadline);
    }
}
