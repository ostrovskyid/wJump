//! Chooses how to scan a browser window, from how long earlier scans of it took. Pure logic.

/// A full scan faster than this is good enough; no point in trying anything else.
const FAST_MS: f64 = 120.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Method {
    /// One bulk query. Best for most windows, but the app visits its whole tree.
    Full,
    /// Walk down and skip off-screen branches. Many calls, yet faster on very long pages.
    SkipHidden,
}

/// The latest time of each method for one window.
#[derive(Clone, Copy, Debug, Default)]
pub struct History {
    full: Option<f64>,
    skip: Option<f64>,
}

impl History {
    pub fn choose(&self) -> Method {
        match (self.full, self.skip) {
            (None, _) => Method::Full,
            (Some(full), _) if full < FAST_MS => Method::Full,
            (Some(full), Some(skip)) if skip >= full => Method::Full,
            _ => Method::SkipHidden,
        }
    }

    pub fn record(&mut self, method: Method, ms: f64) {
        match method {
            Method::Full => self.full = Some(ms),
            Method::SkipHidden => self.skip = Some(ms),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Runs `n` scans of a window with fixed costs and returns the methods used.
    fn simulate(h: &mut History, full: f64, skip: f64, n: usize) -> Vec<Method> {
        (0..n)
            .map(|_| {
                let m = h.choose();
                h.record(m, if m == Method::Full { full } else { skip });
                m
            })
            .collect()
    }

    #[test]
    fn fast_windows_never_try_the_other_method() {
        let used = simulate(&mut History::default(), 70.0, 10.0, 5);
        assert_eq!(used, [Method::Full; 5]);
    }

    #[test]
    fn slow_windows_settle_on_the_faster_method() {
        use Method::*;
        assert_eq!(simulate(&mut History::default(), 400.0, 150.0, 4), [Full, SkipHidden, SkipHidden, SkipHidden]);
        assert_eq!(simulate(&mut History::default(), 150.0, 180.0, 4), [Full, SkipHidden, Full, Full]);
    }

    #[test]
    fn recovers_when_the_page_changes() {
        let mut h = History::default();
        simulate(&mut h, 150.0, 180.0, 3);
        let used = simulate(&mut h, 500.0, 160.0, 3);
        assert_eq!(used, [Method::Full, Method::SkipHidden, Method::SkipHidden]);
    }
}
