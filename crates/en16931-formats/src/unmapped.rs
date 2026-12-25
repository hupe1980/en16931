//! What a reader found and no term holds, collected by path.

use std::collections::BTreeMap;

use crate::report::{Entry, Kind};
use crate::xml::{Node, kids, name, text};

const ELEMENT: &str = "not mapped: outside the EN 16931 subset, or an extension the declared \
                       profile does not define";
const ATTRIBUTE: &str = "not mapped: EN 16931 gives this identifier no such attribute";

/// Elements and attributes no term holds: one entry a path (`Parent/Child`),
/// with the first value and the number of occurrences, so that a thousand lines
/// alike do not bury the rest of the report.
#[derive(Default)]
pub(crate) struct Unmapped(BTreeMap<String, Seen>);

struct Seen {
    message: &'static str,
    /// The first occurrence's text; `None` for a group.
    value: Option<String>,
    times: usize,
}

impl Unmapped {
    /// The element `n`.
    pub(crate) fn element(&mut self, n: Node<'_, '_>) {
        let path = match n.parent_element() {
            Some(p) => format!("{}/{}", name(p), name(n)),
            None => name(n).to_owned(),
        };
        self.add(path, ELEMENT, || {
            kids(n).next().is_none().then(|| text(n)).flatten()
        });
    }

    /// Every child of `n` the caller does not read.
    pub(crate) fn rest(&mut self, n: Node<'_, '_>, read: &[&str]) {
        for c in kids(n).filter(|c| !read.contains(&name(*c))) {
            self.element(c);
        }
    }

    /// The attribute `attribute` of `n`.
    pub(crate) fn attribute(&mut self, n: Node<'_, '_>, attribute: &str, value: &str) {
        let parent = n.parent_element().map_or("", |p| name(p));
        self.add(
            format!("{parent}/{}/@{attribute}", name(n)),
            ATTRIBUTE,
            || Some(value.to_owned()),
        );
    }

    fn add(&mut self, path: String, message: &'static str, value: impl FnOnce() -> Option<String>) {
        self.0
            .entry(path)
            .or_insert_with(|| Seen {
                message,
                value: value(),
                times: 0,
            })
            .times += 1;
    }

    /// One entry a path, sorted.
    pub(crate) fn into_entries(self) -> impl Iterator<Item = Entry> {
        self.0.into_iter().map(|(path, seen)| {
            let message = match seen.times {
                1 => seen.message.to_owned(),
                n => format!("{} ({n} times)", seen.message),
            };
            let mut e = Entry::new(Kind::Unmapped, path, message);
            e.value = seen.value;
            e
        })
    }
}
