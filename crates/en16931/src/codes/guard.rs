//! Checking a code when it is written, returning a [`CodeError`] with a hint
//! (successor of a [withdrawn](WITHDRAWN) code, case, whitespace).
//!
//! ```
//! use en16931::codes::guard;
//!
//! let err = guard::unit("kwh").unwrap_err();
//! assert!(err.to_string().contains("did you mean \"KWH\""));
//!
//! // Withdrawn; the hint names 0204.
//! let err = guard::eas("9958").unwrap_err();
//! assert!(err.to_string().contains("0204"));
//!
//! assert_eq!(guard::eas("0204")?.as_str(), "0204");
//! assert_eq!(guard::unit("KWH")?.as_str(), "KWH");
//! # Ok::<(), en16931::codes::guard::CodeError>(())
//! ```
//!
//! Each function checks the same generated list as the corresponding rule;
//! validation reports the code whether or not this layer is used.

use core::fmt;

use super::{contains, generated as lists};
use crate::invoice::Code;

// ── Withdrawn codes ───────────────────────────────────────────────────────────

/// A withdrawn EAS code and its successor. Tests assert each code is absent
/// from the current list and each successor present.
///
/// | Code | Was | Withdrawn | Use |
/// |---|---|---|---|
/// | `9901` | DK:CPR | 2023-11-30 | `0096` |
/// | `9902` | DK:CVR | 2023-11-30 | `0184` |
/// | `9904` | DK:SE | 2023-11-30 | `0198` |
/// | `9905` | DK:VANS | 2023-11-30 | — |
/// | `9906` | IT:VAT | 2023-07-31 | `0211` |
/// | `9907` | IT:CF | 2023-07-31 | `0210` |
/// | `9917` | IS:KT | — | `0196` |
/// | `9921` | IT:IPA | 2023-11-30 | `0201` |
/// | `9954` | NL:OINO | — | `0190` |
/// | `9955` | SE:VAT | 2023-07-31 | `0007` |
/// | `9956` | BE:CBE | 2023-12-31 | `0208` |
/// | `9958` | DE:LID | 2023-07-31 | `0204` |
pub struct Withdrawn {
    /// The code that no longer belongs to the list.
    pub code: &'static str,
    /// What it used to mean.
    pub was: &'static str,
    /// The code to use instead, when the authority names one (`None` for `9905`).
    pub use_instead: Option<&'static str>,
    /// The extra sentence worth saying, if any.
    pub note: Option<&'static str>,
}

/// The withdrawn EAS schemes this crate has a hint for, not every one withdrawn.
///
/// From the OpenPeppol eDEC code-list change log.
pub static WITHDRAWN: &[Withdrawn] = &[
    Withdrawn {
        code: "9901",
        was: "DK:CPR — Danish Ministry of the Interior and Health",
        use_instead: Some("0096"),
        note: None,
    },
    Withdrawn {
        code: "9902",
        was: "DK:CVR — the Danish Commerce and Companies Agency",
        use_instead: Some("0184"),
        note: None,
    },
    Withdrawn {
        code: "9904",
        was: "DK:SE — Danish Ministry of Taxation",
        use_instead: Some("0198"),
        note: None,
    },
    Withdrawn {
        code: "9905",
        was: "DK:VANS — Danish VANS providers",
        use_instead: None,
        note: Some(
            "withdrawn on 2023-11-30 with no successor; use the party's own registry scheme",
        ),
    },
    Withdrawn {
        code: "9906",
        was: "IT:VAT — Italian VAT number",
        use_instead: Some("0211"),
        note: None,
    },
    Withdrawn {
        code: "9907",
        was: "IT:CF — Italian codice fiscale",
        use_instead: Some("0210"),
        note: None,
    },
    Withdrawn {
        code: "9917",
        was: "IS:KT — Icelandic kennitala",
        use_instead: Some("0196"),
        note: None,
    },
    Withdrawn {
        code: "9921",
        was: "IT:IPA — Indice delle Pubbliche Amministrazioni",
        use_instead: Some("0201"),
        note: None,
    },
    Withdrawn {
        code: "9954",
        was: "NL:OINO — Dutch Overheidsidentificatienummer",
        use_instead: Some("0190"),
        note: None,
    },
    Withdrawn {
        code: "9955",
        was: "SE:VAT — Swedish VAT number",
        use_instead: Some("0007"),
        note: None,
    },
    Withdrawn {
        code: "9956",
        was: "BE:CBE — Belgian Crossroads Bank for Enterprises",
        use_instead: Some("0208"),
        note: None,
    },
    Withdrawn {
        code: "9958",
        was: "DE:LID — the Peppol Leitweg-ID scheme",
        use_instead: Some("0204"),
        note: Some(
            "the Leitweg-ID itself belongs in BT-10 (buyer reference) under XRechnung's BR-DE-15; \
             0204 is the scheme for addressing that authority as a Peppol participant",
        ),
    },
];

/// The withdrawal record for `code`, if there is one.
#[must_use]
pub fn withdrawn(code: &str) -> Option<&'static Withdrawn> {
    WITHDRAWN.iter().find(|w| w.code == code)
}

// ── The error ─────────────────────────────────────────────────────────────────

/// A value that is not in the code list its business term draws from.
///
/// Carries the rule that reports it at validation time.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CodeError {
    /// The business terms the list serves — `"BT-34 / BT-49"`.
    pub terms: &'static str,
    /// What the list is — `"the CEF EAS code list"`.
    pub list: &'static str,
    /// The rule that reports this at validation time — `"BR-CL-25"`.
    pub rule: &'static str,
    /// The offered value.
    pub value: String,
    /// What to do instead, when this crate can tell. See [`CodeList::advice`].
    pub hint: Option<String>,
}

impl fmt::Display for CodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{:?} is not in {} ({}, {})",
            self.value, self.list, self.terms, self.rule
        )?;
        if let Some(h) = &self.hint {
            write!(f, " — {h}")?;
        }
        Ok(())
    }
}

impl core::error::Error for CodeError {}

// ── The lists, as guarded values ──────────────────────────────────────────────

/// One code list, together with what it is for.
///
/// Public so a caller can guard a list with no named function here.
pub struct CodeList {
    /// The business terms it serves.
    pub terms: &'static str,
    /// A human name for it.
    pub name: &'static str,
    /// The rule that checks it.
    pub rule: &'static str,
    /// The values, sorted.
    pub values: &'static [&'static str],
    /// Whether [`WITHDRAWN`] describes this list. Only the EAS list does.
    pub tracks_withdrawals: bool,
}

impl CodeList {
    /// Whether `value` is in the list — a binary search, as [`super::contains`].
    #[must_use]
    pub fn accepts(&self, value: &str) -> bool {
        contains(self.values, value)
    }

    /// Check `value`, returning it as a [`Code`] or saying what is wrong.
    ///
    /// # Errors
    /// [`CodeError`] when the value is not in the list, carrying a [`hint`]
    /// where one can be derived.
    ///
    /// [`hint`]: CodeError::hint
    pub fn check(&self, value: &str) -> Result<Code, CodeError> {
        if self.accepts(value) {
            return Ok(Code::new(value));
        }
        Err(CodeError {
            terms: self.terms,
            list: self.name,
            rule: self.rule,
            value: value.to_owned(),
            hint: self.advice(value),
        })
    }

    /// A hint for a rejected value: a withdrawn code's successor, surrounding
    /// whitespace, or a case mismatch, in that order. `None` otherwise (also
    /// for an accepted value); no edit-distance guessing.
    #[must_use]
    pub fn advice(&self, value: &str) -> Option<String> {
        if self.accepts(value) {
            return None;
        }
        if self.tracks_withdrawals
            && let Some(w) = withdrawn(value)
        {
            let mut s = format!("{value} was {}, and has been withdrawn", w.was);
            if let Some(r) = w.use_instead {
                s.push_str(&format!("; use {r} instead"));
            }
            if let Some(n) = w.note {
                s.push_str(&format!(" ({n})"));
            }
            return Some(s);
        }
        let trimmed = value.trim();
        if trimmed != value && self.accepts(trimmed) {
            return Some(format!(
                "{trimmed:?} is valid — this value has surrounding whitespace, and \
                 EN 16931-1 §6.5.8 requires codes \"entered exactly as shown\""
            ));
        }
        self.values
            .iter()
            .find(|c| c.eq_ignore_ascii_case(trimmed))
            .map(|c| format!("did you mean {c:?}? Code lists are case-sensitive"))
    }
}

/// Declare the guarded lists and their one-line constructors together, so a new
/// list cannot get a function without its metadata or the reverse.
macro_rules! guarded {
    ($(
        $(#[$attr:meta])*
        $konst:ident / $func:ident = $values:ident,
        terms: $terms:literal, list: $name:literal, rule: $rule:literal
        $(, withdrawals: $w:literal)?;
    )*) => {
        $(
            #[doc = concat!("The ", $name, " — ", $terms, ", checked by `", $rule, "`.")]
            pub static $konst: CodeList = CodeList {
                terms: $terms,
                name: $name,
                rule: $rule,
                values: lists::$values,
                tracks_withdrawals: false $(|| $w)?,
            };

            $(#[$attr])*
            ///
            /// # Errors
            #[doc = concat!("[`CodeError`] when the value is not in [`", stringify!($konst), "`].")]
            pub fn $func(value: &str) -> Result<Code, CodeError> {
                $konst.check(value)
            }
        )*

        /// Every guarded list, for tests and for listing them.
        pub static ALL: &[&CodeList] = &[$(&$konst),*];
    };
}

guarded! {
    /// BT-34 / BT-49 — the electronic address scheme.
    EAS / eas = EAS_SCHEMES,
        terms: "BT-34 / BT-49", list: "the CEF EAS code list", rule: "BR-CL-25",
        withdrawals: true;

    /// BT-130 / BT-150 — the unit of measure.
    UNIT / unit = UNIT_CODES,
        terms: "BT-130 / BT-150", list: "UN/ECE Recommendation 20 with the Rec 21 extension",
        rule: "BR-CL-23";

    /// BT-5 / BT-6 — the currency.
    CURRENCY / currency = CURRENCY_CODES,
        terms: "BT-5 / BT-6", list: "ISO 4217 alpha-3", rule: "BR-CL-04";

    /// BT-40 / BT-55 / BT-69 / BT-80 — the country.
    COUNTRY / country = COUNTRY_CODES,
        terms: "BT-40 / BT-55 / BT-69 / BT-80", list: "ISO 3166-1 alpha-2", rule: "BR-CL-14";

    /// BT-3 on an invoice. A credit note draws from [`CREDIT_NOTE_TYPE`].
    INVOICE_TYPE / invoice_type = INVOICE_TYPE_CODES,
        terms: "BT-3 (invoice)", list: "UNTDID 1001, invoice subset", rule: "BR-CL-01";

    /// BT-3 on a credit note.
    CREDIT_NOTE_TYPE / credit_note_type = CREDIT_NOTE_TYPE_CODES,
        terms: "BT-3 (credit note)", list: "UNTDID 1001, credit-note subset", rule: "BR-CL-01";

    /// BT-95 / BT-102 / BT-118 / BT-151 — the VAT category. See also
    /// [`crate::VatCategory::from_code`].
    VAT_CATEGORY / vat_category = VAT_CATEGORY_CODES,
        terms: "BT-95 / BT-102 / BT-118 / BT-151", list: "UNCL 5305", rule: "BR-CL-17";

    /// BT-81 — the payment means.
    PAYMENT_MEANS / payment_means = PAYMENT_MEANS_CODES,
        terms: "BT-81", list: "UNTDID 4461", rule: "BR-CL-16";

    /// BT-121 — the VAT exemption reason code.
    VATEX / vatex = VATEX_CODES,
        terms: "BT-121", list: "the CEF VATEX code list", rule: "BR-CL-22";

    /// BT-98 / BT-140 — the allowance reason code.
    ALLOWANCE_REASON / allowance_reason = ALLOWANCE_REASON_CODES,
        terms: "BT-98 / BT-140", list: "UNCL 5189", rule: "BR-CL-19";

    /// BT-105 / BT-145 — the charge reason code.
    CHARGE_REASON / charge_reason = CHARGE_REASON_CODES,
        terms: "BT-105 / BT-145", list: "UNCL 7161", rule: "BR-CL-20";

    /// BT-21 — the invoice note subject code.
    NOTE_SUBJECT / note_subject = NOTE_SUBJECT_CODES,
        terms: "BT-21", list: "UNCL 4451", rule: "BR-CL-08";

    /// BT-8 — the VAT point date code.
    VAT_POINT_DATE / vat_point_date = VAT_POINT_DATE_CODES,
        terms: "BT-8", list: "UNTDID 2005, the three EN 16931 values", rule: "BR-CL-06";

    /// BT-18-1 / BT-128-1 — the invoiced object identifier scheme.
    REFERENCE_QUALIFIER / reference_qualifier = REFERENCE_QUALIFIERS,
        terms: "BT-18-1 / BT-128-1", list: "UNTDID 1153", rule: "BR-CL-07";

    /// BT-29-1 / BT-46-1 / BT-71-1 / BT-157-1 — an ISO 6523 scheme.
    ICD / icd = ICD_SCHEMES,
        terms: "BT-29-1 / BT-46-1 / BT-71-1 / BT-157-1", list: "the ISO 6523 ICD list",
        rule: "BR-CL-10";

    /// BT-158-1 — the item classification scheme.
    ITEM_CLASSIFICATION / item_classification = ITEM_CLASSIFICATION_SCHEMES,
        terms: "BT-158-1", list: "UNTDID 7143", rule: "BR-CL-13";
}

// ── Value shapes, for the schemes that have one ───────────────────────────────

/// The EAS schemes whose value [`eas_value`] checks, not merely the code.
pub const CHECKED_EAS_SCHEMES: &[&str] = &["0088"];

/// Whether [`eas_value`] can say anything about a value under `scheme`.
///
/// Tells "verified" from "not verifiable here" when `eas_value` returns `Ok`.
#[must_use]
pub fn eas_value_is_checkable(scheme: &str) -> bool {
    CHECKED_EAS_SCHEMES.contains(&scheme)
}

/// Check an electronic address value against its EAS scheme's own format.
///
/// `BR-CL-25` checks only the scheme code. Only schemes with a fixed,
/// self-verifying format are checked:
///
/// | Scheme | Check |
/// |---|---|
/// | `0088` GLN | 13 digits, GS1 mod-10 check digit |
///
/// # Errors
/// [`CodeError`] when `scheme` is one of [`CHECKED_EAS_SCHEMES`] and `value`
/// does not have its shape. `Ok(())` for every other scheme — ask
/// [`eas_value_is_checkable`] whether that means anything.
pub fn eas_value(scheme: &str, value: &str) -> Result<(), CodeError> {
    let problem = match scheme {
        "0088" => gln_problem(value),
        _ => None,
    };
    match problem {
        None => Ok(()),
        Some(hint) => Err(CodeError {
            terms: EAS.terms,
            list: "the set of valid GS1 GLNs",
            rule: EAS.rule,
            value: value.to_owned(),
            hint: Some(hint),
        }),
    }
}

/// What is wrong with `value` as a GS1 GLN, if anything.
///
/// GTIN-13 check digit: weights 1 and 3 alternating from the left over the
/// first twelve digits; the check digit brings the sum to a multiple of ten.
fn gln_problem(value: &str) -> Option<String> {
    if value.len() != 13 || !value.bytes().all(|b| b.is_ascii_digit()) {
        return Some(format!(
            "a GS1 GLN (scheme 0088) is exactly 13 digits, and this is {} character(s). \
             Identifiers that are not GLNs — a BDEW Marktlokations-ID, a customer number — \
             need their own EAS scheme, not 0088",
            value.chars().count()
        ));
    }
    let digits: Vec<u32> = value.bytes().map(|b| u32::from(b - b'0')).collect();
    let sum: u32 = digits[..12]
        .iter()
        .enumerate()
        .map(|(i, d)| d * if i % 2 == 0 { 1 } else { 3 })
        .sum();
    let expected = (10 - sum % 10) % 10;
    (digits[12] != expected).then(|| {
        format!(
            "the GS1 check digit is wrong: 13 digits, but {} ends in {} where the \
             first twelve require {expected}",
            value, digits[12]
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every entry is absent from the list; every successor is present.
    #[test]
    fn withdrawn_codes_are_really_gone() {
        for w in WITHDRAWN {
            assert!(
                !EAS.accepts(w.code),
                "{} is in EAS_SCHEMES, so it is not withdrawn",
                w.code
            );
            if let Some(r) = w.use_instead {
                assert!(
                    EAS.accepts(r),
                    "{} advises {r}, which is not in EAS_SCHEMES",
                    w.code
                );
            }
        }
    }

    #[test]
    fn the_leitweg_scheme_names_its_successor_and_bt_10() {
        let e = eas("9958").unwrap_err();
        let msg = e.to_string();
        assert!(msg.contains("BR-CL-25"), "{msg}");
        assert!(msg.contains("withdrawn"), "{msg}");
        assert!(msg.contains("use 0204 instead"), "{msg}");
        assert!(msg.contains("BT-10"), "{msg}");
        assert!(eas("0204").is_ok(), "the successor is accepted");
        assert!(eas("0088").is_ok(), "GLN");
    }

    #[test]
    fn case_and_whitespace_are_named_rather_than_silently_fixed() {
        let e = unit("kwh").unwrap_err();
        assert!(e.to_string().contains("did you mean \"KWH\""), "{e}");
        let e = unit(" KWH").unwrap_err();
        assert!(e.to_string().contains("whitespace"), "{e}");
        assert!(unit("KWH").is_ok());
    }

    /// Case folding is only a safe hint because no list is ambiguous under it.
    #[test]
    fn case_folding_is_unambiguous() {
        for list in ALL {
            let mut folded: Vec<String> = list.values.iter().map(|v| v.to_uppercase()).collect();
            folded.sort_unstable();
            let before = folded.len();
            folded.dedup();
            assert_eq!(
                before,
                folded.len(),
                "{} has two values differing only in case, so a case hint could mislead",
                list.name
            );
        }
    }

    /// No user-facing sentence carries a run of spaces.
    ///
    /// Guards against source indentation leaking into multi-line literals.
    #[test]
    fn no_rule_text_or_advice_contains_a_run_of_spaces() {
        for r in crate::validation::rules::all() {
            assert!(
                !r.text.contains("  "),
                "{}'s text contains a run of spaces: {:?}",
                r.id,
                r.text
            );
        }
        for msg in [
            gln_problem("12345").expect("too short"),
            gln_problem("4012345000008").expect("bad check digit"),
            EAS.advice("9958").expect("withdrawn"),
            UNIT.advice("kwh").expect("case"),
            UNIT.advice(" KWH").expect("whitespace"),
        ] {
            assert!(
                !msg.contains("  "),
                "advice contains a run of spaces: {msg:?}"
            );
        }
    }

    #[test]
    fn nothing_is_guessed() {
        let e = unit("FURLONG").unwrap_err();
        assert_eq!(e.hint, None, "no edit distance, no guessing");
        // One character from both `KWH` and `KWT`.
        assert!(!UNIT.accepts("KWQ"));
        assert_eq!(UNIT.advice("KWQ"), None);
        assert_eq!(UNIT.advice("KWH"), None);
    }

    /// Every guarded list points at the list its rule actually checks.
    #[test]
    fn guarded_lists_agree_with_their_rules() {
        assert_eq!(EAS.values, lists::EAS_SCHEMES);
        assert_eq!(UNIT.values, lists::UNIT_CODES);
        assert_eq!(VAT_CATEGORY.values, lists::VAT_CATEGORY_CODES);
        for list in ALL {
            assert!(!list.values.is_empty(), "{} is empty", list.name);
            let rule = crate::validation::rules::CORE
                .iter()
                .find(|r| r.id.as_str() == list.rule)
                .unwrap_or_else(|| panic!("{} names {}, no core rule", list.name, list.rule));
            // `BT-18-1` is a component of BT-18.
            let first = list.terms.split([' ', '/']).next().expect("a term");
            let term: String = first.splitn(3, '-').take(2).collect::<Vec<_>>().join("-");
            assert!(
                rule.terms.iter().any(|t| t.to_string() == term),
                "{} names {}, which is about {:?}",
                list.terms,
                list.rule,
                rule.terms
            );
        }
    }

    #[test]
    fn the_two_bt_3_lists_are_guarded_separately() {
        // BR-CL-01 picks the list by document kind.
        assert!(invoice_type("380").is_ok());
        assert!(invoice_type("381").is_err());
        assert!(credit_note_type("381").is_ok());
        assert!(credit_note_type("380").is_err());
    }
}
