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

    /// Returns whether `len` more bytes fit, without recording them.
    #[must_use]
    pub fn fits(&self, len: usize) -> bool {
        self.limit
            .is_none_or(|limit| self.used.saturating_add(len) <= limit.get())
    }

    /// Returns whether `len` more bytes fit, recording them if they do.
    #[must_use = "a refused summary must not be written"]
    pub fn admit(&mut self, len: usize) -> bool {
        if !self.fits(len) {
            return false;
        }
        self.used = self.used.saturating_add(len);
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
    fn fits_records_nothing() {
        let mut budget = Budget::new(NonZeroUsize::new(10));
        assert!(budget.fits(10));
        assert!(budget.fits(10));
        assert!(!budget.fits(11));
        assert!(budget.admit(10));
        assert!(!budget.fits(1));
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
