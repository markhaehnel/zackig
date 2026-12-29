use std::collections::VecDeque;
use zackig_calc::BoundOperand;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Direction {
    Up,
    Down,
}

struct Entry {
    query: String,
    prefix: Option<BoundOperand>,
}

pub struct History {
    entries: VecDeque<Entry>,
    capacity: usize,
    cursor: Option<usize>,
}

impl History {
    pub const MAX_SIZE: usize = 50;

    pub fn new(capacity: usize) -> Self {
        Self {
            entries: VecDeque::new(),
            capacity: capacity.min(Self::MAX_SIZE),
            cursor: None,
        }
    }

    pub(crate) fn resize(&mut self, capacity: usize) {
        self.capacity = capacity.min(Self::MAX_SIZE);
        self.entries.truncate(self.capacity);
        if self.cursor.is_some_and(|index| index >= self.entries.len()) {
            self.exit();
        }
    }

    pub fn record(&mut self, query: String) {
        self.record_bound(query, None);
    }

    pub(crate) fn record_bound(&mut self, query: String, prefix: Option<BoundOperand>) {
        self.exit();
        if self.capacity == 0 || query.is_empty() {
            return;
        }
        self.entries.retain(|entry| entry.query != query);
        self.entries.push_front(Entry { query, prefix });
        self.entries.truncate(self.capacity);
    }

    /// None means the key is unhandled. The empty string exits past the newest entry.
    pub fn step(&mut self, direction: Direction) -> Option<&str> {
        let oldest = self.entries.len().checked_sub(1)?;
        self.cursor = match direction {
            Direction::Up => Some(self.cursor.map_or(0, |i| (i + 1).min(oldest))),
            Direction::Down => self.cursor?.checked_sub(1),
        };
        Some(self.cursor.map_or("", |i| self.entries[i].query.as_str()))
    }

    pub(crate) fn prefix(&self) -> Option<&BoundOperand> {
        self.entries[self.cursor?].prefix.as_ref()
    }

    pub(crate) fn browsing(&self) -> bool {
        self.cursor.is_some()
    }

    pub(crate) fn exit(&mut self) {
        self.cursor = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn evicts_oldest_and_promotes_duplicates() {
        let mut h = History::new(51);
        for i in 0..51 {
            h.record(i.to_string());
        }
        h.record("3".into());
        assert_eq!(h.step(Direction::Up), Some("3"));
        for i in (1..=50).rev().filter(|&i| i != 3) {
            assert_eq!(h.step(Direction::Up), Some(i.to_string().as_str()));
        }
        assert_eq!(h.step(Direction::Up), Some("1"));
    }
}
