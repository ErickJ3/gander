//! Directory summaries: the walk, tree totals, query folds and `--glob` selection.
//!
//! [`walk`] reads a directory argument into a [`Tree`], which folds every file into one entry
//! per direct child, or into a [`Fold`] when a [`Query`] is active, and yields a [`Listing`].
//! This is the only crate that knows `ignore`. It builds no summary text and knows nothing of
//! file samples or argument parsing; only [`GlobError`] names the `--glob` flag, so its
//! message reaches users unchanged. It sits on `gander-count`, `gander-detect` and
//! `gander-code`; `gander-render` and `gander-cli` sit above it.
#![forbid(unsafe_code)]

mod hubs;
mod listing;
mod manifest;
mod query;
mod selection;
mod tree;
mod walk;

pub use gander_manifest::Package;
pub use listing::{Body, Child, ChildKind, Group, Hidden, Listing, Purpose, Totals};
pub use query::{Fold, Order, Query};
pub use selection::{GlobError, Selection};
#[cfg(any(test, feature = "test-util"))]
pub use tree::scan;
pub use tree::{Scanned, Tree};
pub use walk::{Walked, walk};
