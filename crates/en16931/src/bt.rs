//! [`BtId`], [`BgId`] and [`Path`] — where a finding is, in business terms
//! (`BG-23[1]/BT-117`) rather than XPath.

use core::fmt;

/// A business term identifier — `BT-117`.
///
/// A `u16` newtype, so findings filter by term without parsing.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(transparent))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct BtId(pub u16);

impl fmt::Display for BtId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        crate::fmt::padded(f, &format!("BT-{}", self.0))
    }
}

/// A business group identifier — `BG-23`.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(transparent))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct BgId(pub u16);

impl fmt::Display for BgId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        crate::fmt::padded(f, &format!("BG-{}", self.0))
    }
}

/// The business group a finding sits in.
///
/// Only the groups that can repeat, or that a rule needs to distinguish, are
/// enumerated — a finding on BT-1 is simply [`Group::Document`].
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[non_exhaustive]
pub enum Group {
    /// The invoice header — BT-1 … BT-24, and anything not in a group below.
    Document,
    /// BG-4 SELLER (and BG-5 / BG-6 beneath it).
    Seller,
    /// BG-7 BUYER (and BG-8 / BG-9 beneath it).
    Buyer,
    /// BG-10 PAYEE.
    Payee,
    /// BG-11 SELLER TAX REPRESENTATIVE PARTY (and BG-12 beneath it).
    TaxRepresentative,
    /// BG-13 DELIVERY INFORMATION.
    Delivery,
    /// BG-16 PAYMENT INSTRUCTIONS.
    Payment,
    /// BG-20 DOCUMENT LEVEL ALLOWANCES.
    DocumentAllowance,
    /// BG-21 DOCUMENT LEVEL CHARGES.
    DocumentCharge,
    /// BG-22 DOCUMENT TOTALS.
    Totals,
    /// BG-23 VAT BREAKDOWN.
    VatBreakdown,
    /// BG-24 ADDITIONAL SUPPORTING DOCUMENTS.
    Attachment,
    /// BG-25 INVOICE LINE (and BG-26 … BG-32 beneath it).
    Line,
    /// ZUGFeRD / Factur-X EXTENDED's lines that group or inform, marked by
    /// BT-X-8 ([`crate::extensions::GroupingLine`]).
    GroupingLine,
    /// ZUGFeRD / Factur-X EXTENDED's BG-X-45
    /// ([`crate::extensions::AdvancePayment`]).
    AdvancePayment,
    /// The XRechnung Extension's BG-DEX-01
    /// ([`crate::extensions::SubInvoiceLine`]).
    SubInvoiceLine,
    /// The XRechnung Extension's BG-DEX-09
    /// ([`crate::extensions::ThirdPartyPayment`]).
    ThirdPartyPayment,
}

impl Group {
    /// Every group, in BG order.
    pub const ALL: &'static [Self] = &[
        Self::Document,
        Self::Seller,
        Self::Buyer,
        Self::Payee,
        Self::TaxRepresentative,
        Self::Delivery,
        Self::Payment,
        Self::DocumentAllowance,
        Self::DocumentCharge,
        Self::Totals,
        Self::VatBreakdown,
        Self::Attachment,
        Self::Line,
        Self::GroupingLine,
        Self::AdvancePayment,
        Self::SubInvoiceLine,
        Self::ThirdPartyPayment,
    ];

    /// The name of an extension group, as [`crate::Profile::extensions`] lists
    /// it; `None` for a group of the core model.
    #[must_use]
    pub const fn extension(self) -> Option<&'static str> {
        match self {
            Self::GroupingLine => Some(crate::extensions::GROUPING_LINES),
            Self::AdvancePayment => Some(crate::extensions::ADVANCE_PAYMENTS),
            Self::SubInvoiceLine => Some(crate::extensions::SUB_INVOICE_LINES),
            Self::ThirdPartyPayment => Some(crate::extensions::THIRD_PARTY_PAYMENTS),
            _ => None,
        }
    }

    /// The BG number, where the group has one.
    #[must_use]
    pub const fn bg(self) -> Option<BgId> {
        Some(match self {
            Self::Document
            | Self::GroupingLine
            | Self::AdvancePayment
            | Self::SubInvoiceLine
            | Self::ThirdPartyPayment => return None,
            Self::Seller => BgId(4),
            Self::Buyer => BgId(7),
            Self::Payee => BgId(10),
            Self::TaxRepresentative => BgId(11),
            Self::Delivery => BgId(13),
            Self::Payment => BgId(16),
            Self::DocumentAllowance => BgId(20),
            Self::DocumentCharge => BgId(21),
            Self::Totals => BgId(22),
            Self::VatBreakdown => BgId(23),
            Self::Attachment => BgId(24),
            Self::Line => BgId(25),
        })
    }

    /// Whether this group may occur more than once, so a [`Path`] into it needs
    /// an index.
    #[must_use]
    pub const fn repeats(self) -> bool {
        matches!(
            self,
            Self::DocumentAllowance
                | Self::DocumentCharge
                | Self::VatBreakdown
                | Self::Attachment
                | Self::Line
                | Self::GroupingLine
                | Self::AdvancePayment
                | Self::SubInvoiceLine
                | Self::ThirdPartyPayment
        )
    }
}

/// Where in the invoice a finding is.
///
/// Renders as `BG-25[2]/BT-151` — group, occurrence, term. Any part may be
/// absent: a rule about a missing group has no term, and a rule about the header
/// has no group or index. An extension group renders by its own name: `BT-X-8[0]`,
/// `BG-X-45`.
///
/// ```
/// use en16931::bt::{BtId, Group, Path};
///
/// assert_eq!(Path::term(BtId(1)).to_string(), "BT-1");
/// assert_eq!(Path::at(Group::Line, 2).to_string(), "BG-25[2]");
/// assert_eq!(Path::at_term(Group::Line, 2, BtId(151)).to_string(), "BG-25[2]/BT-151");
/// assert_eq!(Path::group(Group::Totals).to_string(), "BG-22");
/// ```
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Path {
    /// Which group.
    pub group: Group,
    /// Which occurrence, zero-based, for a repeating group.
    pub index: Option<usize>,
    /// Which business term, when the finding is about one.
    pub term: Option<BtId>,
}

impl Path {
    /// A header term — `BT-1`.
    #[must_use]
    pub const fn term(term: BtId) -> Self {
        Self {
            group: Group::Document,
            index: None,
            term: Some(term),
        }
    }

    /// A whole group — `BG-22`.
    #[must_use]
    pub const fn group(group: Group) -> Self {
        Self {
            group,
            index: None,
            term: None,
        }
    }

    /// A term within a non-repeating group — `BG-22/BT-109`.
    #[must_use]
    pub const fn group_term(group: Group, term: BtId) -> Self {
        Self {
            group,
            index: None,
            term: Some(term),
        }
    }

    /// One occurrence of a repeating group — `BG-25[2]`.
    #[must_use]
    pub const fn at(group: Group, index: usize) -> Self {
        Self {
            group,
            index: Some(index),
            term: None,
        }
    }

    /// A term in one occurrence — `BG-25[2]/BT-151`.
    #[must_use]
    pub const fn at_term(group: Group, index: usize, term: BtId) -> Self {
        Self {
            group,
            index: Some(index),
            term: Some(term),
        }
    }

    /// The whole document, for rules that are not about any one place.
    #[must_use]
    pub const fn document() -> Self {
        Self {
            group: Group::Document,
            index: None,
            term: None,
        }
    }
}

impl fmt::Display for Path {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut s = String::new();
        let group = match self.group.extension() {
            Some(name) => Some(name.to_owned()),
            None => self.group.bg().map(|bg| bg.to_string()),
        };
        if let Some(group) = group {
            s.push_str(&group);
            if let Some(i) = self.index {
                s.push_str(&format!("[{i}]"));
            }
        }
        if let Some(t) = self.term {
            if !s.is_empty() {
                s.push('/');
            }
            s.push_str(&t.to_string());
        }
        if s.is_empty() {
            s.push_str("Invoice");
        }
        crate::fmt::padded(f, &s)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_the_language_the_standard_speaks() {
        assert_eq!(Path::document().to_string(), "Invoice");
        assert_eq!(Path::term(BtId(1)).to_string(), "BT-1");
        assert_eq!(Path::group(Group::Totals).to_string(), "BG-22");
        assert_eq!(
            Path::group_term(Group::Totals, BtId(109)).to_string(),
            "BG-22/BT-109"
        );
        assert_eq!(Path::at(Group::VatBreakdown, 0).to_string(), "BG-23[0]");
        assert_eq!(
            Path::at_term(Group::Line, 2, BtId(151)).to_string(),
            "BG-25[2]/BT-151"
        );
        assert_eq!(
            Path::at_term(Group::GroupingLine, 0, BtId(131)).to_string(),
            "BT-X-8[0]/BT-131"
        );
        assert_eq!(Path::group(Group::AdvancePayment).to_string(), "BG-X-45");
    }

    /// `Group::ALL` lists every variant; the exhaustive `match` breaks the
    /// build when a variant is added.
    #[test]
    fn every_group_is_in_all() {
        for g in Group::ALL {
            match g {
                Group::Document
                | Group::Seller
                | Group::Buyer
                | Group::Payee
                | Group::TaxRepresentative
                | Group::Delivery
                | Group::Payment
                | Group::DocumentAllowance
                | Group::DocumentCharge
                | Group::Totals
                | Group::VatBreakdown
                | Group::Attachment
                | Group::Line
                | Group::GroupingLine
                | Group::AdvancePayment
                | Group::SubInvoiceLine
                | Group::ThirdPartyPayment => (),
            }
        }
        assert_eq!(Group::ALL.len(), 17);
        // BG numbers ascend, so the derived `Ord` on `Path` follows the standard.
        let bgs: Vec<_> = Group::ALL.iter().filter_map(|g| g.bg()).collect();
        assert!(bgs.windows(2).all(|w| w[0] < w[1]), "{bgs:?}");
    }

    #[test]
    fn repeating_groups_are_exactly_the_ones_that_need_an_index() {
        const REPEATING: &[Group] = &[
            Group::DocumentAllowance,
            Group::DocumentCharge,
            Group::VatBreakdown,
            Group::Attachment,
            Group::Line,
            Group::GroupingLine,
            Group::AdvancePayment,
            Group::SubInvoiceLine,
            Group::ThirdPartyPayment,
        ];
        for g in Group::ALL {
            assert_eq!(g.repeats(), REPEATING.contains(g), "{g:?}");
        }
    }

    #[test]
    fn group_numbers_match_the_standard() {
        assert_eq!(Group::Seller.bg(), Some(BgId(4)));
        assert_eq!(Group::Buyer.bg(), Some(BgId(7)));
        assert_eq!(Group::VatBreakdown.bg(), Some(BgId(23)));
        assert_eq!(Group::Line.bg(), Some(BgId(25)));
        assert_eq!(Group::Document.bg(), None);
    }

    #[test]
    fn paths_sort_stably_for_diffable_reports() {
        let mut v = [
            Path::at_term(Group::Line, 2, BtId(151)),
            Path::at_term(Group::Line, 0, BtId(151)),
            Path::term(BtId(1)),
        ];
        v.sort();
        assert_eq!(v[0], Path::term(BtId(1)));
        assert_eq!(v[1], Path::at_term(Group::Line, 0, BtId(151)));
    }
}
