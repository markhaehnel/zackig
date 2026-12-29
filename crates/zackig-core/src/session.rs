use std::time::Duration;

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
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Effect {
    Show(Activation),
    Hide,
    Restore(TargetId),
}

#[derive(Default)]
pub struct Session {
    generation: u64,
    active: Option<Activation>,
    target: Option<TargetId>,
    pressed: bool,
    pending_hide: Option<(Activation, Option<TargetId>)>,
}

impl Session {
    pub fn active(&self) -> Option<Activation> {
        self.active
    }

    pub fn apply(&mut self, event: Event, _now: Duration) -> Vec<Effect> {
        // Native hide is synchronous. Only its immediate failure can undo
        // this dismissal. Any intervening event commits it.
        let pending = self.pending_hide.take();
        match event {
            Event::Failed(Failure::Hide) => {
                if let Some((id, target)) = pending {
                    self.active = Some(id);
                    self.target = target;
                }
            }
            Event::Pressed(_) if self.pressed => return vec![],
            Event::Pressed(target) => {
                self.pressed = true;
                if self.active.is_some() {
                    return self.dismiss(true);
                }
                return self.open(target);
            }
            Event::Released => self.pressed = false,
            Event::Open(target) if self.active.is_none() => return self.open(target),
            Event::Escape if self.active.is_some() => return self.dismiss(true),
            Event::Blur(id) | Event::Failed(Failure::Show(id)) if self.active == Some(id) => {
                return self.dismiss(false);
            }
            Event::TargetGone(id) if self.target == Some(id) => self.target = None,
            _ => {}
        }
        vec![]
    }

    fn open(&mut self, target: Option<TargetId>) -> Vec<Effect> {
        self.generation += 1;
        let id = Activation(self.generation);
        self.active = Some(id);
        self.target = target;
        vec![Effect::Show(id)]
    }

    fn dismiss(&mut self, restore: bool) -> Vec<Effect> {
        let prior = self.target.take();
        self.pending_hide = self.active.take().map(|id| (id, prior));
        let mut effects = vec![Effect::Hide];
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

    #[test]
    fn stale_blur() {
        let now = Duration::ZERO;
        let mut s = Session::default();
        let target = TargetId(42);
        s.apply(Event::Open(Some(target)), now);
        let a = s.active().unwrap();
        assert_eq!(
            s.apply(Event::Escape, now),
            [Effect::Hide, Effect::Restore(target)]
        );
        s.apply(Event::Open(None), now);
        let b = s.active().unwrap();
        assert_ne!(a, b);
        assert!(s.apply(Event::Blur(a), now).is_empty());
        assert_eq!(s.active(), Some(b));
        assert_eq!(s.apply(Event::Blur(b), now), [Effect::Hide]);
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
        assert_eq!(s.apply(press, now), [Effect::Hide]);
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
            [Effect::Hide]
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
            [Effect::Hide, Effect::Restore(target)]
        );
        s.apply(Event::Failed(Failure::Hide), now);
        assert_eq!(s.apply(Event::Blur(id), now), [Effect::Hide]);
        s.apply(Event::Open(None), now);
        let next = s.active();
        s.apply(Event::Failed(Failure::Hide), now);
        assert_eq!(s.active(), next);
    }
}
