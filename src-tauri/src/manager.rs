use crate::{
    desktop::{self, Desktop},
    model::{Action, Fault, Notice, Preferences, Result, Snapshot, Status, UsageSample, validate},
    processes::{Identity, Instance, Running, Scanner, still_running},
    shutdown,
    storage::{Store, log_error, log_event},
    switching::{Stage, Switch},
    usage,
};
use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{Receiver, TryRecvError},
    },
    time::{Duration, Instant},
};
use uuid::Uuid;

pub struct Manager {
    store: Store,
    local: PathBuf,
    scanner: Scanner,
    running: Running,
    operation: Option<Switch>,
    retry_link: bool,
    pending_usage: Option<UsageRead>,
    usage_schedule: usage::Schedule,
    desktop: Desktop,
    pub state: Snapshot,
}

struct UsageRead {
    id: Uuid,
    automatic: bool,
    receiver: Receiver<Result<UsageSample>>,
}

impl Manager {
    #[cfg(test)]
    pub fn simulate_original(&mut self, identity: Identity) {
        assert!(!self.scanner.track_default);
        self.scanner.original_fixture = Some(identity);
    }
    #[cfg(test)]
    pub fn set_test_deadline(&mut self, deadline: Instant) {
        self.operation.as_mut().unwrap().deadline = deadline;
    }
    #[cfg(test)]
    pub fn identity(&self, id: Uuid) -> Option<Identity> {
        self.running.get(&id).map(|instance| instance.identity)
    }
    #[cfg(test)]
    pub fn has_visible_window(&self, id: Uuid) -> bool {
        self.running
            .get(&id)
            .is_some_and(|instance| instance.visible)
    }
    pub fn new(local: PathBuf) -> Result<Self> {
        let mut manager = Self::at(local.clone(), local.join("ChatGPTAccountManager"))?;
        manager.scanner.track_default = true;
        manager.refresh();
        Ok(manager)
    }

    pub fn original_open(&self) -> bool {
        self.scanner.original.is_some() || self.scanner.has_children(Uuid::nil())
    }

    pub fn at(local: PathBuf, root: PathBuf) -> Result<Self> {
        let store = Store::open(root)?;
        let (accounts, archived) = store.accounts()?;
        let (preferences, last_opened) = store.settings()?;
        let desktop = Desktop::detect(&local);
        let usage_schedule =
            usage::Schedule::new(preferences.usage_refresh_seconds, Instant::now());
        let mut manager = Self {
            store,
            local,
            desktop,
            scanner: Scanner::default(),
            running: Running::new(),
            operation: None,
            retry_link: false,
            pending_usage: None,
            usage_schedule,
            state: Snapshot {
                accounts,
                archived,
                preferences,
                last_opened,
                selected: None,
                version: None,
                compatibility: None,
                error: None,
                progress: None,
                failed_target: None,
                refreshing_usage: None,
                automatic_usage: false,
                usage_failures: Default::default(),
            },
        };
        manager.refresh();
        Ok(manager)
    }

    fn reload(&mut self) -> Result<()> {
        (self.state.accounts, self.state.archived) = self.store.accounts()?;
        (self.state.preferences, self.state.last_opened) = self.store.settings()?;
        self.state
            .usage_failures
            .retain(|id, _| self.state.accounts.iter().any(|a| a.id == *id));
        self.update_status();
        Ok(())
    }

    fn observe(&mut self) -> Result<()> {
        self.desktop = Desktop::detect(&self.local);
        self.state.compatibility = self.desktop.issue;
        self.state.version.clone_from(&self.desktop.version);
        let ids: Vec<_> = self
            .state
            .accounts
            .iter()
            .chain(&self.state.archived)
            .map(|a| a.id)
            .collect();
        let launches = self.store.owners()?;
        self.running = self.scanner.scan(&self.store.root, &ids, &launches)?;
        if self.running.len() > 1 {
            return Err(Fault::Multiple);
        }
        if let Some((&id, instance)) = self.running.iter().next()
            && self.store.owner(id)? != Some(instance.identity)
        {
            return Err(Fault::Unowned);
        }
        Ok(())
    }

    fn update_status(&mut self) {
        let progress = self.operation.as_ref().map(Switch::progress);
        if self.state.progress != progress
            && let Some(p) = progress
        {
            log_event(&self.store.root, &format!("Switch {:?}", p.phase));
        }
        self.state.progress = progress;
        for account in self
            .state
            .accounts
            .iter_mut()
            .chain(&mut self.state.archived)
        {
            let instance = self.running.get(&account.id);
            account.visible = self.state.error.is_none() && instance.is_some_and(|w| w.visible);
            account.status = if self.state.error.is_some() {
                Status::Unknown
            } else if progress.is_some_and(|p| p.source == Some(account.id) && p.target != p.source)
            {
                Status::Closing
            } else if progress.is_some_and(|p| p.target == Some(account.id)) {
                Status::Launching
            } else if instance.is_some_and(|w| w.has_window()) {
                Status::Running
            } else if instance.is_some()
                || self.scanner.has_children(account.id)
                || self.store.profile(account.id).check().is_err()
            {
                Status::Attention
            } else {
                Status::Closed
            };
        }
        self.state.selected = self.running_account();
    }

    fn running_account(&self) -> Option<Uuid> {
        if self.state.error.is_some() || self.original_open() || self.running.len() != 1 {
            return None;
        }
        let (&id, instance) = self.running.iter().next()?;
        let unverified_target = self.operation.as_ref().is_some_and(|op| {
            op.target == Some(id) && matches!(op.stage, Stage::WaitWindow { .. } | Stage::Verify(_))
        });
        (instance.has_window()
            && !unverified_target
            && self.state.accounts.iter().any(|account| account.id == id)
            && self.store.owner(id).ok().flatten() == Some(instance.identity)
            && self.store.profile(id).initialized())
        .then_some(id)
    }

    pub fn interval(&self) -> Duration {
        if self.operation.is_some() || self.pending_usage.is_some() {
            return Duration::from_millis(160);
        }
        let poll = Duration::from_secs(if self.running.is_empty() { 5 } else { 2 });
        if self.state.error.is_none() && self.state.compatibility.is_none() {
            return self
                .usage_schedule
                .remaining(Instant::now())
                .map_or(poll, |due| due.min(poll));
        }
        poll
    }

    fn active(&self, id: Uuid) -> Result<()> {
        if self.state.accounts.iter().any(|a| a.id == id) {
            Ok(())
        } else {
            Err(Fault::Stale)
        }
    }

    fn validate_target(&self, id: Uuid) -> Result<()> {
        self.active(id)?;
        let profile = self.store.profile(id);
        if self.running.contains_key(&id) {
            return profile.check();
        }
        if let Some(fault) = self.desktop.issue {
            return Err(fault);
        }
        profile.validate_access()?;
        if self.scanner.has_children(id) || !profile.released()? {
            return Err(Fault::ProfileLocked);
        }
        Ok(())
    }

    fn instance(&self, id: Uuid, expected: Identity) -> Result<Option<Instance>> {
        match self.running.get(&id).copied() {
            Some(instance) if instance.identity == expected => Ok(Some(instance)),
            Some(_) => Err(Fault::Changed),
            None => Ok(None),
        }
    }

    fn released(&self, id: Uuid) -> Result<bool> {
        if self.running.contains_key(&id) || self.scanner.has_children(id) {
            return Ok(false);
        }
        if let Some(owner) = self.store.owner(id)?
            && still_running(owner)?
        {
            return Ok(false);
        }
        self.store.profile(id).released()
    }

    fn begin(&mut self, id: Uuid) -> Result<()> {
        self.active(id)?;
        if let Some(op) = self.operation.as_mut() {
            op.choose(id);
        } else {
            self.state.failed_target = None;
            self.retry_link = false;
            self.operation = Some(Switch::new(Some(id), None));
        }
        Ok(())
    }

    fn library_sources(&self, id: Uuid) -> Result<Vec<PathBuf>> {
        let home =
            PathBuf::from(std::env::var_os("USERPROFILE").ok_or(Fault::Library)?).join(".codex");
        let mut sources = vec![home];
        sources.extend(
            self.state
                .accounts
                .iter()
                .filter(|account| account.linked && account.id != id)
                .map(|account| self.store.profile(account.id).codex),
        );
        Ok(sources)
    }

    fn preflight_library(&self, id: Uuid) -> Result<()> {
        crate::library::check_storage(&self.store.profile(id).codex)?;
        for source in self.library_sources(id)? {
            crate::library::check_storage(&source)?;
        }
        Ok(())
    }

    fn begin_library(&mut self, id: Uuid) -> Result<()> {
        self.active(id)?;
        if let Some(fault) = self.desktop.issue.or(self.state.error) {
            return Err(fault);
        }
        self.preflight_library(id)?;
        self.begin(id)?;
        if let Some(op) = &mut self.operation {
            op.import = true;
        }
        Ok(())
    }

    fn advance(&mut self, op: &mut Switch) -> Result<bool> {
        let now = Instant::now();
        if self.pending_usage.as_ref().is_some_and(|read| {
            Some(read.id) == op.target
                || Some(read.id) == op.queued
                || self
                    .state
                    .accounts
                    .iter()
                    .any(|a| a.id == read.id && a.linked)
        }) {
            op.deadline = op.deadline.max(now + Duration::from_secs(20));
            return Ok(false);
        }
        if now >= op.deadline && !matches!(op.stage, Stage::Import(..)) {
            return Err(match op.stage {
                Stage::Original(..)
                | Stage::ReleaseOriginal(_)
                | Stage::Close(_)
                | Stage::WaitExit { .. }
                | Stage::Shutdown(_) => Fault::Close,
                Stage::Release => Fault::ProfileLocked,
                _ => Fault::Timeout,
            });
        }
        // Revalidate a newer selection before posting the first close request.
        if matches!(op.stage, Stage::Close(_)) && op.redirect() {
            return Ok(false);
        }
        match &mut op.stage {
            Stage::Create { name, email, color } => {
                let result = self.store.add(name, email, *color);
                self.reload()?;
                let id = result?;
                op.target = Some(id);
                op.stage = Stage::Validate;
                self.store.backup().map_err(|_| Fault::Backup)?;
            }
            Stage::Validate => {
                op.redirect();
                if let Some(id) = op.target {
                    self.validate_target(id)?;
                    let reusing_window = self.running.contains_key(&id) && !op.import;
                    if !reusing_window
                        && (op.import || self.state.accounts.iter().any(|a| a.id == id && a.linked))
                    {
                        self.preflight_library(id)?;
                    }
                    if let Some(identity) = self.scanner.original {
                        op.stage = Stage::Original(identity, shutdown::request(identity)?);
                        return Ok(false);
                    }
                    if self.scanner.has_children(Uuid::nil()) {
                        return Ok(false);
                    }
                }
                if let Some((&id, current)) = self.running.iter().next() {
                    if op.target == Some(id) && !op.import {
                        current.focus()?;
                        op.stage = Stage::Verify(current.identity);
                    } else {
                        if op.target.is_none() && op.source != Some(id) {
                            return Err(Fault::Changed);
                        }
                        op.source = Some(id);
                        op.stage = Stage::Close(current.identity);
                    }
                } else {
                    if op.source.is_none() {
                        op.source = self
                            .state
                            .accounts
                            .iter()
                            .chain(&self.state.archived)
                            .find(|a| self.scanner.has_children(a.id))
                            .map(|a| a.id);
                    }
                    op.stage = Stage::Release;
                }
            }
            Stage::Original(identity, receiver) => {
                if self.scanner.original.is_some_and(|v| v != *identity) {
                    return Err(Fault::Changed);
                }
                match receiver.try_recv() {
                    Ok(result) => {
                        result?;
                        op.stage = Stage::ReleaseOriginal(*identity);
                        op.deadline = now + Duration::from_secs(40);
                    }
                    Err(TryRecvError::Disconnected) => return Err(Fault::Close),
                    Err(TryRecvError::Empty) => {}
                }
            }
            Stage::ReleaseOriginal(identity) => {
                if self.scanner.original.is_some_and(|v| v != *identity) {
                    return Err(Fault::Changed);
                }
                if !still_running(*identity)? && !self.original_open() {
                    op.redirect();
                    if op.target.is_none() {
                        return Ok(true);
                    }
                    op.stage = Stage::Validate;
                    op.deadline = now + Duration::from_secs(20);
                }
            }
            Stage::Close(identity) => {
                let id = op.source.ok_or(Fault::Changed)?;
                if let Some(target) = op.target {
                    self.validate_target(target)?;
                }
                let Some(instance) = self.instance(id, *identity)? else {
                    op.stage = Stage::Release;
                    return Ok(false);
                };
                if instance.visible {
                    instance.close()?;
                }
                op.stage = Stage::WaitExit {
                    identity: *identity,
                    retry_at: now + Duration::from_millis(700),
                    retries: 0,
                };
            }
            Stage::WaitExit {
                identity,
                retry_at,
                retries,
            } => {
                let id = op.source.ok_or(Fault::Changed)?;
                let Some(instance) = self.instance(id, *identity)? else {
                    op.stage = Stage::Release;
                    return Ok(false);
                };
                if now < *retry_at {
                    return Ok(false);
                }
                if instance.visible && *retries == 0 {
                    instance.close()?;
                    *retries = 1;
                    *retry_at = now + Duration::from_millis(900);
                } else {
                    log_event(&self.store.root, "Switch GracefulShutdown");
                    op.stage = Stage::Shutdown(shutdown::request(*identity)?);
                }
            }
            Stage::Shutdown(receiver) => match receiver.try_recv() {
                Ok(result) => {
                    result?;
                    op.stage = Stage::Release;
                    op.deadline = now + Duration::from_secs(40);
                }
                Err(TryRecvError::Empty) => (),
                Err(TryRecvError::Disconnected) => return Err(Fault::Close),
            },
            Stage::Release => {
                if let Some(source) = op.source {
                    if !self.released(source)? {
                        return Ok(false);
                    }
                    self.store.clear_launch(source)?;
                    op.source = None;
                }
                if !self.running.is_empty() {
                    return Err(Fault::Changed);
                }
                if op.queued.is_some() {
                    op.redirect();
                } else if op.target.is_some() {
                    op.stage = Stage::Launch;
                } else {
                    return Ok(true);
                }
            }
            Stage::Import(rx, _) => match rx.try_recv() {
                Ok(result) => {
                    op.stage = Stage::FinishImport(result);
                    op.deadline = now + Duration::from_secs(30);
                }
                Err(TryRecvError::Disconnected) => return Err(Fault::Library),
                Err(TryRecvError::Empty) => {}
            },
            Stage::FinishImport(result) => {
                (*result)?;
                if op.import {
                    self.store.link(op.target.ok_or(Fault::Stale)?, true)?;
                    self.reload()?;
                    self.store.backup()?;
                    op.import = false;
                }
                op.imported = true;
                op.stage = Stage::Launch;
            }
            Stage::Launch => {
                if op.queued.is_some() {
                    op.redirect();
                    return Ok(false);
                }
                let id = op.target.ok_or(Fault::Stale)?;
                if self.original_open() || !self.running.is_empty() || self.scanner.any_children() {
                    return Err(Fault::Changed);
                }
                for (id, identity) in self.store.owners()? {
                    if still_running(identity)? || !self.store.profile(id).released()? {
                        return Err(Fault::ProfileLocked);
                    }
                    self.store.clear_launch(id)?;
                }
                self.validate_target(id)?;
                if !op.imported
                    && (op.import || self.state.accounts.iter().any(|a| a.id == id && a.linked))
                {
                    for a in self
                        .state
                        .accounts
                        .iter()
                        .filter(|a| a.linked && a.id != id)
                    {
                        if !self.released(a.id)? {
                            return Err(Fault::ProfileLocked);
                        }
                    }
                    let sources = self.library_sources(id)?;
                    let profile = self.store.profile(id);
                    let (tx, rx) = std::sync::mpsc::channel();
                    let interrupted = Arc::new(AtomicBool::new(false));
                    let worker_interrupted = Arc::clone(&interrupted);
                    std::thread::Builder::new()
                        .name("library".into())
                        .spawn(move || {
                            let check = |_| {
                                if worker_interrupted.load(Ordering::Acquire) {
                                    Err(Fault::Changed)
                                } else {
                                    Ok(())
                                }
                            };
                            let result = sources
                                .iter()
                                .try_for_each(|dir| crate::library::import(dir, &profile, check));
                            let _ = tx.send(result.map_err(|fault| match fault {
                                Fault::Changed | Fault::ProfileLocked => fault,
                                _ => Fault::Library,
                            }));
                        })
                        .map_err(|_| Fault::Library)?;
                    op.stage = Stage::Import(rx, interrupted);
                    return Ok(false);
                }
                // Validation and cleanup can take time. Check again immediately before spawning.
                self.observe()?;
                if self.original_open() || !self.running.is_empty() || self.scanner.any_children() {
                    return Err(Fault::Changed);
                }
                let child = self.desktop.launch(&self.store.profile(id))?;
                let identity = Identity::from_child(&child)?;
                self.store.record_launch(id, identity)?;
                op.deadline = now + Duration::from_secs(35);
                op.stage = Stage::WaitWindow { child, identity };
            }
            Stage::WaitWindow { child, identity } => {
                if self.original_open() {
                    return Err(Fault::Changed);
                }
                let id = op.target.ok_or(Fault::Stale)?;
                if child.try_wait().map_err(|_| Fault::Launch)?.is_some() {
                    return Err(Fault::Launch);
                }
                if self
                    .instance(id, *identity)?
                    .is_some_and(|w| w.has_window() && w.visible)
                    && self.store.profile(id).initialized()
                    && !self.store.profile(id).released()?
                {
                    op.stage = Stage::Verify(*identity);
                }
            }
            Stage::Verify(identity) => {
                let id = op.target.ok_or(Fault::Stale)?;
                let profile = self.store.profile(id);
                profile.check()?;
                if !self
                    .instance(id, *identity)?
                    .is_some_and(|w| w.has_window() && w.visible)
                    || !profile.initialized()
                    || profile.released()?
                    || self.original_open()
                    || self.running.len() != 1
                {
                    return Err(Fault::Changed);
                }
                if op.queued.is_some() {
                    op.redirect();
                    op.deadline = now + Duration::from_secs(20);
                } else {
                    self.store.select(id)?;
                    self.reload()?;
                    self.store.backup().map_err(|_| Fault::Backup)?;
                    return Ok(true);
                }
            }
        }
        Ok(false)
    }

    pub fn refresh(&mut self) -> Vec<Fault> {
        let mut faults = vec![];
        let error = self.observe().err();
        let competing_instance = matches!(
            error,
            Some(Fault::Unowned | Fault::Ambiguous | Fault::Multiple)
        ) || (error.is_none()
            && (self.original_open() || !self.running.is_empty()));
        if competing_instance
            && let Some(Switch {
                stage: Stage::Import(_, interrupted),
                ..
            }) = &self.operation
        {
            interrupted.store(true, Ordering::Release);
        }
        // Chromium creates and exits helper processes while WMI enumerates them.
        // A transient incomplete scan must never authorize a transition.
        if error.is_some()
            && let Some(op) = self.operation.as_mut()
            && let Stage::Import(rx, _) = &op.stage
        {
            let result = match rx.try_recv() {
                Ok(result) => result,
                Err(TryRecvError::Empty) => return faults,
                Err(TryRecvError::Disconnected) => Err(Fault::Library),
            };
            // Keep the committed result while retrying a transient scan. The next
            // launch still requires a successful observation of all processes.
            op.stage = Stage::FinishImport(result);
            op.deadline = Instant::now() + Duration::from_secs(30);
        }
        if error == Some(Fault::Discovery)
            && self
                .operation
                .as_ref()
                .is_some_and(|op| Instant::now() < op.deadline)
        {
            log_event(&self.store.root, "Switch DiscoveryRetry");
            return faults;
        }
        if self.state.error != error {
            if let Some(fault) = error {
                faults.push(fault);
            }
            self.state.error = error;
        }
        if let Err(fault) = self.finish_usage(error) {
            faults.push(fault);
        }
        if let Some(mut op) = self.operation.take() {
            let result = error.map_or_else(|| self.advance(&mut op), Err);
            match result {
                Ok(false) => self.operation = Some(op),
                Ok(true) => {
                    log_event(&self.store.root, "Switch Completed");
                    self.state.failed_target = None;
                }
                Err(fault) => {
                    log_event(
                        &self.store.root,
                        &format!("Switch {:?} Failed {fault:?}", op.stage.phase()),
                    );
                    self.state.failed_target = op.queued.or(op.target);
                    self.retry_link = op.import && op.queued.is_none() && op.target.is_some();
                    if !faults.contains(&fault) {
                        faults.push(fault);
                    }
                }
            }
        }
        self.update_status();
        self.start_automatic_usage();
        for &fault in &faults {
            log_error(&self.store.root, fault);
        }
        faults
    }

    fn start_usage(&mut self, id: Uuid, automatic: bool) -> Result<()> {
        self.active(id)?;
        if !self.released(id)? {
            return Err(Fault::ProfileLocked);
        }
        let profile = self.store.profile(id);
        profile.validate_access()?;
        let receiver = usage::start(self.desktop.usage_command(&profile)?)?;
        self.pending_usage = Some(UsageRead {
            id,
            automatic,
            receiver,
        });
        self.state.refreshing_usage = Some(id);
        self.state.automatic_usage = automatic;
        self.state.usage_failures.remove(&id);
        Ok(())
    }

    fn start_automatic_usage(&mut self) {
        if self.operation.is_some()
            || self.pending_usage.is_some()
            || self.state.error.is_some()
            || self.state.compatibility.is_some()
        {
            return;
        }
        let now = Instant::now();
        loop {
            let eligible = self
                .state
                .accounts
                .iter()
                .filter(|a| a.status == Status::Closed)
                .map(|a| a.id);
            let Some(id) = self.usage_schedule.next(now, eligible) else {
                break;
            };
            if !self
                .state
                .accounts
                .iter()
                .any(|a| a.id == id && a.status == Status::Closed)
            {
                continue;
            }
            match self.start_usage(id, true) {
                Ok(()) => break,
                Err(fault) => {
                    if self.state.usage_failures.insert(id, fault) != Some(fault) {
                        log_error(&self.store.root, fault);
                    }
                }
            }
        }
    }

    fn finish_usage(&mut self, scan: Option<Fault>) -> Result<()> {
        let Some(read) = self.pending_usage.as_ref() else {
            return Ok(());
        };
        let id = read.id;
        let automatic = read.automatic;
        let result = match read.receiver.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Empty) => return Ok(()),
            Err(TryRecvError::Disconnected) => Err(Fault::UsageUnavailable),
        };
        self.pending_usage = None;
        self.state.refreshing_usage = None;
        self.state.automatic_usage = false;
        if automatic {
            self.usage_schedule.finished(Instant::now());
        }
        let saved = result.and_then(|sample| {
            if let Some(fault) = scan {
                return Err(fault);
            }
            if !self.released(id)? {
                return Err(Fault::ProfileLocked);
            }
            self.store.save_usage(id, &sample)?;
            self.reload()?;
            self.store.backup().map_err(|_| Fault::Backup)
        });
        if let Err(fault) = saved {
            self.state.usage_failures.insert(id, fault);
            if automatic {
                log_error(&self.store.root, fault);
                return Ok(());
            }
        }
        saved
    }

    fn save(&mut self, prefs: Preferences) -> Result<()> {
        let old = self.state.preferences.launch_with_windows;
        let change = old != prefs.launch_with_windows;
        if change {
            desktop::startup(prefs.launch_with_windows)?;
        }
        if let Err(fault) = self.store.save(&prefs) {
            if change {
                desktop::startup(old)?;
            }
            return Err(fault);
        }
        if self.state.preferences.usage_refresh_seconds != prefs.usage_refresh_seconds {
            self.usage_schedule = usage::Schedule::new(prefs.usage_refresh_seconds, Instant::now());
        }
        self.state.preferences = prefs;
        Ok(())
    }

    pub fn execute(&mut self, action: Action) -> Result<Option<Notice>> {
        let result = self.apply(action);
        if let Err(fault) = result {
            log_error(&self.store.root, fault);
        }
        self.update_status();
        result
    }

    fn apply(&mut self, action: Action) -> Result<Option<Notice>> {
        if let Some(read) = &self.pending_usage {
            let conflicts = match action {
                Action::Sync | Action::Check | Action::Save { .. } => false,
                Action::RefreshUsage { .. } => true,
                Action::Archive { id }
                | Action::Delete { id, .. }
                | Action::RequireSignIn { id } => !read.automatic || read.id == id,
                _ => !read.automatic,
            };
            if conflicts {
                return Err(Fault::UsageBusy);
            }
        }
        if self.operation.is_some()
            && !matches!(
                action,
                Action::Sync | Action::Open { .. } | Action::CancelSwitch | Action::Save { .. }
            )
        {
            return Err(Fault::Busy);
        }
        let notice = match action {
            Action::Sync => return Ok(None),
            Action::RefreshUsage { id } => {
                self.observe()?;
                self.start_usage(id, false)?;
                return Ok(None);
            }
            Action::Check => {
                if let Some(fault) = self.refresh().first().copied().or(self.state.error) {
                    return Err(fault);
                }
                return Ok(None);
            }
            Action::Install => {
                desktop::download()?;
                return Ok(None);
            }
            Action::Add { name, email, color } => {
                validate(&name, &email, color)?;
                if let Some(fault) = self.desktop.issue.or(self.state.error) {
                    return Err(fault);
                }
                let mut op = Switch::new(None, None);
                op.stage = Stage::Create { name, email, color };
                self.state.failed_target = None;
                self.operation = Some(op);
                return Ok(None);
            }
            Action::UnlinkLibrary { id } => {
                self.active(id)?;
                self.store.link(id, false)?;
                self.reload()?;
                self.store.backup()?;
                return Ok(None);
            }
            Action::ImportLibrary { id } => {
                self.begin_library(id)?;
                return Ok(None);
            }
            Action::RetrySwitch => {
                let id = self.state.failed_target.ok_or(Fault::Stale)?;
                if self.retry_link {
                    self.begin_library(id)?;
                } else {
                    self.begin(id)?;
                }
                return Ok(None);
            }
            Action::Open { id } => {
                self.begin(id)?;
                return Ok(None);
            }
            Action::CancelSwitch => {
                let op = self.operation.as_mut().ok_or(Fault::Stale)?;
                if op.cancel()? {
                    self.operation = None;
                }
                log_event(&self.store.root, "Switch Cancelled");
                return Ok(None);
            }
            Action::Close { id } => {
                self.active(id)?;
                self.observe()?;
                if !self.running.contains_key(&id) {
                    return Err(Fault::Stale);
                }
                self.operation = Some(Switch::new(None, Some(id)));
                return Ok(None);
            }
            Action::ConfirmSignIn { id } => {
                self.active(id)?;
                self.observe()?;
                if self.state.selected != Some(id)
                    || !self.running.get(&id).is_some_and(|w| w.visible)
                {
                    return Err(Fault::Stale);
                }
                self.store.set_login(id, true)?;
                self.state.usage_failures.remove(&id);
                Notice::Confirmed
            }
            Action::RequireSignIn { id } => {
                self.active(id)?;
                self.store.set_login(id, false)?;
                self.state.usage_failures.remove(&id);
                Notice::LoginRequired
            }
            Action::Edit {
                id,
                name,
                email,
                color,
            } => {
                self.store.edit(id, &name, &email, color)?;
                Notice::Saved
            }
            Action::ChangeAvatar { id } => {
                self.store.change_avatar(id)?;
                Notice::AvatarChanged
            }
            Action::Reorder { ids } => {
                self.store.reorder(&ids)?;
                self.reload()?;
                self.store.backup().map_err(|_| Fault::Backup)?;
                return Ok(None);
            }
            Action::Archive { id } => {
                self.observe()?;
                if self.running.contains_key(&id)
                    || self.scanner.has_children(id)
                    || self
                        .store
                        .owner(id)?
                        .map(still_running)
                        .transpose()?
                        .unwrap_or(false)
                {
                    return Err(Fault::Busy);
                }
                self.store.archive(id, true)?;
                Notice::Removed
            }
            Action::Restore { id } => {
                self.store.archive(id, false)?;
                Notice::Restored
            }
            Action::Delete { id, confirmed } => {
                if !confirmed {
                    return Err(Fault::Stale);
                }
                self.active(id)?;
                self.observe()?;
                if !self.released(id)? {
                    return Err(Fault::Busy);
                }
                self.store.delete(id)?;
                Notice::Deleted
            }
            Action::Save { preferences } => {
                self.save(preferences)?;
                self.store.backup().map_err(|_| Fault::Backup)?;
                return Ok(None);
            }
        };
        self.reload()?;
        if self.store.backup().is_err() {
            return Ok(Some(Notice::Backup));
        }
        Ok(Some(notice))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn active_account_tracks_the_owned_hidden_process_instead_of_history() {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path().join("Live selection");
        let mut store = Store::open(root.clone()).unwrap();
        let active = store.add("Running account", "", 0).unwrap();
        let last = store.add("Previously opened account", "", 0).unwrap();
        store.select(last).unwrap();
        let profile = store.profile(active);
        fs::create_dir_all(profile.electron.join("Default/Local Storage")).unwrap();
        fs::create_dir_all(profile.electron.join("Default/Session Storage")).unwrap();
        fs::create_dir_all(profile.codex.join("sqlite")).unwrap();
        drop(store);

        let mut manager = Manager::at(directory.path().to_path_buf(), root).unwrap();
        let identity = Identity {
            pid: 42,
            created: 42,
        };
        manager.store.record_launch(active, identity).unwrap();
        manager
            .running
            .insert(active, Instance::hidden_window_for_test(identity));
        manager.update_status();
        assert_eq!(manager.state.last_opened, Some(last));
        assert_eq!(manager.state.selected, Some(active));
        assert!(!manager.state.accounts[0].visible);
        assert_eq!(manager.state.accounts[0].status, Status::Running);

        manager.running.clear();
        manager.update_status();
        assert_eq!(manager.state.selected, None);
    }
}
