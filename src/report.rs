//! Where summaries go and how many bytes of them are allowed.

use crate::error::Error;
use std::fs::File;
use std::io::{BufWriter, Write};
use std::num::NonZeroUsize;
use std::path::Path;

/// Byte budget for summaries, set by `--max-output`.
#[derive(Debug)]
pub(crate) struct Budget {
    limit: Option<NonZeroUsize>,
    used: usize,
}

impl Budget {
    pub(crate) fn new(limit: Option<NonZeroUsize>) -> Self {
        Self { limit, used: 0 }
    }

    /// Returns whether `len` more bytes fit, recording them if they do.
    #[must_use = "a refused summary must not be written"]
    pub(crate) fn admit(&mut self, len: usize) -> bool {
        let used = self.used.saturating_add(len);
        if self.limit.is_some_and(|limit| used > limit.get()) {
            return false;
        }
        self.used = used;
        true
    }
}

/// Returns a writer for the `-o` file when `path` is given, or `fallback` otherwise.
///
/// # Errors
///
/// Returns [`Error::CreateOutput`] when the file cannot be created.
pub(crate) fn destination<'a>(
    path: Option<&Path>,
    fallback: impl Write + 'a,
) -> Result<Box<dyn Write + 'a>, Error> {
    let Some(path) = path else {
        return Ok(Box::new(fallback));
    };
    let file = File::create(path).map_err(|source| Error::CreateOutput {
        path: path.to_path_buf(),
        source,
    })?;
    Ok(Box::new(BufWriter::new(file)))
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

    #[test]
    fn destination_falls_back_without_a_path() {
        let mut sink = Vec::new();
        destination(None, &mut sink)
            .unwrap()
            .write_all(b"x")
            .unwrap();
        assert_eq!(sink, b"x");
    }

    #[test]
    fn destination_reports_the_path_it_cannot_create() {
        let path = Path::new("/nonexistent/gander/sum.txt");
        assert!(matches!(
            destination(Some(path), Vec::new()),
            Err(Error::CreateOutput { path: got, .. }) if got == path
        ));
    }
}
