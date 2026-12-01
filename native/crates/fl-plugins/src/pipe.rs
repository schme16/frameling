//! Sends a tool's pointer events to its plugin one at a time (`src/plugins/pipe.ts`). While the plugin is busy with one, moves that pile up are
//! folded into the newest, so a slow plugin never builds a backlog; presses, releases and cancels are never dropped (nor is anything else but
//! moves and, last of all, key presses).

use std::collections::VecDeque;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Down,
    Move,
    Up,
    Hover,
    Cancel,
    Leave,
    Key,
}

impl Kind {
    fn is_move(self) -> bool {
        matches!(self, Kind::Move | Kind::Hover)
    }
}

/// Most events waiting. Past it the oldest moves go.
pub const MAX_WAITING: usize = 32;

#[derive(Debug)]
pub struct Pipe<T> {
    queue: VecDeque<(Kind, T)>,
    busy: bool,
}

impl<T> Default for Pipe<T> {
    fn default() -> Self {
        Pipe { queue: VecDeque::new(), busy: false }
    }
}

impl<T> Pipe<T> {
    pub fn push(&mut self, kind: Kind, ev: T) {
        match self.queue.back_mut() {
            Some(last) if kind.is_move() && last.0.is_move() => *last = (kind, ev),
            _ => self.queue.push_back((kind, ev)),
        }
        // Over the limit only moves go (the oldest first), then key presses. A press, a release or a cancel is never dropped, so a plugin never
        // misses the start or the end of a stroke.
        while self.queue.len() > MAX_WAITING {
            let at = self.queue.iter().position(|(k, _)| k.is_move()).or_else(|| self.queue.iter().position(|(k, _)| *k == Kind::Key));
            match at {
                Some(i) => {
                    self.queue.remove(i);
                }
                None => break,
            }
        }
    }

    /// The next event to hand over, when nothing is being waited for. The pipe is busy until `done`.
    pub fn next(&mut self) -> Option<T> {
        if self.busy {
            return None;
        }
        let (_, ev) = self.queue.pop_front()?;
        self.busy = true;
        Some(ev)
    }

    /// The plugin answered (or never will).
    pub fn done(&mut self) {
        self.busy = false;
    }

    pub fn busy(&self) -> bool {
        self.busy
    }

    /// Waiting events.
    pub fn waiting(&self) -> usize {
        self.queue.len()
    }

    pub fn clear(&mut self) {
        self.queue.clear();
        self.busy = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn moves_that_pile_up_fold_into_the_newest_and_presses_never_go() {
        let mut p: Pipe<u32> = Pipe::default();
        p.push(Kind::Down, 1);
        p.push(Kind::Move, 2);
        p.push(Kind::Move, 3);
        p.push(Kind::Hover, 4);
        p.push(Kind::Up, 5);
        assert_eq!(p.waiting(), 3);
        let mut got = Vec::new();
        while let Some(e) = p.next() {
            got.push(e);
            p.done();
        }
        assert_eq!(got, [1, 4, 5]);
    }

    #[test]
    fn one_goes_at_a_time_until_the_plugin_answers() {
        let mut p: Pipe<u32> = Pipe::default();
        p.push(Kind::Down, 1);
        p.push(Kind::Up, 2);
        assert_eq!(p.next(), Some(1));
        assert_eq!(p.next(), None);
        p.done();
        assert_eq!(p.next(), Some(2));
    }

    #[test]
    fn past_the_limit_the_oldest_moves_go_then_keys_and_never_a_press() {
        let mut p: Pipe<u32> = Pipe::default();
        for i in 0..MAX_WAITING as u32 {
            p.push(Kind::Down, i);
            p.push(Kind::Move, 100 + i);
        }
        assert!(p.waiting() <= MAX_WAITING);
        let mut downs = 0;
        while let Some(e) = p.next() {
            downs += u32::from(e < 100);
            p.done();
        }
        assert!(downs > 0);
        let mut q: Pipe<u32> = Pipe::default();
        for i in 0..40 {
            q.push(Kind::Key, i);
        }
        assert_eq!(q.waiting(), MAX_WAITING);
        q.push(Kind::Down, 99);
        assert_eq!(q.waiting(), MAX_WAITING);
        assert_eq!(std::iter::from_fn(|| q.next().inspect(|_| q.done())).last(), Some(99));
    }
}
