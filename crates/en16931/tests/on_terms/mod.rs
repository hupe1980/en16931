//! A finding's path names a term its rule declares.
//!
//! `Rule::terms` is what `rules --term` and `explain` search. A path outside
//! it is either the wrong term (a missing buyer identifier reported at the
//! seller) or an incomplete declaration — both are bugs a user meets. A group-level path (`BG-23`) needs a rule that declares terms
//! at all. Restrictions are exempt: their path *is* their declared term.

#![allow(dead_code)] // each including suite uses a subset

use en16931::validation::Finding;
use en16931::validation::rules::{explain, explain_restriction};

/// Rules whose path is deliberately not among their terms, with why.
pub const EXEMPT: &[(&str, &str)] = &[
    // `Path` has no form for BG-DEX-09; BG-22 is the group whose BT-115 a
    // third-party payment adjusts (`BR-DEX-09`).
    ("BR-DEX-10", "BG-DEX-09 has no path; reported at BG-22"),
    ("BR-DEX-11", "BG-DEX-09 has no path; reported at BG-22"),
    ("BR-DEX-12", "BG-DEX-09 has no path; reported at BG-22"),
];

/// `None` when `f` is on its rule's terms, else what is wrong.
pub fn violation(f: &Finding) -> Option<String> {
    if EXEMPT.iter().any(|(id, _)| *id == f.rule) {
        return None;
    }
    let Some(rule) = explain(&f.rule) else {
        return explain_restriction(&f.rule)
            .is_none()
            .then(|| format!("{} is not registered", f.rule));
    };
    match f.path.term {
        Some(t) if !rule.terms.contains(&t) => Some(format!(
            "{} reports {} but declares {:?}",
            f.rule, f.path, rule.terms
        )),
        None if rule.terms.is_empty() => Some(format!(
            "{} reports {} and declares no terms",
            f.rule, f.path
        )),
        _ => None,
    }
}
