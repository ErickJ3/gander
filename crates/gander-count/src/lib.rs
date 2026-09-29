//! Line and byte counting over a stream fed in chunks.
//!
//! Owns [`Count`] and the line-ending rule every summary shares: a line ends at `\n`, `\r\n`
//! is one ending, and an unterminated last line still counts. It depends on nothing, does no
//! IO and knows no formats. `gander-summary`, `gander-tree` and `gander-render` sit above it.
#![forbid(unsafe_code)]

/// Running line and byte totals, independent of how the input is chunked.
///
/// Only `\n` ends a line, so `\r\n` is one ending by construction.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct Count {
    newlines: u64,
    bytes: u64,
    unterminated: bool,
}

impl Count {
    /// Adds the next chunk of input.
    pub fn feed(&mut self, chunk: &[u8]) {
        let Some(&last) = chunk.last() else {
            return;
        };
        self.newlines += chunk.iter().filter(|&&b| b == b'\n').count() as u64;
        self.bytes += chunk.len() as u64;
        self.unterminated = last != b'\n';
    }

    /// Returns the line count, including an unterminated last line.
    #[must_use]
    pub fn lines(self) -> u64 {
        self.newlines + u64::from(self.unterminated)
    }

    /// Returns the number of bytes fed, line endings included.
    #[must_use]
    pub fn bytes(self) -> u64 {
        self.bytes
    }

    /// Returns the count of `input` read as one chunk.
    ///
    /// # Examples
    ///
    /// ```
    /// use gander_count::Count;
    ///
    /// let c = Count::of(b"one\r\ntwo");
    /// assert_eq!(c.lines(), 2);
    /// assert_eq!(c.bytes(), 8);
    /// ```
    #[must_use]
    pub fn of(input: &[u8]) -> Self {
        let mut c = Self::default();
        c.feed(input);
        c
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CASES: [(&[u8], u64); 7] = [
        (b"", 0),
        (b"a", 1),
        (b"a\n", 1),
        (b"a\nb", 2),
        (b"\n\n", 2),
        (b"a\r\nb", 2),
        (b"a\r\nb\r\n", 2),
    ];

    #[test]
    fn counts_lines() {
        for (input, lines) in CASES {
            assert_eq!(Count::of(input).lines(), lines, "{input:?}");
            assert_eq!(Count::of(input).bytes(), input.len() as u64);
        }
    }

    #[test]
    fn chunking_does_not_change_counts() {
        for (input, _) in CASES {
            for at in 0..=input.len() {
                let (a, b) = input.split_at(at);
                let mut c = Count::default();
                c.feed(a);
                c.feed(b);
                assert_eq!(c, Count::of(input), "{input:?} split at {at}");
            }
        }
    }
}
