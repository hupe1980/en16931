//! Reading UN/CEFACT CII D16B into the semantic model.
//!
//! Every element is mapped or recorded as
//! [`Unmapped`](crate::report::Kind::Unmapped) (`Parent/Child`); where children
//! are picked by name, [`Unmapped::rest`] records the others. A value the
//! model cannot hold is recorded as [`Malformed`](crate::report::Kind::Malformed)
//! and the field left absent.
//!
//! `ram:ID` and `ram:GlobalID` are both read into `Party::identifiers`. BT-7
//! and BT-8, repeated on each tax breakdown entry, collapse to the document
//! level; BT-8 is translated from UNTDID 2475 to 2005 (see [`super`]).

use en16931::extensions::{GroupingLine, SubLineQuantity, ThirdPartyPayment};
use en16931::invoice::*;
use en16931::{
    Date, DocumentKind, DocumentReference, Identifier, InvoiceAmount, Percentage, Quantity,
};

use crate::report::{Collector, Entry, Kind};
use crate::unmapped::Unmapped;
use crate::xml::Term;
use crate::xml::{Node, further, further_group, keep, kid, kids, name};

/// Reads one `rsm:CrossIndustryInvoice` into an [`Invoice`].
#[derive(Default)]
pub(crate) struct Reader {
    /// Elements encountered and not mapped.
    unmapped: Unmapped,
    /// Everything else the reader has to say, in document order.
    entries: Collector,
    /// BT-5, pre-scanned: lines come before the header settlement that
    /// carries it, and every amount's `@currencyID` is checked against it.
    currency: Option<String>,
    /// BT-24, pre-scanned: a term is missing only if the declared profile
    /// runs the rule requiring it (`crate::required`).
    bt24: Option<String>,
    /// Whether BT-24 declares a profile KoSIT's configuration judges.
    kosit: bool,
    /// Whether BT-24 declares ZUGFeRD / Factur-X EXTENDED.
    extended: bool,
}

/// Trimmed text of this element, empty when there is none.
fn own_text(n: Node<'_, '_>) -> String {
    crate::xml::text(n).unwrap_or_default()
}

/// Trimmed text of the first child named `want`, or `None` when the element is
/// absent or empty ([`crate::xml::child_text`], shared with the UBL reader).
fn text(n: Node<'_, '_>, want: &str) -> Option<String> {
    crate::xml::child_text(n, want)
}

/// `None` for an empty string.
fn non_empty(s: String) -> Option<String> {
    (!s.is_empty()).then_some(s)
}

fn code(n: Node<'_, '_>, want: &str) -> Option<Code> {
    text(n, want).map(Code::new)
}

/// An `Identifier` from an element with an optional `@schemeID`.
fn identifier(n: Node<'_, '_>) -> Identifier {
    let content = own_text(n);
    match n.attribute("schemeID").or_else(|| n.attribute("listID")) {
        Some(s) => Identifier::schemed(content, s),
        None => Identifier::new(content),
    }
}

/// What a tax on a line, an allowance or a charge is read for.
const TRADE_TAX: &[&str] = &["TypeCode", "CategoryCode", "RateApplicablePercent"];

/// What an allowance or charge is read for: the document's, then a line's,
/// which has no tax of its own.
const ALLOWANCE_CHARGE: &[&str] = &[
    "ChargeIndicator",
    "ActualAmount",
    "BasisAmount",
    "CalculationPercent",
    "Reason",
    "ReasonCode",
    "CategoryTradeTax",
];
const LINE_ALLOWANCE_CHARGE: &[&str] = &[
    "ChargeIndicator",
    "ActualAmount",
    "BasisAmount",
    "CalculationPercent",
    "Reason",
    "ReasonCode",
];

/// What an allowance on the gross price is read for.
const PRICE_ALLOWANCE: &[&str] = &["ChargeIndicator", "ActualAmount"];

impl Reader {
    /// A reader that adds to what is said of the document already.
    pub(crate) fn new(entries: Collector) -> Self {
        Self {
            entries,
            ..Self::default()
        }
    }

    /// Note a value the model cannot hold.
    fn malformed(
        &mut self,
        path: String,
        term: Term<'_>,
        message: impl Into<String>,
        value: String,
    ) {
        self.entries.push(
            Entry::new(Kind::Malformed, path, message)
                .term(term.to_string())
                .value(value),
        );
    }

    /// The amounts in `want` after the first, which D16B allows.
    fn further_amounts(&mut self, n: Node<'_, '_>, want: &str, term: Term<'_>) {
        for c in kids(n).filter(|c| name(*c) == want).skip(1) {
            self.entries.push(further(c, term));
        }
    }

    /// A gross or net price after the first: the model holds one of each.
    fn further_price(&mut self, n: Node<'_, '_>, group: &str) {
        let amount = match name(n) {
            "GrossPriceProductTradePrice" => "BT-148",
            _ => "BT-146",
        };
        further_group(
            &mut self.entries,
            n,
            &[
                ("ChargeAmount", Term::new(group, amount)),
                ("BasisQuantity", Term::new(group, "BT-149")),
            ],
        );
        self.further_discounts(n, 0, group);
        self.unmapped.rest(
            n,
            &[
                "ChargeAmount",
                "BasisQuantity",
                "AppliedTradeAllowanceCharge",
            ],
        );
    }

    /// The allowances of the price `n` after `read` of them.
    fn further_discounts(&mut self, n: Node<'_, '_>, read: usize, group: &str) {
        let allowances = kids(n).filter(|c| name(*c) == "AppliedTradeAllowanceCharge");
        for a in allowances.skip(read) {
            self.unmapped.rest(a, PRICE_ALLOWANCE);
            further_group(
                &mut self.entries,
                a,
                &[("ActualAmount", Term::new(group, "BT-147"))],
            );
        }
    }

    /// The identifier of a document reference that has nothing else to give.
    fn reference(&mut self, n: Node<'_, '_>) -> Option<DocumentReference> {
        self.unmapped.rest(n, &["IssuerAssignedID"]);
        text(n, "IssuerAssignedID").map(DocumentReference::new)
    }

    /// BT-84 or BT-91: `ram:IBANID`, or `ram:ProprietaryID` for want of one.
    fn account(&mut self, n: Node<'_, '_>) -> Option<String> {
        let iban = text(n, "IBANID");
        if iban.is_some()
            && let Some(unread) = kid(n, "ProprietaryID")
        {
            self.unmapped.element(unread);
        }
        iban.or_else(|| text(n, "ProprietaryID"))
    }

    /// Everything the reader has to say: its own entries in document order, then
    /// each unmapped path once, sorted.
    pub(crate) fn finish(self) -> Collector {
        let mut out = self.entries;
        out.extend(self.unmapped.into_entries());
        out
    }

    /// An amount in `want`, recording one the model cannot hold: not an
    /// amount, more than two decimals, or in another currency than BT-5.
    fn amount(&mut self, n: Node<'_, '_>, want: &str, term: Term<'_>) -> Option<InvoiceAmount> {
        self.further_amounts(n, want, term);
        let raw = text(n, want)?;
        let path = format!("{}/{want}", name(n));
        if let Some(e) = kid(n, want)
            && !self.in_document_currency(e, &path, term)
        {
            return None;
        }
        match InvoiceAmount::parse(&raw) {
            Ok(a) => Some(a),
            Err(e) => {
                self.entries.push(
                    Entry::new(Kind::Malformed, path, e.to_string())
                        .term(term.to_string())
                        .value(raw),
                );
                None
            }
        }
    }

    /// Whether the amount element `e` is in BT-5. A blank or absent
    /// `@currencyID` means BT-5; another currency is recorded and the amount
    /// left out — reading it as BT-5 would change its value (`BR-CL-03`'s
    /// premise that one document has one currency).
    fn in_document_currency(&mut self, e: Node<'_, '_>, path: &str, term: Term<'_>) -> bool {
        let Some(ccy) = e
            .attribute("currencyID")
            .map(str::trim)
            .filter(|c| !c.is_empty())
        else {
            return true;
        };
        // `BR-CL-03`: the code itself must be ISO 4217, whatever BT-5 is.
        if !en16931::codes::contains(en16931::codes::generated::CURRENCY_CODES, ccy) {
            self.entries.push(
                Entry::new(
                    Kind::Malformed,
                    path.to_owned(),
                    format!("{ccy} is not an ISO 4217 currency code; the amount is not read"),
                )
                .term(term.to_string())
                .value(ccy.to_owned())
                .hint("BR-CL-03: currencyID MUST be coded using ISO code list 4217 alpha-3"),
            );
            return false;
        }
        match self.currency.as_deref() {
            Some(doc) if doc != ccy => {
                self.entries.push(
                    Entry::new(
                        Kind::Malformed,
                        path.to_owned(),
                        format!(
                            "an amount in {ccy}, not in the invoice currency (BT-5 = {}); not read",
                            crate::xml::cut(doc)
                        ),
                    )
                    .term(term.to_string())
                    .value(ccy.to_owned()),
                );
                false
            }
            _ => true,
        }
    }

    /// A unit price in `want`: a number, in BT-5.
    fn unit_price(
        &mut self,
        n: Node<'_, '_>,
        want: &str,
        term: Term<'_>,
    ) -> Option<en16931::UnitPriceAmount> {
        self.further_amounts(n, want, term);
        if let Some(e) = kid(n, want)
            && !self.in_document_currency(e, &format!("{}/{want}", name(n)), term)
        {
            return None;
        }
        self.decimal(n, want, term)
            .map(en16931::UnitPriceAmount::new)
    }

    /// A number in `want`, recording text that is not one.
    fn decimal(
        &mut self,
        n: Node<'_, '_>,
        want: &str,
        term: Term<'_>,
    ) -> Option<rust_decimal::Decimal> {
        let raw = text(n, want)?;
        match crate::xml::xs_decimal(&raw) {
            Ok(d) => Some(d),
            Err(e) => {
                self.entries.push(
                    Entry::new(Kind::Malformed, format!("{}/{want}", name(n)), e)
                        .term(term.to_string())
                        .value(raw),
                );
                None
            }
        }
    }

    /// A percentage in `want` (`19` is 19 %), recording text that is not one.
    fn percent(&mut self, n: Node<'_, '_>, want: &str, term: Term<'_>) -> Option<Percentage> {
        // As written, digits included, as the UBL reader reads it.
        self.decimal(n, want, term).map(Percentage::new)
    }

    /// Record that `term`, which the model requires, is not in the group `at`.
    fn missing(&mut self, at: Node<'_, '_>, term: Term<'_>, what: &str) {
        self.missing_at(crate::xml::path_of(at), term, what);
    }

    /// A `ram:*TradeTax` whose type code is stated and is not VAT: EN 16931
    /// carries VAT only (CEN binds `BR-47` to `upper-case(ram:TypeCode) =
    /// 'VAT'`), so it is said; the category is still read, as the code-list
    /// rules read it.
    fn say_non_vat(&mut self, n: Node<'_, '_>, category: Term<'_>) {
        if let Some(t) = text(n, "TypeCode")
            && !t.eq_ignore_ascii_case("VAT")
        {
            self.entries.push(
                Entry::new(
                    Kind::Unmapped,
                    format!("{}/TypeCode", name(n)),
                    "a tax whose type code is not VAT; EN 16931 carries VAT only, and the category \
                     is read as a VAT category",
                )
                .term(category.to_string())
                .value(t),
            );
        }
    }

    /// BG-22's four required amounts, when the whole group is absent at `path`.
    fn missing_totals(&mut self, path: &str) {
        for (term, what) in [
            (
                Term::new("BG-22", "BT-106"),
                "the sum of invoice line net amounts",
            ),
            (
                Term::new("BG-22", "BT-109"),
                "the invoice total amount without VAT",
            ),
            (
                Term::new("BG-22", "BT-112"),
                "the invoice total amount with VAT",
            ),
            (Term::new("BG-22", "BT-115"), "the amount due for payment"),
        ] {
            self.missing_at(path.to_owned(), term, what);
        }
    }

    /// [`Self::missing`] at a path, for a group that is itself absent.
    fn missing_at(&mut self, path: String, term: Term<'_>, what: &str) {
        let Some(why) = crate::required::requirement(self.bt24.as_deref(), &term.to_string())
        else {
            return;
        };
        self.entries.push(
            Entry::new(
                Kind::Missing,
                path,
                format!("{what} is absent; {why}, and the model holds a placeholder"),
            )
            .term(term.to_string()),
        );
    }

    /// A required amount: absent or empty is [`Kind::Missing`], unreadable
    /// [`Kind::Malformed`]; either way the placeholder is zero.
    fn required_amount(
        &mut self,
        n: Node<'_, '_>,
        want: &str,
        term: Term<'_>,
        what: &str,
    ) -> InvoiceAmount {
        if text(n, want).is_none() {
            self.missing(n, term, what);
        }
        self.amount(n, want, term).unwrap_or_default()
    }

    /// A required code: absent or empty is [`Kind::Missing`].
    fn required_code(&mut self, n: Node<'_, '_>, want: &str, term: Term<'_>, what: &str) -> Code {
        code(n, want).unwrap_or_else(|| {
            self.missing(n, term, what);
            Code::new("")
        })
    }

    /// A VAT category code and rate from a `ram:*TradeTax`, under the terms
    /// the caller's group gives them (BT-151/152 on a line, BT-95/96 on an
    /// allowance, BT-102/103 on a charge).
    fn trade_tax(&mut self, n: Node<'_, '_>, category: Term<'_>, rate: Term<'_>) -> LineVat {
        self.unmapped.rest(n, TRADE_TAX);
        self.say_non_vat(n, category);
        LineVat {
            category: self.required_code(n, "CategoryCode", category, "the VAT category code"),
            rate: self.percent(n, "RateApplicablePercent", rate),
        }
    }

    /// [`Self::trade_tax`] from the child `want` of `n`, which the model
    /// requires: absent, the category is [`Kind::Missing`].
    fn required_trade_tax(
        &mut self,
        n: Node<'_, '_>,
        want: &str,
        category: Term<'_>,
        rate: Term<'_>,
    ) -> LineVat {
        if let Some(t) = kid(n, want) {
            self.trade_tax(t, category, rate)
        } else {
            self.missing(n, category, "the VAT category code");
            LineVat::default()
        }
    }

    /// `<ram:Foo><udt:DateTimeString format="102">20260115</udt:DateTimeString></ram:Foo>`
    ///
    /// `ram:TaxPointDate` (BT-7) carries a `udt:DateString` instead. Either
    /// child is read on any wrapper; a format other than `102` is reported, not
    /// guessed at.
    fn date(&mut self, n: Node<'_, '_>, want: &str, term: Term<'_>) -> Option<Date> {
        let wrapper = kid(n, want)?;
        let s = kid(wrapper, "DateTimeString").or_else(|| kid(wrapper, "DateString"));
        self.unmapped.rest(wrapper, s.map(|s| name(s)).as_slice());
        let s = s?;
        let path = format!("{}/{want}/{}", name(n), name(s));
        let raw = own_text(s);
        // D16B types BT-7 `udt:DateType` (`udt:DateString`) and every other
        // date `udt:DateTimeString`. The other spelling is read and reported.
        let expected = if want == "TaxPointDate" {
            "DateString"
        } else {
            "DateTimeString"
        };
        if name(s) != expected {
            self.entries.push(
                Entry::new(
                    Kind::Schema,
                    path.clone(),
                    format!(
                        "the D16B schema has a {expected} here; this spelling is read and \
                         reported"
                    ),
                )
                .term(term.to_string())
                .value(raw.clone()),
            );
        }
        match s.attribute("format") {
            Some(super::write::DATE_FORMAT) | None => {}
            Some(other) => {
                self.malformed(
                    path,
                    term,
                    format!("format {other:?}; only 102 (CCYYMMDD) is permitted"),
                    raw,
                );
                return None;
            }
        }
        if raw.len() != 8 || !raw.bytes().all(|b| b.is_ascii_digit()) {
            self.malformed(path, term, "not CCYYMMDD", raw);
            return None;
        }
        let f = format!("{}-{}-{}", &raw[0..4], &raw[4..6], &raw[6..8]);
        match Date::parse(&f) {
            Ok(d) => Some(d),
            Err(e) => {
                self.malformed(path, term, e.to_string(), raw);
                None
            }
        }
    }

    /// Read the document element.
    pub(crate) fn read(&mut self, root: Node<'_, '_>) -> Invoice {
        let mut inv = Invoice::default();
        self.bt24 = kid(root, "ExchangedDocumentContext")
            .and_then(|c| kid(c, "GuidelineSpecifiedDocumentContextParameter"))
            .and_then(|g| text(g, "ID"));
        if let Some(p) = en16931::profiles::classify(self.bt24.as_deref()).profile() {
            self.kosit = p.artefacts.contains(&en16931::profiles::KOSIT_CONFIG);
            self.extended = p.id == en16931::profiles::ZUGFERD_EXTENDED.id;
        }
        self.currency = kid(root, "SupplyChainTradeTransaction")
            .and_then(|t| kid(t, "ApplicableHeaderTradeSettlement"))
            .and_then(|s| text(s, "InvoiceCurrencyCode"));
        for c in kids(root) {
            match name(c) {
                "ExchangedDocumentContext" => self.context(&mut inv, c),
                "ExchangedDocument" => self.document(&mut inv, c),
                "SupplyChainTradeTransaction" => self.transaction(&mut inv, c),
                _ => self.unmapped.element(c),
            }
        }
        if kid(root, "SupplyChainTradeTransaction").is_none() {
            self.missing_totals(&format!(
                "{}/SupplyChainTradeTransaction/ApplicableHeaderTradeSettlement/\
                 SpecifiedTradeSettlementHeaderMonetarySummation",
                crate::xml::path_of(root)
            ));
        }
        // The kind comes from BT-3 against the whole UNTDID 1001 credit-note
        // list (`381`, `396`, `532`, `83`, …). `81` is on both lists and is
        // read as a credit note, as `PEPPOL-EN16931-P0101` expects.
        if inv
            .type_code
            .as_ref()
            .is_some_and(|c| c.is_in(en16931::codes::generated::CREDIT_NOTE_TYPE_CODES))
        {
            inv.kind = DocumentKind::CreditNote;
        }
        inv
    }

    fn context(&mut self, inv: &mut Invoice, n: Node<'_, '_>) {
        for c in kids(n) {
            match name(c) {
                "BusinessProcessSpecifiedDocumentContextParameter" => {
                    self.unmapped.rest(c, &["ID"]);
                    inv.business_process = text(c, "ID");
                }
                "GuidelineSpecifiedDocumentContextParameter" => {
                    self.unmapped.rest(c, &["ID"]);
                    inv.specification_id = text(c, "ID");
                }
                _ => self.unmapped.element(c),
            }
        }
    }

    fn document(&mut self, inv: &mut Invoice, n: Node<'_, '_>) {
        for c in kids(n) {
            match name(c) {
                "ID" => inv.number = non_empty(own_text(c)),
                "TypeCode" => inv.type_code = Some(Code::new(own_text(c))),
                "IssueDateTime" => {
                    inv.issue_date = self.date(n, "IssueDateTime", Term::new("", "BT-2"));
                }
                "IncludedNote" => {
                    self.unmapped.rest(c, &["Content", "SubjectCode"]);
                    inv.notes.push(InvoiceNote {
                        subject_code: code(c, "SubjectCode"),
                        note: text(c, "Content"),
                    });
                }
                _ => self.unmapped.element(c),
            }
        }
    }

    fn transaction(&mut self, inv: &mut Invoice, n: Node<'_, '_>) {
        for c in kids(n) {
            match name(c) {
                "IncludedSupplyChainTradeLineItem" => self.line_item(inv, c),
                "ApplicableHeaderTradeAgreement" => self.agreement(inv, c),
                "ApplicableHeaderTradeDelivery" => self.delivery(inv, c),
                "ApplicableHeaderTradeSettlement" => self.settlement(inv, c),
                _ => self.unmapped.element(c),
            }
        }
        // No settlement at all: BG-22's required amounts are not there either.
        if kid(n, "ApplicableHeaderTradeSettlement").is_none() {
            self.missing_totals(&format!(
                "{}/ApplicableHeaderTradeSettlement/SpecifiedTradeSettlementHeaderMonetarySummation",
                crate::xml::path_of(n)
            ));
        }
    }

    // ---- agreement ------------------------------------------------------

    fn agreement(&mut self, inv: &mut Invoice, n: Node<'_, '_>) {
        for c in kids(n) {
            match name(c) {
                "BuyerReference" => inv.buyer_reference = non_empty(own_text(c)),
                "SellerTradeParty" => inv.seller = self.party(c, true),
                "BuyerTradeParty" => inv.buyer = self.party(c, false),
                "SellerTaxRepresentativeTradeParty" => {
                    self.unmapped.rest(
                        c,
                        &["Name", "SpecifiedTaxRegistration", "PostalTradeAddress"],
                    );
                    inv.tax_representative = Some(TaxRepresentative {
                        name: text(c, "Name"),
                        vat_identifier: self.vat_registration(c),
                        address: kid(c, "PostalTradeAddress")
                            .map(|a| self.address(a))
                            .unwrap_or_default(),
                    });
                }
                "SellerOrderReferencedDocument" => {
                    inv.sales_order_reference = self.reference(c);
                }
                "BuyerOrderReferencedDocument" => {
                    inv.purchase_order_reference = self.reference(c);
                }
                "ContractReferencedDocument" => {
                    inv.contract_reference = self.reference(c);
                }
                "AdditionalReferencedDocument" => self.additional_document(inv, c),
                "SpecifiedProcuringProject" => {
                    self.unmapped.rest(c, &["ID", "Name"]);
                    // D16B requires a name and no term holds it; BT-11 again or
                    // the customary filler says nothing.
                    if let Some(n) = kid(c, "Name").filter(|n| {
                        let name = own_text(*n);
                        Some(&name) != text(c, "ID").as_ref()
                            && !name.eq_ignore_ascii_case("Project reference")
                    }) {
                        self.unmapped.element(n);
                    }
                    inv.project_reference = text(c, "ID").map(DocumentReference::new);
                }
                _ => self.unmapped.element(c),
            }
        }
    }

    /// `ram:AdditionalReferencedDocument` carries three different terms, told
    /// apart by `ram:TypeCode`: 50 is BT-17, 130 is BT-18, 916 is BG-24.
    fn additional_document(&mut self, inv: &mut Invoice, n: Node<'_, '_>) {
        let id = text(n, "IssuerAssignedID").unwrap_or_default();
        match text(n, "TypeCode").as_deref() {
            Some("50" | "130" | "916") => {}
            // The code is what tells BT-17, BT-18 and BG-24 apart; without a
            // known one, reading it as a supporting document is a guess. CEN's
            // artefact has no rule against it, so the document stays valid.
            other => {
                let mut e = Entry::new(
                    Kind::Unmapped,
                    "ApplicableHeaderTradeAgreement/AdditionalReferencedDocument",
                    format!(
                        "a document reference {}, where the CII binding defines 50 (BT-17), 130 \
                         (BT-18) and 916 (BG-24); which it is cannot be told; not read",
                        crate::xml::of_type(other)
                    ),
                )
                .term(format!("BG-24[{}]", inv.attachments.len()));
                e.value = non_empty(id);
                self.entries.push(e);
                return;
            }
        }
        if id.is_empty() {
            let term = match text(n, "TypeCode").as_deref() {
                Some("50") => "BT-17".to_owned(),
                Some("130") => "BT-18".to_owned(),
                _ => format!("BG-24[{}]/BT-122", inv.attachments.len()),
            };
            self.missing(
                n,
                Term::new("", &term),
                "the referenced document's identifier",
            );
        }
        let read: &[&str] = match text(n, "TypeCode").as_deref() {
            Some("50") => &["IssuerAssignedID", "TypeCode"],
            Some("130") => &["IssuerAssignedID", "TypeCode", "ReferenceTypeCode"],
            _ => &[
                "IssuerAssignedID",
                "URIID",
                "TypeCode",
                "Name",
                "AttachmentBinaryObject",
            ],
        };
        self.unmapped.rest(n, read);
        match text(n, "TypeCode").as_deref() {
            Some("50") if inv.tender_reference.is_some() => {
                further_group(
                    &mut self.entries,
                    n,
                    &[("IssuerAssignedID", Term::new("", "BT-17"))],
                );
            }
            Some("50") => inv.tender_reference = Some(DocumentReference::new(id)),
            Some("130") if inv.object_identifier.is_some() => {
                further_group(
                    &mut self.entries,
                    n,
                    &[("IssuerAssignedID", Term::new("", "BT-18"))],
                );
            }
            Some("130") => {
                let mut i = Identifier::new(id);
                if let Some(s) = text(n, "ReferenceTypeCode") {
                    i = Identifier::schemed(i.content().to_owned(), s);
                }
                inv.object_identifier = Some(i);
            }
            _ => {
                let term = format!("BG-24[{}]/BT-125", inv.attachments.len());
                let attachment = kid(n, "AttachmentBinaryObject").and_then(|b| {
                    let bytes = match crate::xml::decode_base64(&own_text(b)) {
                        Ok(bytes) => bytes,
                        Err(e) => {
                            self.entries.push(
                                Entry::new(
                                    Kind::Malformed,
                                    "AdditionalReferencedDocument/AttachmentBinaryObject",
                                    e,
                                )
                                .term(term.clone()),
                            );
                            return None;
                        }
                    };
                    match en16931::Attachment::new(
                        bytes,
                        b.attribute("mimeCode").unwrap_or_default(),
                        b.attribute("filename").unwrap_or_default(),
                    ) {
                        Ok(a) => Some(a),
                        Err(e) => {
                            self.entries.push(
                                Entry::new(
                                    Kind::Malformed,
                                    "AdditionalReferencedDocument/AttachmentBinaryObject",
                                    e.to_string(),
                                )
                                .term(term.clone()),
                            );
                            None
                        }
                    }
                });
                inv.attachments.push(SupportingDocument {
                    reference: DocumentReference::new(id),
                    description: text(n, "Name"),
                    uri: text(n, "URIID"),
                    attachment,
                });
            }
        }
    }

    /// BT-41 and BT-56 are the person or the department (`CII-SR-465`, `-466`,
    /// warnings at CEN that KoSIT raises); `EXTENDED` allows both.
    fn one_contact_name(&mut self, c: Node<'_, '_>, seller: bool) {
        let (Some(_), Some(department)) = (kid(c, "PersonName"), kid(c, "DepartmentName")) else {
            return;
        };
        if self.extended {
            self.unmapped.element(department);
            return;
        }
        let (term, rule) = if seller {
            ("BT-41", "CII-SR-465")
        } else {
            ("BT-56", "CII-SR-466")
        };
        self.entries.push(
            Entry::new(
                Kind::Repeated,
                crate::xml::path_of(department),
                "a contact name beside ram:PersonName, which is read; this one is not",
            )
            .term(term)
            .value(own_text(department))
            .rule(rule),
        );
    }

    fn party(&mut self, n: Node<'_, '_>, seller: bool) -> Party {
        let mut p = Party::default();
        for c in kids(n) {
            match name(c) {
                // BT-29 from both `ram:GlobalID` and `ram:ID`.
                "ID" | "GlobalID" => p.identifiers.push(identifier(c)),
                "Name" => p.name = non_empty(own_text(c)),
                "Description" if seller => keep(
                    &mut self.entries,
                    &mut p.additional_legal_information,
                    Some(c),
                    Term::new("", "BT-33"),
                    crate::xml::text,
                ),
                "SpecifiedLegalOrganization" => {
                    self.unmapped.rest(c, &["ID", "TradingBusinessName"]);
                    p.legal_registration = kid(c, "ID").map(identifier);
                    p.trading_name = text(c, "TradingBusinessName");
                }
                "DefinedTradeContact" => {
                    self.unmapped.rest(
                        c,
                        &[
                            "PersonName",
                            "DepartmentName",
                            "TelephoneUniversalCommunication",
                            "EmailURIUniversalCommunication",
                        ],
                    );
                    self.one_contact_name(c, seller);
                    let phone = kid(c, "TelephoneUniversalCommunication");
                    if let Some(t) = phone {
                        self.unmapped.rest(t, &["CompleteNumber"]);
                    }
                    let email = kid(c, "EmailURIUniversalCommunication");
                    if let Some(e) = email {
                        self.unmapped.rest(e, &["URIID"]);
                    }
                    p.contact = Contact {
                        name: text(c, "PersonName").or_else(|| text(c, "DepartmentName")),
                        phone: phone.and_then(|t| text(t, "CompleteNumber")),
                        email: email.and_then(|e| text(e, "URIID")),
                    };
                }
                "PostalTradeAddress" => p.address = self.address(c),
                "URIUniversalCommunication" => {
                    self.unmapped.rest(c, &["URIID"]);
                    p.electronic_address = kid(c, "URIID").map(identifier);
                }
                "SpecifiedTaxRegistration" => {
                    self.unmapped.rest(c, &["ID"]);
                    let Some(id) = kid(c, "ID") else { continue };
                    // `VA` is BT-31/BT-48; anything else is BT-32, the seller's.
                    let (slot, term) = if id.attribute("schemeID") == Some("VA") {
                        let term = if seller { "BT-31" } else { "BT-48" };
                        (&mut p.vat_identifier, term)
                    } else if seller {
                        (&mut p.tax_registration, "BT-32")
                    } else {
                        (self.entries).push(crate::xml::sellers_only(
                            c,
                            "BT-32",
                            non_empty(own_text(id)),
                        ));
                        continue;
                    };
                    keep(
                        &mut self.entries,
                        slot,
                        Some(id),
                        Term::new("", term),
                        crate::xml::text,
                    );
                }
                _ => self.unmapped.element(c),
            }
        }
        p
    }

    /// BT-63. BG-11 has no other registration.
    fn vat_registration(&mut self, n: Node<'_, '_>) -> Option<String> {
        let mut vat = None;
        for c in kids(n).filter(|c| name(*c) == "SpecifiedTaxRegistration") {
            self.unmapped.rest(c, &["ID"]);
            if let Some(id) = kid(c, "ID") {
                if vat.is_none() && id.attribute("schemeID") == Some("VA") {
                    vat = non_empty(own_text(id));
                } else {
                    self.unmapped.element(id);
                }
            }
        }
        vat
    }

    fn address(&mut self, n: Node<'_, '_>) -> PostalAddress {
        let mut a = PostalAddress::default();
        for c in kids(n) {
            match name(c) {
                "PostcodeCode" => a.post_code = non_empty(own_text(c)),
                "LineOne" => a.line1 = non_empty(own_text(c)),
                "LineTwo" => a.line2 = non_empty(own_text(c)),
                "LineThree" => a.line3 = non_empty(own_text(c)),
                "CityName" => a.city = non_empty(own_text(c)),
                "CountryID" => a.country = Some(Code::new(own_text(c))),
                "CountrySubDivisionName" if a.subdivision.is_none() => {
                    a.subdivision = non_empty(own_text(c));
                }
                _ => self.unmapped.element(c),
            }
        }
        a
    }

    /// The identifier of a party that has one term for it: its first
    /// `ram:GlobalID`, else its first `ram:ID`. Any other is reported.
    fn party_id(&mut self, party: Node<'_, '_>, term: &str) -> Option<Identifier> {
        let mut ids: Vec<_> = kids(party)
            .filter(|c| matches!(name(*c), "ID" | "GlobalID"))
            .collect();
        ids.sort_by_key(|c| name(*c) == "ID");
        for further in ids.iter().skip(1) {
            self.entries.push(
                Entry::new(
                    Kind::Unmapped,
                    crate::xml::path_of(*further),
                    "a further identifier; the first is read, a ram:GlobalID before a ram:ID",
                )
                .term(term)
                .value(own_text(*further)),
            );
        }
        ids.first().copied().map(identifier)
    }

    // ---- delivery -------------------------------------------------------

    fn delivery(&mut self, inv: &mut Invoice, n: Node<'_, '_>) {
        let mut d = Delivery::default();
        let mut any = false;
        for c in kids(n) {
            match name(c) {
                "ShipToTradeParty" => {
                    d.location = self.party_id(c, "BT-71");
                    any |= d.location.is_some();
                    for g in kids(c) {
                        match name(g) {
                            "ID" | "GlobalID" => {}
                            "Name" => {
                                d.party_name = non_empty(own_text(g));
                                any = true;
                            }
                            "PostalTradeAddress" => {
                                d.address = Some(self.address(g));
                                any = true;
                            }
                            _ => self.unmapped.element(g),
                        }
                    }
                }
                "ActualDeliverySupplyChainEvent" => {
                    self.unmapped.rest(c, &["OccurrenceDateTime"]);
                    d.date = self.date(c, "OccurrenceDateTime", Term::new("BG-13", "BT-72"));
                    any |= d.date.is_some();
                }
                "DespatchAdviceReferencedDocument" => {
                    inv.despatch_advice_reference = self.reference(c);
                }
                "ReceivingAdviceReferencedDocument" => {
                    inv.receiving_advice_reference = self.reference(c);
                }
                _ => self.unmapped.element(c),
            }
        }
        if any {
            inv.delivery = Some(d);
        }
    }

    // ---- settlement -----------------------------------------------------

    #[allow(clippy::too_many_lines)]
    fn settlement(&mut self, inv: &mut Invoice, n: Node<'_, '_>) {
        let mut payment = PaymentInstructions::default();
        let mut have_payment = false;
        // BT-8 is read from its first occurrence: the rest are required to
        // agree with it (CII-SR-462), and one that does not is reported.
        let mut bt8_first: Option<String> = None;
        let mut creditor_id = None;
        let mut mandate = None;
        let mut have_totals = false;
        for c in kids(n) {
            match name(c) {
                "CreditorReferenceID" => creditor_id = non_empty(own_text(c)),
                "PaymentReference" => {
                    payment.remittance_information = non_empty(own_text(c));
                    have_payment = true;
                }
                "TaxCurrencyCode" => inv.vat_accounting_currency = Some(Code::new(own_text(c))),
                "InvoiceCurrencyCode" => inv.currency = Some(Code::new(own_text(c))),
                "PayeeTradeParty" => {
                    self.unmapped
                        .rest(c, &["ID", "GlobalID", "Name", "SpecifiedLegalOrganization"]);
                    let organisation = kid(c, "SpecifiedLegalOrganization");
                    if let Some(o) = organisation {
                        self.unmapped.rest(o, &["ID"]);
                    }
                    let payee = Payee {
                        name: text(c, "Name"),
                        identifier: self.party_id(c, "BT-60"),
                        legal_registration: organisation.and_then(|o| kid(o, "ID")).map(identifier),
                    };
                    let number =
                        |i: &Option<Identifier>| i.as_ref().map(|i| i.content().to_owned());
                    if payee.legal_registration.is_some()
                        && number(&payee.legal_registration)
                            == number(&inv.seller.legal_registration)
                    {
                        self.syntax_rule(c, "BG-10", "BR-17", "the payee is the seller");
                    }
                    inv.payee = Some(payee);
                }
                "SpecifiedTradeSettlementPaymentMeans" => {
                    self.payment_means(&mut payment, c);
                    have_payment = true;
                }
                "ApplicableTradeTax" => {
                    self.unmapped.rest(
                        c,
                        &[
                            "CalculatedAmount",
                            "TypeCode",
                            "ExemptionReason",
                            "BasisAmount",
                            "CategoryCode",
                            "ExemptionReasonCode",
                            "TaxPointDate",
                            "DueDateTypeCode",
                            "RateApplicablePercent",
                        ],
                    );
                    // BT-7/BT-8 repeat per entry; the first wins.
                    if inv.vat_point_date.is_none() {
                        inv.vat_point_date = self.date(c, "TaxPointDate", Term::new("", "BT-7"));
                    }
                    // A repetition that differs (CII-SR-462) is reported.
                    if let Some(raw) = text(c, "DueDateTypeCode") {
                        match &bt8_first {
                            None => {
                                inv.vat_point_date_code = self.vat_point_date_code(&raw);
                                bt8_first = Some(raw);
                            }
                            Some(first) if *first != raw => self.entries.push(
                                Entry::new(
                                    Kind::Duplicate,
                                    "ApplicableHeaderTradeSettlement/ApplicableTradeTax/DueDateTypeCode",
                                    format!(
                                        "a second, different VAT point date code; the first ({first}) is read"
                                    ),
                                )
                                .term("BT-8")
                                .value(raw)
                                .rule("CII-SR-462"),
                            ),
                            Some(_) => {}
                        }
                    }
                    let g = format!("BG-23[{}]", inv.vat_breakdown.len());
                    inv.vat_breakdown.push(VatBreakdown {
                        taxable_amount: self.required_amount(
                            c,
                            "BasisAmount",
                            Term::new(&g, "BT-116"),
                            "the VAT category taxable amount",
                        ),
                        tax_amount: self.required_amount(
                            c,
                            "CalculatedAmount",
                            Term::new(&g, "BT-117"),
                            "the VAT category tax amount",
                        ),
                        category: {
                            self.say_non_vat(c, Term::new(&g, "BT-118"));
                            self.required_code(
                                c,
                                "CategoryCode",
                                Term::new(&g, "BT-118"),
                                "the VAT category code",
                            )
                        },
                        rate: self.percent(c, "RateApplicablePercent", Term::new(&g, "BT-119")),
                        exemption_reason: text(c, "ExemptionReason"),
                        exemption_reason_code: code(c, "ExemptionReasonCode"),
                    });
                }
                "BillingSpecifiedPeriod" => {
                    inv.invoicing_period = Some(self.period(c, "BG-14", ["BT-73", "BT-74"]));
                }
                "SpecifiedTradeAllowanceCharge" => {
                    self.unmapped.rest(c, ALLOWANCE_CHARGE);
                    let as_allowance = format!("BG-20[{}]", inv.allowances.len());
                    let is_charge = self.is_charge(
                        c,
                        "SpecifiedTradeAllowanceCharge",
                        Term::new("", &as_allowance),
                    );
                    let (g, [amount, base, pct, cat]) = if is_charge {
                        (
                            format!("BG-21[{}]", inv.charges.len()),
                            ["BT-99", "BT-100", "BT-101", "BT-102"],
                        )
                    } else {
                        (
                            format!("BG-20[{}]", inv.allowances.len()),
                            ["BT-92", "BT-93", "BT-94", "BT-95"],
                        )
                    };
                    let rate = if is_charge { "BT-103" } else { "BT-96" };
                    let vat = self.required_trade_tax(
                        c,
                        "CategoryTradeTax",
                        Term::new(&g, cat),
                        Term::new(&g, rate),
                    );
                    let a = DocumentAllowanceCharge {
                        amount: self.required_amount(
                            c,
                            "ActualAmount",
                            Term::new(&g, amount),
                            if is_charge {
                                "the charge amount"
                            } else {
                                "the allowance amount"
                            },
                        ),
                        base_amount: self.amount(c, "BasisAmount", Term::new(&g, base)),
                        percentage: self.percent(c, "CalculationPercent", Term::new(&g, pct)),
                        vat,
                        reason: text(c, "Reason"),
                        reason_code: code(c, "ReasonCode"),
                    };
                    if is_charge {
                        inv.charges.push(a);
                    } else {
                        inv.allowances.push(a);
                    }
                }
                // ZUGFeRD / Factur-X EXTENDED's freight and packing charge, a
                // document-level charge (FeRD's BR-FXEXT-CO-12 counts it in
                // BT-108). Mapped only under an extension (`#conformant#` in
                // BT-24, EN 16931 §4.3).
                "SpecifiedLogisticsServiceCharge"
                    if inv.specification_id.as_deref().is_some_and(|s| {
                        s.contains("#conformant#") || s.contains(":conformant:")
                    }) =>
                {
                    self.unmapped
                        .rest(c, &["Description", "AppliedAmount", "AppliedTradeTax"]);
                    let g = format!("BG-21[{}]", inv.charges.len());
                    let vat = self.required_trade_tax(
                        c,
                        "AppliedTradeTax",
                        Term::new(&g, "BT-102"),
                        Term::new(&g, "BT-103"),
                    );
                    for d in kids(c).filter(|d| name(*d) == "Description").skip(1) {
                        self.entries.push(further(d, Term::new(&g, "BT-104")));
                    }
                    for t in kids(c).filter(|t| name(*t) == "AppliedTradeTax").skip(1) {
                        self.unmapped.rest(t, TRADE_TAX);
                        further_group(
                            &mut self.entries,
                            t,
                            &[
                                ("CategoryCode", Term::new(&g, "BT-102")),
                                ("RateApplicablePercent", Term::new(&g, "BT-103")),
                            ],
                        );
                    }
                    inv.charges.push(DocumentAllowanceCharge {
                        amount: self.required_amount(
                            c,
                            "AppliedAmount",
                            Term::new(&g, "BT-99"),
                            "the charge amount",
                        ),
                        base_amount: None,
                        percentage: None,
                        vat,
                        reason: text(c, "Description"),
                        reason_code: None,
                    });
                }
                // Under the core: CII-SR-396 says it should not be present and
                // BR-CO-12 does not count it. Not mapped.
                "SpecifiedLogisticsServiceCharge" => {
                    let mut e = Entry::new(
                        Kind::Unmapped,
                        "ApplicableHeaderTradeSettlement/SpecifiedLogisticsServiceCharge",
                        "a logistics service charge, which the core does not count",
                    )
                    .rule("CII-SR-396")
                    .hint(
                        "declare the extension in BT-24 (`#conformant#`), or send the charge \
                         as a document-level charge (BG-21)",
                    );
                    e.value = text(c, "AppliedAmount");
                    self.entries.push(e);
                }
                "SpecifiedTradePaymentTerms" => {
                    self.unmapped.rest(
                        c,
                        &["Description", "DueDateDateTime", "DirectDebitMandateID"],
                    );
                    // Not trimmed: `BR-DE-18` requires the Skonto block to
                    // end with a newline.
                    inv.payment_terms = kid(c, "Description").and_then(crate::xml::raw_text);
                    inv.due_date = self.date(c, "DueDateDateTime", Term::new("", "BT-9"));
                    mandate = text(c, "DirectDebitMandateID");
                }
                "SpecifiedTradeSettlementHeaderMonetarySummation" => {
                    have_totals = true;
                    self.totals(inv, c);
                }
                "InvoiceReferencedDocument" => {
                    self.unmapped
                        .rest(c, &["IssuerAssignedID", "FormattedIssueDateTime"]);
                    let g = format!("BG-3[{}]", inv.preceding_invoices.len());
                    if text(c, "IssuerAssignedID").is_none() {
                        self.missing(c, Term::new(&g, "BT-25"), "the preceding invoice reference");
                    }
                    inv.preceding_invoices.push(PrecedingInvoice {
                        reference: text(c, "IssuerAssignedID")
                            .map_or_else(|| DocumentReference::new(""), DocumentReference::new),
                        issue_date: self.date(c, "FormattedIssueDateTime", Term::new(&g, "BT-26")),
                    });
                }
                "ReceivableSpecifiedTradeAccountingAccount" => {
                    self.unmapped.rest(c, &["ID"]);
                    keep(
                        &mut self.entries,
                        &mut inv.accounting_reference,
                        kid(c, "ID"),
                        Term::new("", "BT-19"),
                        crate::xml::text,
                    );
                }
                // BT-179, an amount collected for a third party.
                "SpecifiedFinancialAdjustment" if self.extended => {
                    self.unmapped.rest(c, &["ActualAmount", "Reason"]);
                    let term = format!("BG-DEX-09[{}]", inv.extensions.third_party_payments.len());
                    for r in kids(c).filter(|r| name(*r) == "Reason").skip(1) {
                        self.entries
                            .push(further(r, Term::new(&term, "BT-DEX-003")));
                    }
                    let payment = ThirdPartyPayment {
                        payment_type: None,
                        amount: self.amount(c, "ActualAmount", Term::new(&term, "BT-DEX-002")),
                        description: text(c, "Reason"),
                    };
                    inv.extensions.third_party_payments.push(payment);
                }
                _ => self.unmapped.element(c),
            }
        }
        // BG-22 is required, and its four required amounts with it.
        if !have_totals {
            self.missing_totals(&format!(
                "{}/SpecifiedTradeSettlementHeaderMonetarySummation",
                crate::xml::path_of(n)
            ));
        }
        // The mandate and the creditor identifier arrive from two other
        // aggregates and belong to one BG-19.
        if creditor_id.is_some() || mandate.is_some() {
            let d = payment.direct_debit.get_or_insert_default();
            d.mandate_reference = mandate;
            d.creditor_identifier = creditor_id;
            have_payment = true;
        }
        if payment
            .means_code
            .as_ref()
            .is_some_and(|c| matches!(c.as_str(), "30" | "58"))
            && !payment.credit_transfers.is_empty()
        {
            let means = kids(n).filter(|m| name(*m) == "SpecifiedTradeSettlementPaymentMeans");
            for (i, m) in means.enumerate() {
                let account = kid(m, "PayeePartyCreditorFinancialAccount");
                if account.is_none_or(|a| kid(a, "IBANID").or(kid(a, "ProprietaryID")).is_none()) {
                    self.entries
                        .push(crate::xml::no_account(m, i).rule("CII-SR-470"));
                }
            }
        }
        if have_payment {
            inv.payment = Some(payment);
        }
    }

    /// One `ram:SpecifiedTradeSettlementPaymentMeans` into BG-16. Single terms
    /// keep their first value; a value that differs is a duplicate.
    fn payment_means(&mut self, p: &mut PaymentInstructions, n: Node<'_, '_>) {
        let mut account = None;
        for c in kids(n) {
            match name(c) {
                "TypeCode" => {
                    let code = Code::new(own_text(c));
                    match &p.means_code {
                        None => p.means_code = Some(code),
                        Some(first) if *first != code => self.duplicate(c, "BT-81", "CII-SR-467"),
                        Some(_) => {}
                    }
                }
                "Information" => {
                    let t = non_empty(own_text(c));
                    if p.means_text.is_none() {
                        p.means_text = t;
                    } else if p.means_text != t {
                        self.duplicate(c, "BT-82", "CII-SR-468");
                    }
                }
                "ApplicableTradeSettlementFinancialCard" => {
                    self.unmapped.rest(c, &["ID", "CardholderName"]);
                    p.card = Some(PaymentCard {
                        primary_account_number: text(c, "ID"),
                        holder_name: text(c, "CardholderName"),
                    });
                }
                "PayerPartyDebtorFinancialAccount" => {
                    self.unmapped.rest(c, &["IBANID", "ProprietaryID"]);
                    let debited = self.account(c);
                    p.direct_debit.get_or_insert_default().debited_account = debited;
                }
                "PayeePartyCreditorFinancialAccount" => {
                    self.unmapped
                        .rest(c, &["IBANID", "ProprietaryID", "AccountName"]);
                    let t: &mut CreditTransfer = account.get_or_insert_default();
                    t.account_identifier = self.account(c);
                    t.account_name = text(c, "AccountName");
                }
                // BT-86 is a sibling of its account.
                "PayeeSpecifiedCreditorFinancialInstitution" => {
                    self.unmapped.rest(c, &["BICID"]);
                    if let Some(bic) = text(c, "BICID") {
                        let t: &mut CreditTransfer = account.get_or_insert_default();
                        t.provider_identifier = Some(bic);
                    }
                }
                "PayerSpecifiedDebtorFinancialInstitution"
                    if self.kosit && kid(n, "TypeCode").is_some_and(|t| own_text(t) == "59") =>
                {
                    self.syntax_rule(
                        c,
                        "BG-19",
                        "BR-DE-25-b",
                        "the debtor's bank beside a SEPA direct debit",
                    );
                    self.unmapped.element(c);
                }
                _ => self.unmapped.element(c),
            }
        }
        p.credit_transfers.extend(account);
    }

    /// A value the document gives once already, under a rule that allows one.
    fn duplicate(&mut self, n: Node<'_, '_>, term: &str, rule: &str) {
        self.entries.push(
            Entry::new(
                Kind::Duplicate,
                crate::xml::path_of(n),
                "a further, different value; the first is read",
            )
            .term(term)
            .value(own_text(n))
            .rule(rule),
        );
    }

    /// A CEN or KoSIT syntax rule the document breaks and the model cannot show.
    fn syntax_rule(&mut self, n: Node<'_, '_>, term: &str, rule: &str, what: &str) {
        self.entries.push(
            Entry::new(Kind::Schema, crate::xml::path_of(n), what)
                .term(term)
                .rule(rule),
        );
    }

    fn totals(&mut self, inv: &mut Invoice, n: Node<'_, '_>) {
        let mut t = DocumentTotals::default();
        // Two `ram:TaxTotalAmount` elements may appear, told apart by
        // `@currencyID`: BT-110 and BT-111 (accounting currency).
        let doc_ccy = inv.currency.as_ref().map(Code::as_str);
        let tax_ccy = inv.vat_accounting_currency.as_ref().map(Code::as_str);
        let (mut doc_taken, mut tax_taken) = (false, false);
        for c in kids(n) {
            match name(c) {
                // Required: read once, after the loop, so an absent one is said.
                "LineTotalAmount"
                | "TaxBasisTotalAmount"
                | "GrandTotalAmount"
                | "DuePayableAmount" => {}
                "ChargeTotalAmount" => {
                    t.charge_total =
                        self.amount(n, "ChargeTotalAmount", Term::new("BG-22", "BT-108"));
                }
                "AllowanceTotalAmount" => {
                    t.allowance_total =
                        self.amount(n, "AllowanceTotalAmount", Term::new("BG-22", "BT-107"));
                }
                "TaxTotalAmount" => {
                    let raw = own_text(c);
                    let parsed = InvoiceAmount::parse(&raw).ok();
                    if parsed.is_none() {
                        self.malformed(
                            "SpecifiedTradeSettlementHeaderMonetarySummation/TaxTotalAmount"
                                .to_owned(),
                            Term::new("BG-22", "BT-110"),
                            "not an amount the model can hold (at most two decimals)",
                            raw,
                        );
                    }
                    // Trimmed; a blank `@currencyID` means the document currency.
                    let cur = c
                        .attribute("currencyID")
                        .map(str::trim)
                        .filter(|c| !c.is_empty());
                    let is_doc = cur.is_none() || cur == doc_ccy;
                    // BT-6 == BT-5: one element is both totals (`BR-53`).
                    let is_tax = cur.is_some() && cur == tax_ccy;
                    if !is_doc && !is_tax {
                        // The model has no place for a third currency.
                        self.entries.push(
                            Entry::new(
                                Kind::Malformed,
                                "SpecifiedTradeSettlementHeaderMonetarySummation/TaxTotalAmount",
                                format!(
                                    "a tax total in {}, which is neither the invoice currency \
                                     (BT-5{}) nor the VAT accounting currency (BT-6{}); not read",
                                    cur.unwrap_or_default(),
                                    doc_ccy.map(|c| format!(" = {c}")).unwrap_or_default(),
                                    tax_ccy.map(|c| format!(" = {c}")).unwrap_or_default(),
                                ),
                            )
                            .term("BG-22/BT-110")
                            .value(cur.unwrap_or_default()),
                        );
                    } else if (!is_doc || doc_taken) && (!is_tax || tax_taken) {
                        let (term, rule) = crate::xml::further_tax_total(is_doc);
                        self.duplicate(c, term, rule);
                    } else {
                        if is_doc && !doc_taken {
                            doc_taken = true;
                            t.vat_total = parsed;
                        }
                        if is_tax && !tax_taken {
                            tax_taken = true;
                            t.vat_total_accounting = parsed;
                        }
                    }
                }
                "RoundingAmount" => {
                    t.rounding = self.amount(n, "RoundingAmount", Term::new("BG-22", "BT-114"));
                }
                "TotalPrepaidAmount" => {
                    t.paid = self.amount(n, "TotalPrepaidAmount", Term::new("BG-22", "BT-113"));
                }
                _ => self.unmapped.element(c),
            }
        }
        t.line_total = self.required_amount(
            n,
            "LineTotalAmount",
            Term::new("BG-22", "BT-106"),
            "the sum of invoice line net amounts",
        );
        t.taxable_total = self.required_amount(
            n,
            "TaxBasisTotalAmount",
            Term::new("BG-22", "BT-109"),
            "the invoice total amount without VAT",
        );
        t.gross_total = self.required_amount(
            n,
            "GrandTotalAmount",
            Term::new("BG-22", "BT-112"),
            "the invoice total amount with VAT",
        );
        t.due = self.required_amount(
            n,
            "DuePayableAmount",
            Term::new("BG-22", "BT-115"),
            "the amount due for payment",
        );
        inv.totals = t;
    }

    fn period(&mut self, n: Node<'_, '_>, group: &str, [start, end]: [&str; 2]) -> Period {
        self.unmapped.rest(n, &["StartDateTime", "EndDateTime"]);
        Period {
            start: self.date(n, "StartDateTime", Term::new(group, start)),
            end: self.date(n, "EndDateTime", Term::new(group, end)),
        }
    }

    /// The text of `ram:ChargeIndicator/udt:Indicator`.
    fn indicator(&mut self, n: Node<'_, '_>) -> Option<String> {
        let wrapper = kid(n, "ChargeIndicator")?;
        self.unmapped.rest(wrapper, &["Indicator"]);
        kid(wrapper, "Indicator").map(own_text)
    }

    /// `ram:ChargeIndicator/udt:Indicator` — `true` is a charge.
    ///
    /// All four `xs:boolean` lexical forms are accepted; anything else is
    /// reported under `term`, what the element is then read as.
    fn is_charge(&mut self, n: Node<'_, '_>, at: &str, term: Term<'_>) -> bool {
        let raw = self.indicator(n);
        match raw.as_deref() {
            Some("true" | "1") => true,
            Some("false" | "0") => false,
            _ => {
                let e = Entry::new(
                    Kind::Malformed,
                    format!("{at}/ChargeIndicator/Indicator"),
                    match &raw {
                        Some(_) => "not an xs:boolean",
                        None => "absent, and CII requires it",
                    },
                )
                .term(term.to_string())
                .hint("the value must be `true` or `false`");
                self.entries.push(match raw {
                    Some(v) => e.value(v),
                    None => e,
                });
                false
            }
        }
    }

    /// BT-8 from its CII spelling (UNTDID 2475) to the model's (UNTDID 2005).
    ///
    /// A value outside CII's list (including a model code like `3`) is not
    /// passed on.
    fn vat_point_date_code(&mut self, raw: &str) -> Option<Code> {
        if let Some(model) = super::vat_point_date_code_from_cii(raw) {
            return Some(Code::new(model));
        }
        self.entries.push(
            Entry::new(
                Kind::Malformed,
                "ApplicableTradeTax/DueDateTypeCode",
                "not a CII VAT point date code (5, 29 or 72, UNTDID 2475)",
            )
            .term("BT-8")
            .value(raw)
            .hint(
                "CII spells the model's 3, 35 and 432 as 5, 29 and 72 — the same three \
                 meanings",
            ),
        );
        None
    }

    // ---- lines ----------------------------------------------------------

    /// A line item: an invoice line, or in EXTENDED a line that groups or
    /// informs (BT-X-8 other than `DETAIL`), which no sum counts.
    fn line_item(&mut self, inv: &mut Invoice, n: Node<'_, '_>) {
        let document = kid(n, "AssociatedDocumentLineDocument").filter(|_| self.extended);
        let stated = |want| document.and_then(|d| text(d, want));
        let parent = stated("ParentLineID");
        let Some(subtype) = stated("LineStatusReasonCode").filter(|s| s != "DETAIL") else {
            let index = inv.lines.len();
            let group = format!("BG-25[{index}]");
            let line = self.line(n, &group);
            self.require_line_terms(n, &group);
            inv.lines.push(line);
            if let Some(parent) = parent {
                inv.extensions.line_parents.push((index, parent));
            }
            return;
        };
        let group = format!("BT-X-8[{}]", inv.extensions.grouping_lines.len());
        let line = self.line(n, &group);
        let at = |path: &[&str]| path.iter().try_fold(n, |node, want| kid(node, want));
        let has = |path: &[&str]| at(path).and_then(crate::xml::text).is_some();
        let grouping = GroupingLine {
            subtype: Code::new(subtype),
            id: line.id,
            parent,
            before: inv.lines.len(),
            note: line.note,
            quantity: has(&["SpecifiedLineTradeDelivery", "BilledQuantity"]).then(|| {
                SubLineQuantity {
                    value: line.quantity,
                    unit_code: Some(line.unit_code).filter(|u| !u.is_blank()),
                }
            }),
            net_amount: has(&[
                "SpecifiedLineTradeSettlement",
                "SpecifiedTradeSettlementLineMonetarySummation",
                "LineTotalAmount",
            ])
            .then_some(line.net_amount),
            item: line.item,
            vat: at(&["SpecifiedLineTradeSettlement", "ApplicableTradeTax"]).map(|_| line.vat),
            price: at(&["SpecifiedLineTradeAgreement", "NetPriceProductTradePrice"])
                .map(|_| line.price),
        };
        for (there, path) in [
            (
                !line.allowances.is_empty() || !line.charges.is_empty(),
                "SpecifiedLineTradeSettlement/SpecifiedTradeAllowanceCharge",
            ),
            (
                line.period.is_some(),
                "SpecifiedLineTradeSettlement/BillingSpecifiedPeriod",
            ),
            (
                line.object_identifier.is_some(),
                "SpecifiedLineTradeSettlement/AdditionalReferencedDocument",
            ),
            (
                line.accounting_reference.is_some(),
                "SpecifiedLineTradeSettlement/ReceivableSpecifiedTradeAccountingAccount",
            ),
            (
                line.order_line_reference.is_some(),
                "SpecifiedLineTradeAgreement/BuyerOrderReferencedDocument",
            ),
        ] {
            if there {
                self.entries.push(
                    Entry::new(
                        Kind::Unmapped,
                        path,
                        "the model holds it on invoice lines only",
                    )
                    .term(group.clone()),
                );
            }
        }
        inv.extensions.grouping_lines.push(grouping);
    }

    #[allow(clippy::too_many_lines)]
    /// The terms of a line, under the path `group`.
    fn line(&mut self, n: Node<'_, '_>, group: &str) -> InvoiceLine {
        let mut l = InvoiceLine {
            id: String::new(),
            note: None,
            order_line_reference: None,
            accounting_reference: None,
            object_identifier: None,
            quantity: Quantity::ZERO,
            unit_code: Code::new(""),
            net_amount: InvoiceAmount::default(),
            period: None,
            allowances: Vec::new(),
            charges: Vec::new(),
            price: PriceDetails::default(),
            vat: LineVat::default(),
            item: Item::default(),
        };
        let mut gross_basis = None;
        let mut net_read = false;
        for c in kids(n) {
            match name(c) {
                "AssociatedDocumentLineDocument" => {
                    l.id = text(c, "LineID").unwrap_or_default();
                    if let Some(x) = kid(c, "IncludedNote") {
                        self.unmapped.rest(x, &["Content"]);
                        l.note = text(x, "Content");
                    }
                    for x in kids(c) {
                        match name(x) {
                            "LineID" | "IncludedNote" => {}
                            "ParentLineID" | "LineStatusReasonCode" if self.extended => {}
                            _ => self.unmapped.element(x),
                        }
                    }
                }
                "SpecifiedTradeProduct" => l.item = self.item(c, group),
                "SpecifiedLineTradeAgreement" => {
                    for p in kids(c) {
                        match name(p) {
                            // BT-X-617 and BT-X-618: a further price of another
                            // type, beside the one of BT-146 or BT-148.
                            "GrossPriceProductTradePrice" | "NetPriceProductTradePrice"
                                if self.extended && kid(p, "TypeCode").is_some() =>
                            {
                                self.further_price(p, group);
                            }
                            "BuyerOrderReferencedDocument" => {
                                self.unmapped.rest(p, &["LineID"]);
                                l.order_line_reference =
                                    text(p, "LineID").map(DocumentReference::new);
                            }
                            "GrossPriceProductTradePrice" if gross_basis.is_some() => {
                                self.further_price(p, group);
                            }
                            "NetPriceProductTradePrice" if net_read => {
                                self.further_price(p, group);
                            }
                            "GrossPriceProductTradePrice" => {
                                self.unmapped.rest(
                                    p,
                                    &[
                                        "ChargeAmount",
                                        "BasisQuantity",
                                        "AppliedTradeAllowanceCharge",
                                    ],
                                );
                                l.price.gross_price =
                                    self.unit_price(p, "ChargeAmount", Term::new(group, "BT-148"));
                                gross_basis = Some(p);
                                l.price.price_discount = match kid(p, "AppliedTradeAllowanceCharge")
                                {
                                    Some(a) => self.price_discount(a, group),
                                    None => None,
                                };
                                // D16B allows several; BT-147 is one amount.
                                self.further_discounts(p, 1, group);
                            }
                            "NetPriceProductTradePrice" => {
                                net_read = true;
                                self.unmapped.rest(p, &["ChargeAmount", "BasisQuantity"]);
                                l.price.net_price = self
                                    .unit_price(p, "ChargeAmount", Term::new(group, "BT-146"))
                                    .unwrap_or_default();
                                l.price.base_quantity = self
                                    .decimal(p, "BasisQuantity", Term::new(group, "BT-149"))
                                    .map(Quantity::new);
                                // An empty `unitCode` is an absent BT-150
                                // (else `PEPPOL-EN16931-R130` fires).
                                l.price.base_quantity_code = kid(p, "BasisQuantity")
                                    .and_then(|q| q.attribute("unitCode"))
                                    .filter(|u| !u.trim().is_empty())
                                    .map(Code::new);
                            }
                            _ => self.unmapped.element(p),
                        }
                    }
                }
                "SpecifiedLineTradeDelivery" => {
                    self.unmapped.rest(c, &["BilledQuantity"]);
                    if let Some(q) = kid(c, "BilledQuantity") {
                        l.quantity = self
                            .decimal(c, "BilledQuantity", Term::new(group, "BT-129"))
                            .map_or(Quantity::ZERO, Quantity::new);
                        l.unit_code = q
                            .attribute("unitCode")
                            .map_or_else(|| Code::new(""), |u| Code::new(u.trim()));
                    }
                }
                "SpecifiedLineTradeSettlement" => self.line_settlement(&mut l, c, group),
                _ => self.unmapped.element(c),
            }
        }
        // CII carries BT-149 on both prices; the net price's is read, and is 1
        // when absent. A gross one that says something else is reported: no
        // rule of CEN's forbids it, so it does not make the document invalid.
        if let Some(p) = gross_basis
            && let Some(raw) = text(p, "BasisQuantity")
            && let Some(gross) = self.decimal(p, "BasisQuantity", Term::new(group, "BT-149"))
        {
            let net = l
                .price
                .base_quantity
                .map_or(rust_decimal::Decimal::ONE, Quantity::into_decimal);
            let unit = |q: Node<'_, '_>| q.attribute("unitCode").map(|u| Code::new(u.trim()));
            let gross_unit = kid(p, "BasisQuantity").and_then(unit);
            if gross != net
                || gross_unit
                    .filter(|u| !u.is_blank())
                    .is_some_and(|u| l.price.base_quantity_code.as_ref() != Some(&u))
            {
                self.entries.push(
                    Entry::new(
                        Kind::Unmapped,
                        "GrossPriceProductTradePrice/BasisQuantity",
                        "the gross price's base quantity differs from the net price's; BT-149 is \
                         one term, read from the net price",
                    )
                    .term(format!("{group}/BT-149"))
                    .value(raw),
                );
            }
        }
        l
    }

    /// The terms a line requires, checked by their paths once the line is
    /// read, so an absent group (no `ram:SpecifiedLineTradeDelivery` at all)
    /// is said as plainly as an absent element. A present value that did not
    /// parse was recorded where it was read and is not reported twice.
    fn require_line_terms(&mut self, n: Node<'_, '_>, group: &str) {
        let at = |path: &[&str]| path.iter().try_fold(n, |node, want| kid(node, want));
        let has_text = |path: &[&str]| at(path).and_then(crate::xml::text).is_some();
        if !has_text(&["AssociatedDocumentLineDocument", "LineID"]) {
            self.missing(n, Term::new(group, "BT-126"), "the invoice line identifier");
        }
        if !has_text(&["SpecifiedLineTradeDelivery", "BilledQuantity"]) {
            self.missing(n, Term::new(group, "BT-129"), "the invoiced quantity");
        }
        if at(&["SpecifiedLineTradeDelivery", "BilledQuantity"])
            .and_then(|q| q.attribute("unitCode"))
            .is_none_or(|u| u.trim().is_empty())
        {
            self.missing(
                n,
                Term::new(group, "BT-130"),
                "the invoiced quantity unit of measure code",
            );
        }
        if !has_text(&[
            "SpecifiedLineTradeSettlement",
            "SpecifiedTradeSettlementLineMonetarySummation",
            "LineTotalAmount",
        ]) {
            self.missing(n, Term::new(group, "BT-131"), "the invoice line net amount");
        }
        // Under EXTENDED a price with a type is not BT-146.
        let net_price = (at(&["SpecifiedLineTradeAgreement"])
            .into_iter()
            .flat_map(kids))
        .filter(|p| name(*p) == "NetPriceProductTradePrice")
        .filter(|p| !self.extended || kid(*p, "TypeCode").is_none())
        .any(|p| text(p, "ChargeAmount").is_some());
        if !net_price {
            self.missing(n, Term::new(group, "BT-146"), "the item net price");
        }
        // A present `ram:ApplicableTradeTax` without a category was said by
        // `trade_tax`; here only its absence.
        if at(&["SpecifiedLineTradeSettlement", "ApplicableTradeTax"]).is_none() {
            self.missing(
                n,
                Term::new(group, "BT-151"),
                "the invoiced item VAT category code",
            );
        }
    }

    /// BT-147 from the gross price's `ram:AppliedTradeAllowanceCharge`. Only
    /// an allowance is permitted there (`CII-SR-119`): a price-level charge
    /// has no term in EN 16931, and reading its amount as a discount would
    /// reverse its sign.
    fn price_discount(&mut self, a: Node<'_, '_>, group: &str) -> Option<en16931::UnitPriceAmount> {
        let term = Term::new(group, "BT-147");
        let raw = self.indicator(a);
        match raw.as_deref() {
            // D16B makes the indicator optional and CEN's `CII-SR-119` only
            // warns when it is missing beside an amount: an allowance on the
            // gross price has one meaning — BT-147 is a discount — so it is
            // read, as intarsys' corpus samples need.
            Some("false" | "0") | None => {}
            Some("true" | "1") => {
                self.entries.push(
                    Entry::new(
                        Kind::Malformed,
                        crate::xml::path_of(a) + "/ChargeIndicator/Indicator",
                        "a price-level charge; BT-147 is a discount, and EN 16931 has no term \
                         for a price-level charge; not read",
                    )
                    .term(term.to_string())
                    .value(raw.unwrap_or_default())
                    .rule("CII-SR-119"),
                );
                self.unmapped.rest(a, &["ChargeIndicator"]);
                return None;
            }
            Some(other) => {
                self.entries.push(
                    Entry::new(
                        Kind::Malformed,
                        crate::xml::path_of(a) + "/ChargeIndicator/Indicator",
                        "not an xs:boolean; whether this is a discount cannot be told; not read",
                    )
                    .term(term.to_string())
                    .value(other.to_owned())
                    .hint("the value must be `true` or `false`"),
                );
                self.unmapped.rest(a, &["ChargeIndicator"]);
                return None;
            }
        }
        self.unmapped.rest(a, PRICE_ALLOWANCE);
        self.unit_price(a, "ActualAmount", term)
    }

    fn line_settlement(&mut self, l: &mut InvoiceLine, n: Node<'_, '_>, group: &str) {
        for c in kids(n) {
            match name(c) {
                "ApplicableTradeTax" => {
                    l.vat =
                        self.trade_tax(c, Term::new(group, "BT-151"), Term::new(group, "BT-152"));
                }
                "BillingSpecifiedPeriod" => {
                    l.period = Some(self.period(c, group, ["BT-134", "BT-135"]));
                }
                "SpecifiedTradeAllowanceCharge" => {
                    self.unmapped.rest(c, LINE_ALLOWANCE_CHARGE);
                    let is_charge = self.is_charge(
                        c,
                        "IncludedSupplyChainTradeLineItem/SpecifiedTradeAllowanceCharge",
                        Term::new(group, &format!("BG-27[{}]", l.allowances.len())),
                    );
                    let (sub, [amount, base, pct]) = if is_charge {
                        (
                            format!("{group}/BG-28[{}]", l.charges.len()),
                            ["BT-141", "BT-142", "BT-143"],
                        )
                    } else {
                        (
                            format!("{group}/BG-27[{}]", l.allowances.len()),
                            ["BT-136", "BT-137", "BT-138"],
                        )
                    };
                    let a = LineAllowanceCharge {
                        amount: self.required_amount(
                            c,
                            "ActualAmount",
                            Term::new(&sub, amount),
                            if is_charge {
                                "the line charge amount"
                            } else {
                                "the line allowance amount"
                            },
                        ),
                        base_amount: self.amount(c, "BasisAmount", Term::new(&sub, base)),
                        percentage: self.percent(c, "CalculationPercent", Term::new(&sub, pct)),
                        reason: text(c, "Reason"),
                        reason_code: code(c, "ReasonCode"),
                    };
                    if is_charge {
                        l.charges.push(a);
                    } else {
                        l.allowances.push(a);
                    }
                }
                "SpecifiedTradeSettlementLineMonetarySummation" => {
                    self.unmapped.rest(c, &["LineTotalAmount"]);
                    // Its absence is said by `require_line_terms`.
                    l.net_amount = self
                        .amount(c, "LineTotalAmount", Term::new(group, "BT-131"))
                        .unwrap_or_default();
                }
                // BT-128 is the line's only referenced document, type 130.
                "AdditionalReferencedDocument" if text(c, "TypeCode").as_deref() != Some("130") => {
                    self.entries.push(crate::xml::other_line_document(
                        c,
                        "IssuerAssignedID",
                        "TypeCode",
                        group,
                    ));
                }
                "AdditionalReferencedDocument" if text(c, "IssuerAssignedID").is_none() => {
                    self.missing(
                        c,
                        Term::new(group, "BT-128"),
                        "the invoice line object identifier",
                    );
                }
                "AdditionalReferencedDocument" => {
                    self.unmapped
                        .rest(c, &["IssuerAssignedID", "TypeCode", "ReferenceTypeCode"]);
                    let id = text(c, "IssuerAssignedID").unwrap_or_default();
                    l.object_identifier = Some(match text(c, "ReferenceTypeCode") {
                        Some(s) => Identifier::schemed(id, s),
                        None => Identifier::new(id),
                    });
                }
                "ReceivableSpecifiedTradeAccountingAccount" => {
                    self.unmapped.rest(c, &["ID"]);
                    keep(
                        &mut self.entries,
                        &mut l.accounting_reference,
                        kid(c, "ID"),
                        Term::new(group, "BT-133"),
                        crate::xml::text,
                    );
                }
                _ => self.unmapped.element(c),
            }
        }
    }

    fn item(&mut self, n: Node<'_, '_>, group: &str) -> Item {
        let mut i = Item::default();
        for c in kids(n) {
            match name(c) {
                "GlobalID" => i.standard_identifier = Some(identifier(c)),
                "SellerAssignedID" => i.seller_identifier = non_empty(own_text(c)),
                "BuyerAssignedID" => i.buyer_identifier = non_empty(own_text(c)),
                "Name" if i.name.is_none() => i.name = non_empty(own_text(c)),
                "Description" => i.description = non_empty(own_text(c)),
                "ApplicableProductCharacteristic" => {
                    self.unmapped.rest(c, &["Description", "Value"]);
                    i.attributes.push(ItemAttribute {
                        name: text(c, "Description"),
                        value: text(c, "Value"),
                    });
                }
                "DesignatedProductClassification" => {
                    self.unmapped.rest(c, &["ClassCode"]);
                    if let Some(cc) = kid(c, "ClassCode") {
                        let mut id = identifier(cc);
                        if let Some(v) = cc.attribute("listVersionID") {
                            id = id.with_scheme_version(v);
                        }
                        i.classification_identifiers.push(id);
                    }
                }
                "OriginTradeCountry" => {
                    self.unmapped.rest(c, &["ID"]);
                    i.origin_country = code(c, "ID");
                    if kid(c, "ID").is_none() {
                        self.syntax_rule(
                            c,
                            &format!("{group}/BT-159"),
                            "CII-SR-090",
                            "a country without its code",
                        );
                    }
                }
                _ => self.unmapped.element(c),
            }
        }
        i
    }
}
