//! The UBL 2.1 binding.
//!
//! UBL has two document elements, `Invoice` and `CreditNote`, in different
//! namespaces; [`en16931::DocumentKind`] selects between them.
//!
//! Reading and writing go through the crate's façade with [`crate::Syntax::Ubl`].
//! This module holds the element [`order`], the [`prohibitions`], the
//! single-occurrence set ([`once`]), Peppol's "exactly one child" rules
//! ([`exactly_one`]) and the namespaces ([`ns`]).

pub mod exactly_one;
pub mod once;
pub mod order;
pub mod prohibitions;
pub(crate) mod read;
pub(crate) mod syntax;
pub(crate) mod write;

/// The structure of a UBL document (`crate::schema`).
pub(crate) const SCHEMA: crate::schema::Schema = crate::schema::Schema {
    name: "the UBL 2.1 schema",
    children: order::children_of,
    required: order::REQUIRED,
    never_blank: &[
        "Date",
        "Time",
        "Amount",
        "Quantity",
        "Percent",
        "Numeric",
        "Indicator",
        "Measure",
    ],
    foreign: "UBLExtensions",
};

/// The single-occurrence table, compiled once.
pub(crate) fn once_table() -> &'static crate::xml::Once {
    static TABLE: std::sync::OnceLock<crate::xml::Once> = std::sync::OnceLock::new();
    TABLE.get_or_init(|| crate::xml::Once::new(once::ONCE))
}

/// [`once_table`] with Peppol's [`exactly_one`] rows, for a document under
/// Peppol BIS. Schema rows come first, so a node both report is reported once,
/// by the schema's row.
pub(crate) fn peppol_once_table() -> &'static crate::xml::Once {
    static TABLE: std::sync::OnceLock<crate::xml::Once> = std::sync::OnceLock::new();
    TABLE.get_or_init(|| crate::xml::Once::new(once::ONCE.iter().chain(exactly_one::EXACTLY_ONE)))
}

#[doc(hidden)]
pub mod prohibitions_generated;

/// The core prohibitions a profile's declared extension groups need waived.
///
/// `UBL-CR-470` (`cac:PrepaidPayment`, BG-DEX-09) and `UBL-CR-646`
/// (`cac:SubInvoiceLine`, BG-DEX-01) are waived when [`Profile::extensions`]
/// declares the matching group, the same field `EN-EXT-01` reads.
///
/// [`Profile::extensions`]: en16931::validation::profile::Profile::extensions
pub(crate) fn waivers(
    profile: &'static en16931::validation::profile::Profile,
) -> &'static [&'static str] {
    let subs = profile
        .extensions
        .contains(&en16931::extensions::SUB_INVOICE_LINES);
    let third = profile
        .extensions
        .contains(&en16931::extensions::THIRD_PARTY_PAYMENTS);
    match (subs, third) {
        (true, true) => &["UBL-CR-646", "UBL-CR-470"],
        (true, false) => &["UBL-CR-646"],
        (false, true) => &["UBL-CR-470"],
        (false, false) => &[],
    }
}

/// The UBL namespaces, for a caller that needs to recognise a document before
/// handing it over.
pub mod ns {
    /// `oasis:…:Invoice-2`.
    pub const INVOICE: &str = "urn:oasis:names:specification:ubl:schema:xsd:Invoice-2";
    /// `oasis:…:CreditNote-2`.
    pub const CREDIT_NOTE: &str = "urn:oasis:names:specification:ubl:schema:xsd:CreditNote-2";
}
