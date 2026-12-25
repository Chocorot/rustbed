//! A moment in the future, in server ticks.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Timer(i64);

impl Timer {
    pub fn after(now: i64, ticks: i64) -> Self {
        Self(now + ticks)
    }

    pub fn done(self, now: i64) -> bool {
        now >= self.0
    }

    pub fn left(self, now: i64) -> i64 {
        (self.0 - now).max(0)
    }

    /// Whole seconds left, counting a started one.
    pub fn seconds_left(self, now: i64) -> i64 {
        (self.left(now) + 19) / 20
    }
}
