use crate::{Direction, History, QueryId};
use std::time::Duration;
use zackig_calc::{BoundOperand, Value};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Activation(pub u64);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TargetId(pub u64);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Failure {
    Show(Activation),
    Hide,
    Restore(TargetId),
    Shortcut,
}

#[derive(Clone, Copy, Debug)]
pub enum Event {
    Open(Option<TargetId>),
    Pressed(Option<TargetId>),
    Released,
    Escape,
    Blur(Activation),
    TargetGone(TargetId),
    Failed(Failure),
    Completed { restore: bool },
    Launched(Activation),
    Revealed(Activation),
    Expire(Activation),
    Quit,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Effect {
    Show(Activation),
    Hide,
    Restore(TargetId),
    SelectAll,
    SyncQuery,
    ExpireAt(Activation, Duration),
}

pub enum Confirmation {
    Copy,
    Tab(String),
}

pub struct Session {
    pub(crate) revision: Option<QueryId>,
    ans: Option<Value>,
    prefix: Option<BoundOperand>,
    query: String,
    history: History,
    timeout: Duration,
    expiry: Option<(Activation, Duration)>,
    generation: u64,
    active: Option<Activation>,
    target: Option<TargetId>,
    pressed: bool,
    pending_hide: Option<(Activation, Option<TargetId>)>,
}

impl Default for Session {
    fn default() -> Self {
        Self::new(Duration::from_secs(30), History::MAX_SIZE)
    }
}

impl Session {
    pub fn new(timeout: Duration, history_size: usize) -> Self {
        Self {
            revision: None,
            ans: None,
            prefix: None,
            query: String::new(),
            history: History::new(history_size),
            timeout,
            expiry: None,
            generation: 0,
            active: None,
            target: None,
            pressed: false,
            pending_hide: None,
        }
    }

    /// Recompute a hidden draft's deadline from the original dismissal.
    pub fn configure(
        &mut self,
        timeout: Duration,
        history_size: usize,
    ) -> Option<(Activation, Duration)> {
        self.history.resize(history_size);
        self.expiry = self
            .expiry
            .map(|(id, at)| (id, at.saturating_sub(self.timeout).saturating_add(timeout)));
        self.timeout = timeout;
        self.expiry
    }

    pub fn edit(&mut self, query: String) {
        self.edit_from(0, query);
    }

    /// The earliest changed byte is significant even on identical replacement.
    pub fn edit_from(&mut self, start: usize, query: String) {
        self.revision = None;
        if self
            .prefix
            .as_ref()
            .is_some_and(|p| start < p.text.len() || !query.starts_with(&p.text))
        {
            self.prefix = None;
        }
        self.history.exit();
        self.query = query;
    }

    pub fn ans(&self) -> Option<&Value> {
        self.ans.as_ref()
    }

    pub fn prefix(&self) -> Option<&BoundOperand> {
        self.prefix.as_ref()
    }

    /// Copy is confirmed only after a successful transfer. Its completion
    /// event handles history, dismissal and focus in the usual effect order.
    pub fn confirm(&mut self, id: QueryId, value: Value, mode: Confirmation) -> bool {
        if self.active != Some(id.activation) || self.revision != Some(id) {
            return false;
        }
        self.revision = None;
        if let Confirmation::Tab(text) = mode {
            self.edit(text.clone());
            self.prefix = Some(BoundOperand {
                text,
                value: value.clone(),
            });
        }
        self.ans = Some(value);
        true
    }

    pub fn query(&self) -> &str {
        &self.query
    }

    pub fn navigate(&mut self, direction: Direction) -> bool {
        if self.active.is_none() || (!self.query.is_empty() && !self.history.browsing()) {
            return false;
        }
        let Some(query) = self.history.step(direction) else {
            return false;
        };
        self.revision = None;
        query.clone_into(&mut self.query);
        self.prefix = self.history.prefix().cloned();
        true
    }

    pub fn active(&self) -> Option<Activation> {
        self.active
    }

    pub fn apply(&mut self, event: Event, now: Duration) -> Vec<Effect> {
        // Native hide is synchronous. Only its immediate failure can undo
        // this dismissal. Any intervening event commits it.
        let pending = self.pending_hide.take();
        match event {
            Event::Failed(Failure::Hide) => {
                if let Some((id, target)) = pending {
                    self.expiry = None;
                    self.active = Some(id);
                    self.target = target;
                }
            }
            Event::Quit => *self = Self::default(),
            // The destination may take focus before the worker gets its
            // launch receipt. Complete that draft without hiding twice.
            Event::Revealed(id)
                if self.active == Some(id) || self.expiry.is_some_and(|(owner, _)| id == owner) =>
            {
                self.edit(String::new());
                self.expiry = None;
                let mut effects = vec![Effect::SyncQuery];
                if self.active.is_some() {
                    effects.extend(self.dismiss(false, now));
                }
                return effects;
            }
            Event::Launched(id) if self.active == Some(id) => {
                return self.apply(Event::Completed { restore: false }, now);
            }
            Event::Launched(id) if self.expiry.is_some_and(|(owner, _)| id == owner) => {
                self.expiry = None;
                self.history
                    .record_bound(std::mem::take(&mut self.query), self.prefix.take());
                return vec![Effect::SyncQuery];
            }
            Event::Completed { restore } if self.active.is_some() => {
                self.history
                    .record_bound(std::mem::take(&mut self.query), self.prefix.take());
                let mut effects = vec![Effect::SyncQuery];
                effects.extend(self.dismiss(restore, now));
                return effects;
            }
            Event::Expire(id)
                if self
                    .expiry
                    .is_some_and(|(owner, at)| id == owner && now >= at) =>
            {
                self.expiry = None;
                self.edit(String::new());
                return vec![Effect::SyncQuery];
            }
            Event::Pressed(_) if self.pressed => return vec![],
            Event::Pressed(target) => {
                self.pressed = true;
                if self.active.is_some() {
                    return self.dismiss_draft(true, now);
                }
                return self.open(target, now);
            }
            Event::Released => self.pressed = false,
            Event::Open(target) if self.active.is_none() => return self.open(target, now),
            Event::Escape if self.active.is_some() => return self.dismiss_draft(true, now),
            Event::Blur(id) | Event::Failed(Failure::Show(id)) if self.active == Some(id) => {
                return self.dismiss_draft(false, now);
            }
            Event::TargetGone(id) if self.target == Some(id) => self.target = None,
            _ => {}
        }
        vec![]
    }

    fn open(&mut self, target: Option<TargetId>, now: Duration) -> Vec<Effect> {
        self.generation += 1;
        let id = Activation(self.generation);
        self.active = Some(id);
        self.target = target;
        self.history.exit();
        match self.expiry.take() {
            Some((_, at)) if now >= at => {
                self.edit(String::new());
                vec![Effect::SyncQuery, Effect::Show(id)]
            }
            Some(_) => vec![Effect::SelectAll, Effect::Show(id)],
            None => vec![Effect::Show(id)],
        }
    }

    fn dismiss_draft(&mut self, restore: bool, now: Duration) -> Vec<Effect> {
        let mut effects = self.dismiss(restore, now);
        if self.query.is_empty() {
            // An empty editor can still hold deleted text in Undo. Reset
            // after Hide succeeds, before any fallible focus restoration.
            effects.insert(1, Effect::SyncQuery);
        }
        effects
    }

    fn dismiss(&mut self, restore: bool, now: Duration) -> Vec<Effect> {
        self.revision = None;
        let prior = self.target.take();
        self.pending_hide = self.active.take().map(|id| (id, prior));
        let mut effects = vec![Effect::Hide];
        if let Some((id, _)) = self.pending_hide.filter(|_| !self.query.is_empty()) {
            let at = now.saturating_add(self.timeout);
            self.expiry = Some((id, at));
            effects.push(Effect::ExpireAt(id, at));
        }
        if let Some(target) = prior.filter(|_| restore) {
            effects.push(Effect::Restore(target));
        }
        effects
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    use crate::Direction::{Down, Up};

    fn editing(mut s: Session, query: &str) -> Session {
        s.apply(Event::Open(None), Duration::ZERO);
        s.edit(query.to_owned());
        s
    }

    #[test]
    fn retention_boundary() {
        let reopen = |seconds| {
            let mut s = editing(Session::default(), "vi");
            s.apply(Event::Escape, Duration::ZERO);
            let effects = s.apply(Event::Open(None), Duration::from_secs(seconds));
            assert_eq!(effects.contains(&Effect::SelectAll), seconds < 30);
            s.query().to_owned()
        };
        assert_eq!(reopen(29), "vi");
        assert_eq!(reopen(30), "");
    }

    #[test]
    fn stale_expiry_cannot_clear_a_new_draft() {
        let mut s = editing(Session::default(), "vi");
        let first = s.active().unwrap();
        s.apply(Event::Escape, Duration::ZERO);
        s.apply(Event::Open(None), Duration::from_secs(10));
        s.edit("vim".into());
        let next = s.active().unwrap();
        s.apply(Event::Blur(next), Duration::from_secs(20));
        for (id, seconds) in [(first, 30), (next, 49), (first, 50)] {
            assert!(
                s.apply(Event::Expire(id), Duration::from_secs(seconds))
                    .is_empty()
            );
            assert_eq!(s.query(), "vim");
        }
        assert_eq!(
            s.apply(Event::Expire(next), Duration::from_secs(50)),
            [Effect::SyncQuery]
        );
        assert_eq!(s.query(), "");
    }

    #[test]
    fn only_confirmed_actions_enter_history_and_edits_exit_it() {
        let mut s = editing(Session::default(), "one");
        let zero = Duration::ZERO;
        s.apply(Event::Completed { restore: true }, zero);
        assert_eq!(s.query(), "");
        s.apply(Event::Open(None), zero);
        s.edit("two".into());
        s.apply(Event::Completed { restore: false }, zero);
        s.apply(Event::Open(None), zero);
        s.edit("unfinished".into());
        s.apply(Event::Escape, zero);
        s.apply(Event::Failed(Failure::Hide), zero);
        assert_eq!(s.query(), "unfinished");
        assert!(!s.navigate(Up));
        s.edit(String::new());
        assert!(s.navigate(Up));
        assert_eq!(s.query(), "two");
        assert!(s.navigate(Up));
        assert_eq!(s.query(), "one");
        assert!(s.navigate(Down));
        assert_eq!(s.query(), "two");
        assert!(s.navigate(Down));
        assert_eq!(s.query(), "");
        assert!(s.navigate(Up));
        s.edit("two!".into());
        assert!(!s.navigate(Up));
        s.apply(Event::Escape, zero);
        s.apply(Event::Quit, zero);
        s.apply(Event::Open(None), zero);
        assert_eq!(s.query(), "");
        assert!(!s.navigate(Up));
    }

    #[test]
    fn retention_settings_are_independent() {
        let zero = Duration::ZERO;
        for (timeout, count) in [(0, 50), (30, 0)] {
            let mut s = editing(Session::new(Duration::from_secs(timeout), count), "done");
            s.apply(Event::Completed { restore: false }, zero);
            s.apply(Event::Open(None), zero);
            s.edit("vi".into());
            s.apply(Event::Escape, zero);
            s.apply(Event::Failed(Failure::Hide), zero);
            assert_eq!(s.query(), "vi");
            s.apply(Event::Escape, zero);
            s.apply(Event::Open(None), zero);
            assert_eq!(s.query(), if timeout == 0 { "" } else { "vi" });
            s.edit(String::new());
            assert_eq!(s.navigate(Up), count > 0);
        }
    }

    #[test]
    fn stale_blur() {
        let now = Duration::ZERO;
        let mut s = Session::default();
        let target = TargetId(42);
        s.apply(Event::Open(Some(target)), now);
        let a = s.active().unwrap();
        assert_eq!(
            s.apply(Event::Escape, now),
            [Effect::Hide, Effect::SyncQuery, Effect::Restore(target)]
        );
        s.apply(Event::Open(None), now);
        let b = s.active().unwrap();
        assert_ne!(a, b);
        assert!(s.apply(Event::Blur(a), now).is_empty());
        assert_eq!(s.active(), Some(b));
        assert_eq!(
            s.apply(Event::Blur(b), now),
            [Effect::Hide, Effect::SyncQuery]
        );
        assert_eq!(s.active(), None);
    }

    #[test]
    fn shortcut_requires_release_and_skips_vanished_target() {
        let now = Duration::ZERO;
        let mut s = Session::default();
        let target = TargetId(4);
        let press = Event::Pressed(Some(target));
        assert_eq!(s.apply(press, now), [Effect::Show(Activation(1))]);
        assert!(s.apply(press, now).is_empty());
        s.apply(Event::TargetGone(target), now);
        s.apply(Event::Released, now);
        assert_eq!(s.apply(press, now), [Effect::Hide, Effect::SyncQuery]);
        assert!(s.apply(press, now).is_empty());
    }

    #[test]
    fn show_failure_dismisses_only_its_activation() {
        let now = Duration::ZERO;
        let mut s = Session::default();
        s.apply(Event::Open(None), now);
        let id = s.active().unwrap();
        assert_eq!(
            s.apply(Event::Failed(Failure::Show(id)), now),
            [Effect::Hide, Effect::SyncQuery]
        );
        s.apply(Event::Open(None), now);
        assert!(s.apply(Event::Failed(Failure::Show(id)), now).is_empty());
        assert!(s.active().is_some());
    }

    #[test]
    fn failed_hide_keeps_activation_and_restore_target_for_retry() {
        let now = Duration::ZERO;
        let mut s = Session::default();
        let target = TargetId(17);
        s.apply(Event::Open(Some(target)), now);
        let id = s.active().unwrap();
        s.apply(Event::Escape, now);
        assert!(s.apply(Event::Failed(Failure::Hide), now).is_empty());
        assert_eq!(s.active(), Some(id));
        assert_eq!(
            s.apply(Event::Pressed(None), now),
            [Effect::Hide, Effect::SyncQuery, Effect::Restore(target)]
        );
        s.apply(Event::Failed(Failure::Hide), now);
        assert_eq!(
            s.apply(Event::Blur(id), now),
            [Effect::Hide, Effect::SyncQuery]
        );
        s.apply(Event::Open(None), now);
        let next = s.active();
        s.apply(Event::Failed(Failure::Hide), now);
        assert_eq!(s.active(), next);
    }
}
