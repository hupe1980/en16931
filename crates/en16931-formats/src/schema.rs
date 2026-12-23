//! What the schemas say about structure: each child has its place, a type's
//! required children are there, and a number or a date is not blank.
//!
//! Not an XSD validator. It reads the generated tables of the element sequences
//! ([`crate::ubl::order`], [`crate::cii::order`]), so a foreign or misplaced
//! child is found under every element the authorities' instances show, and it
//! leaves values to the readers. Repetition is the single-occurrence tables'.

use crate::report::{Entry, Kind};
use crate::xml::{Node, kid, kids, name, path_of, text};

/// One syntax's tables.
pub(crate) struct Schema {
    /// How messages name it.
    pub name: &'static str,
    /// The child sequence of an element.
    pub children: fn(&str) -> Option<&'static [&'static str]>,
    /// The children an element requires, one of several as `A|B`.
    pub required: &'static [(&'static str, &'static [&'static str])],
    /// The endings of element names whose type has no blank value.
    pub never_blank: &'static [&'static str],
    /// An element whose content is another vocabulary's.
    pub foreign: &'static str,
}

impl Schema {
    /// Every breach below `n`, `n` included.
    pub(crate) fn check(&self, n: Node<'_, '_>, out: &mut Vec<Entry>) {
        let parent = name(n);
        if parent == self.foreign {
            return;
        }
        let mut first = true;
        let mut strange = false;
        if let Some(sequence) = (self.children)(parent) {
            let mut at = 0;
            for c in kids(n) {
                first = false;
                let child = name(c);
                // Children come in order, so the search starts where it ended.
                if let Some(i) = sequence[at..].iter().position(|s| *s == child) {
                    at += i;
                } else if sequence.contains(&child) {
                    Self::say(
                        path_of(c),
                        format!(
                            "out of order: {} has {child} before {}",
                            self.name, sequence[at]
                        ),
                        out,
                    );
                } else {
                    strange = true;
                    Self::say(
                        path_of(c),
                        format!("{} has no {child} in {parent}", self.name),
                        out,
                    );
                }
            }
        } else {
            first = kids(n).next().is_none();
        }
        // A strange child is likely the wanted one misspelt: one fault, one entry.
        if !strange && let Ok(i) = self.required.binary_search_by_key(&parent, |(p, _)| *p) {
            for wanted in self.required[i].1 {
                if !wanted.split('|').any(|w| kid(n, w).is_some()) {
                    let what = wanted.replace('|', " or ");
                    Self::say(
                        format!("{}/{}", path_of(n), wanted.split('|').next().unwrap_or("")),
                        format!("absent: {} requires {what} in {parent}", self.name),
                        out,
                    );
                }
            }
        }
        if first && self.never_blank.iter().any(|e| parent.ends_with(e)) && text(n).is_none() {
            Self::say(
                path_of(n),
                format!("blank: {} wants a value in {parent}", self.name),
                out,
            );
        }
        for c in kids(n) {
            self.check(c, out);
        }
    }

    fn say(path: String, message: String, out: &mut Vec<Entry>) {
        out.push(Entry::new(Kind::Schema, path, message));
    }
}
