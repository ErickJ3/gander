//! The `--max-output` byte budget every summary is admitted against.

use std::num::NonZeroUsize;

/// Byte budget for summaries, set by `--max-output`.
///
/// Not `Clone`: two copies would each admit the same bytes.
#[derive(Debug)]
pub struct Budget {
    limit: Option<NonZeroUsize>,
    used: usize,
}

impl Budget {
    /// Returns a budget of `limit` bytes, or an unlimited one when absent.
    #[must_use]
    pub fn new(limit: Option<NonZeroUsize>) -> Self {
        Self { limit, used: 0 }
    }

    /// Returns whether `len` more bytes fit, recording them if they do.
    #[must_use = "a refused summary must not be written"]
    pub fn admit(&mut self, len: usize) -> bool {
        let used = self.used.saturating_add(len);
        if self.limit.is_some_and(|limit| used > limit.get()) {
            return false;
        }
        self.used = used;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_limit_admits_everything() {
        let mut budget = Budget::new(None);
        assert!(budget.admit(usize::MAX));
        assert!(budget.admit(usize::MAX));
    }

    #[test]
    fn exact_fit_is_admitted() {
        let mut budget = Budget::new(NonZeroUsize::new(10));
        assert!(budget.admit(4));
        assert!(budget.admit(6));
        assert!(budget.admit(0));
    }

    #[test]
    fn overflow_is_refused_and_not_recorded() {
        let mut budget = Budget::new(NonZeroUsize::new(10));
        assert!(budget.admit(8));
        assert!(!budget.admit(3));
        assert!(budget.admit(2));
        assert!(!budget.admit(1));
    }
}
