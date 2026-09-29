//! Where summaries go: stdout or stderr by mode, or the `-o` file.

use crate::error::Error;
use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::Path;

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
