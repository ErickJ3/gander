//! Which rows of a file's outline are shown, shared by the text and JSON layouts.

use gander_summary::Definition;

/// Which definitions an outline shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum View {
    /// Every definition, methods under their container.
    All,
    /// Top-level definitions, each container with a count of its methods.
    Top,
    /// Public top-level definitions, each container with a count of its methods.
    Public,
}

/// The rows of an outline as shown.
#[derive(Debug)]
pub(crate) struct Shown<'a> {
    pub(crate) view: View,
    /// Top-level definitions in the file.
    pub(crate) top: usize,
    /// Methods in the file.
    pub(crate) methods: usize,
    /// Each shown definition with its method count, zero in [`View::All`].
    pub(crate) rows: Vec<(&'a Definition, usize)>,
    /// Private top-level definitions left out by [`View::Public`].
    pub(crate) private: usize,
    /// Rows of the view left out by the cap.
    pub(crate) more: usize,
}

/// Picks the rows of `outline` to show: everything when it fits `rows` or `rows` is `None`,
/// else the top level with method counts, else its public part, cut to `rows` when that still
/// does not fit.
pub(crate) fn shown(outline: &[Definition], rows: Option<usize>) -> Shown<'_> {
    let cap = rows.unwrap_or(usize::MAX);
    let mut top: Vec<(&Definition, usize)> = Vec::new();
    for definition in outline {
        match top.last_mut() {
            Some((_, methods)) if definition.depth > 0 => *methods += 1,
            _ => top.push((definition, 0)),
        }
    }
    let methods = outline.len() - top.len();
    let public: Vec<_> = top.iter().copied().filter(|(d, _)| d.public).collect();
    let (view, mut rows) = if outline.len() <= cap {
        (View::All, outline.iter().map(|d| (d, 0)).collect())
    } else if top.len() <= cap || public.is_empty() {
        (View::Top, top.clone())
    } else {
        (View::Public, public)
    };
    let more = rows.len().saturating_sub(cap);
    rows.truncate(cap);
    let private = if view == View::Public {
        top.len() - top.iter().filter(|(d, _)| d.public).count()
    } else {
        0
    };
    Shown {
        view,
        top: top.len(),
        methods,
        rows,
        private,
        more,
    }
}
