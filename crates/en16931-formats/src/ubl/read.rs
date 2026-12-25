//! Reading UBL 2.1 into the semantic model.
//!
//! Every element is mapped or recorded as an
//! [`Unmapped`](crate::report::Kind::Unmapped) entry (`Parent/Child`); where
//! children are picked by name, [`Unmapped::rest`] records the others. A value
//! the model cannot hold (`<cbc:IssueDate>123`) leaves the term absent and is a
//! [`Malformed`](crate::report::Kind::Malformed) entry, so "absent" and
//! "present but unreadable" stay distinguishable.

use crate::report::{Collector, Entry, Kind};
use crate::unmapped::Unmapped;
use crate::xml::{Node, further, further_group, keep, kid, kids, name};
use crate::xml::{Term, sellers_only};

use en16931::invoice::{
    Code, Contact, CreditTransfer, Delivery, DirectDebit, DocumentAllowanceCharge, Invoice,
    InvoiceLine, InvoiceNote, Item, ItemAttribute, LineAllowanceCharge, LineVat, Party, Payee,
    PaymentCard, PaymentInstructions, Period, PostalAddress, PrecedingInvoice, PriceDetails,
    SupportingDocument, TaxRepresentative, VatBreakdown,
};
use en16931::{
    Date, DocumentKind, DocumentReference, Identifier, InvoiceAmount, Percentage, Quantity,
};

/// Reads one UBL `Invoice` or `CreditNote` element into an [`Invoice`].
#[derive(Default)]
pub(crate) struct Reader {
    /// Elements encountered and not mapped.
    unmapped: Unmapped,
    /// Every `cac:TaxTotal/cbc:TaxAmount` seen, resolved into BT-110 / BT-111
    /// once BT-5 and BT-6 are known.
    tax_amounts: Vec<TaxAmountSeen>,
    /// Everything else the reader has to say, in document order — values
    /// present and not representable, combinations the model cannot hold.
    entries: Collector,
    /// BT-90 where UBL puts it on the payee.
    payee_creditor: Option<String>,
    /// `cbc:ID[@schemeID = 'SEPA']` seen on any party (`UBL-SR-29`).
    creditors_seen: usize,
    /// BT-5, pre-scanned, against which every amount's `@currencyID` is
    /// checked.
    currency: Option<String>,
    /// BT-24, pre-scanned: a term is missing only if the declared profile
    /// runs the rule requiring it (`crate::required`).
    bt24: Option<String>,
}

/// One `cac:TaxTotal/cbc:TaxAmount`, held until BT-5 and BT-6 are known.
struct TaxAmountSeen {
    /// Where it was, for an entry when it is not read.
    path: String,
    /// Its `@currencyID`, trimmed; `None` when absent or blank.
    currency: Option<String>,
    /// Its text, as written.
    raw: String,
    amount: Option<InvoiceAmount>,
}

/// Whether a UBL `cac:TaxScheme/cbc:ID` names VAT, as CEN's binding tests it
/// (`normalize-space(upper-case(cbc:ID)) = 'VAT'`): only then is the category
/// or the company identifier beside it a VAT term.
fn is_vat(scheme: Option<&str>) -> bool {
    scheme.is_some_and(|s| s.trim().eq_ignore_ascii_case("VAT"))
}

/// Whether an identifier's scheme marks it as BT-90.
fn is_sepa(scheme: Option<&str>) -> bool {
    scheme.is_some_and(|s| s.eq_ignore_ascii_case("SEPA"))
}

/// Whose `cac:Party` is read, which decides the terms it has.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Role {
    Seller,
    Buyer,
    Payee,
    TaxRepresentative,
}

/// Trimmed text of the first child named `want`.
fn text(n: Node<'_, '_>, want: &str) -> Option<String> {
    crate::xml::child_text(n, want)
}

/// Trimmed text of this element, empty when there is none.
fn own_text(n: Node<'_, '_>) -> String {
    crate::xml::text(n).unwrap_or_default()
}

/// `None` for an empty string.
fn non_empty(s: String) -> Option<String> {
    (!s.is_empty()).then_some(s)
}

/// A UBL `xs:date`, whose optional time zone (`2026-07-31+02:00`) is dropped,
/// not applied: EN 16931-1 §6.5.9 has no term for one, and the day is the day.
fn xs_date(raw: &str) -> Option<Date> {
    without_timezone(raw.trim()).and_then(|day| Date::parse(day).ok())
}

/// `cbc:ChargeIndicator` as `xs:boolean`: `true`, `false`, `1` or `0`.
///
/// `None` for anything else, which the caller reports as `Malformed`.
fn xs_boolean(raw: &str) -> Option<bool> {
    match raw.trim() {
        "true" | "1" => Some(true),
        "false" | "0" => Some(false),
        _ => None,
    }
}

/// `2026-07-31Z` and `2026-07-31+02:00` → `2026-07-31`.
///
/// Anything else is returned untouched, so a malformed date still fails in
/// [`Date::parse`].
///
/// `None` for an offset `xs:date` does not allow: hours above 14, minutes
/// above 59, or 14 with minutes.
fn without_timezone(s: &str) -> Option<&str> {
    let b = s.as_bytes();
    // A zone can only follow the ten characters of a date, so the `-` of an
    // offset is never the `-` inside one.
    match b.len() {
        11 if b[10] == b'Z' => Some(&s[..10]),
        16 if matches!(b[10], b'+' | b'-') && b[13] == b':' => {
            let two = |at: usize| {
                s.get(at..at + 2)
                    .filter(|t| t.bytes().all(|c| c.is_ascii_digit()))
                    .and_then(|t| t.parse::<u8>().ok())
            };
            match (two(11), two(14)) {
                (Some(hours), Some(minutes)) if hours < 14 && minutes < 60 => Some(&s[..10]),
                (Some(14), Some(0)) => Some(&s[..10]),
                _ => None,
            }
        }
        _ => Some(s),
    }
}

/// The quantity element a line carries: `cbc:InvoicedQuantity`, else
/// `cbc:CreditedQuantity` (BT-129).
fn quantity_element(n: Node<'_, '_>) -> &'static str {
    if kid(n, "InvoicedQuantity").is_some() {
        "InvoicedQuantity"
    } else {
        "CreditedQuantity"
    }
}

fn code(n: Node<'_, '_>, want: &str) -> Option<Code> {
    text(n, want).map(Code::new)
}

/// `<cbc:ID schemeID="0088">x</cbc:ID>` → an [`Identifier`] with its scheme.
fn identifier(n: Node<'_, '_>) -> Identifier {
    match n.attribute("schemeID") {
        Some(s) => Identifier::schemed(own_text(n), s),
        None => Identifier::new(own_text(n)),
    }
}

/// What a tax category is read for: EN 16931 gives the exemption reason to the
/// VAT breakdown alone.
const VAT_CATEGORY: &[&str] = &["ID", "Percent", "TaxScheme"];
const VAT_BREAKDOWN_CATEGORY: &[&str] = &[
    "ID",
    "Percent",
    "TaxScheme",
    "TaxExemptionReason",
    "TaxExemptionReasonCode",
];

/// What a line's allowance or charge is read for.
const ALLOWANCE_CHARGE: &[&str] = &[
    "ChargeIndicator",
    "Amount",
    "BaseAmount",
    "MultiplierFactorNumeric",
    "AllowanceChargeReason",
    "AllowanceChargeReasonCode",
];

impl Reader {
    /// A reader that adds to what is said of the document already.
    pub(crate) fn new(entries: Collector) -> Self {
        Self {
            entries,
            ..Self::default()
        }
    }

    /// Everything the reader has to say: its own entries in document order, then
    /// each unmapped path once, sorted.
    pub(crate) fn finish(self) -> Collector {
        let mut out = self.entries;
        out.extend(self.unmapped.into_entries());
        out
    }

    /// The `cbc:ID` of a document reference that has nothing else to give, read
    /// into `slot`.
    fn reference(&mut self, slot: &mut Option<DocumentReference>, n: Node<'_, '_>, term: &str) {
        self.unmapped.rest(n, &["ID"]);
        keep(
            &mut self.entries,
            slot,
            kid(n, "ID"),
            Term::new("", term),
            |id| crate::xml::text(id).map(DocumentReference::new),
        );
    }

    /// Whether a `cac:AllowanceCharge` is a charge. An absent or unreadable
    /// indicator is a `Malformed` entry and reads as `false`: `term` is what
    /// the element is then read as.
    fn charge_indicator(&mut self, n: Node<'_, '_>, at: &str, term: Term<'_>) -> bool {
        let raw = text(n, "ChargeIndicator");
        if let Some(Some(b)) = raw.as_deref().map(xs_boolean) {
            return b;
        }
        let e = Entry::new(
            Kind::Malformed,
            format!("{at}/ChargeIndicator"),
            match &raw {
                Some(_) => "not an xs:boolean",
                None => "absent, and UBL requires it",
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

    /// The text of `n`'s child `want` parsed by `parse`, or `None` — with a
    /// [`Kind::Malformed`] entry when the text is present and does not parse.
    fn value<T, E: std::fmt::Display>(
        &mut self,
        n: Node<'_, '_>,
        want: &str,
        term: Term<'_>,
        parse: impl Fn(&str) -> Result<T, E>,
    ) -> Option<T> {
        let raw = text(n, want)?;
        match parse(&raw) {
            Ok(v) => Some(v),
            Err(e) => {
                self.entries.push(
                    Entry::new(
                        Kind::Malformed,
                        format!("{}/{want}", name(n)),
                        e.to_string(),
                    )
                    .term(term.to_string())
                    .value(raw),
                );
                None
            }
        }
    }

    /// An amount in `want`, recording one the model cannot hold: not an
    /// amount, more than two decimals, or in another currency than BT-5.
    fn amount(&mut self, n: Node<'_, '_>, want: &str, term: Term<'_>) -> Option<InvoiceAmount> {
        if let Some(e) = kid(n, want)
            && !self.in_document_currency(e, term)
        {
            return None;
        }
        self.value(n, want, term, InvoiceAmount::parse)
    }

    /// Whether the amount element `e` is in BT-5. A blank or absent
    /// `@currencyID` means BT-5; another currency is recorded and the amount
    /// left out — reading it as BT-5 would change its value.
    fn in_document_currency(&mut self, e: Node<'_, '_>, term: Term<'_>) -> bool {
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
                    e.parent_element().map_or_else(
                        || name(e).to_owned(),
                        |p| format!("{}/{}", name(p), name(e)),
                    ),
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
                let path = e.parent_element().map_or_else(
                    || name(e).to_owned(),
                    |p| format!("{}/{}", name(p), name(e)),
                );
                self.entries.push(
                    Entry::new(
                        Kind::Malformed,
                        path,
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

    /// Record that `term`, which the model requires, is not in the group `at`.
    fn missing(&mut self, at: Node<'_, '_>, term: Term<'_>, what: &str) {
        self.missing_at(crate::xml::path_of(at), term, what);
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
            return InvoiceAmount::default();
        }
        self.amount(n, want, term).unwrap_or_default()
    }

    /// The amount in `n` itself.
    fn amount_here(&mut self, n: Node<'_, '_>) -> Option<InvoiceAmount> {
        let raw = own_text(n);
        match InvoiceAmount::parse(&raw) {
            Ok(a) => Some(a),
            Err(e) => {
                if !raw.is_empty() {
                    let path = n.parent_element().map_or_else(
                        || name(n).to_owned(),
                        |p| format!("{}/{}", name(p), name(n)),
                    );
                    self.entries
                        .push(Entry::new(Kind::Malformed, path, e.to_string()).value(raw));
                }
                None
            }
        }
    }

    /// A unit price in `want`: a number, in BT-5.
    fn unit_price(
        &mut self,
        n: Node<'_, '_>,
        want: &str,
        term: Term<'_>,
    ) -> Option<en16931::UnitPriceAmount> {
        if let Some(e) = kid(n, want)
            && !self.in_document_currency(e, term)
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
        self.value(n, want, term, crate::xml::xs_decimal)
    }

    fn date(&mut self, n: Node<'_, '_>, want: &str, term: Term<'_>) -> Option<Date> {
        self.value(n, want, term, |t| xs_date(t).ok_or("not an xs:date"))
    }

    /// Read a UBL `Invoice` or `CreditNote` root element.
    pub(crate) fn read(&mut self, root: Node<'_, '_>) -> Invoice {
        let mut inv = Invoice::default();
        self.bt24 = text(root, "CustomizationID");
        self.currency = text(root, "DocumentCurrencyCode");
        // The root element is the document kind.
        inv.kind = if name(root) == "CreditNote" {
            DocumentKind::CreditNote
        } else {
            DocumentKind::Invoice
        };
        // UBL splits allowances and charges by `ChargeIndicator`, and the totals
        // by which `TaxTotal` carries subtotals. Both need a second pass.
        for c in kids(root) {
            match name(c) {
                "CustomizationID" => inv.specification_id = non_empty(own_text(c)),
                "ProfileID" => inv.business_process = non_empty(own_text(c)),
                "ID" => inv.number = non_empty(own_text(c)),
                "IssueDate" => {
                    inv.issue_date = self.date(root, "IssueDate", Term::new("", "BT-2"));
                }
                "DueDate" => inv.due_date = self.date(root, "DueDate", Term::new("", "BT-9")),
                "InvoiceTypeCode" | "CreditNoteTypeCode" => {
                    inv.type_code = Some(Code::new(own_text(c)));
                }
                "Note" => inv.notes.push(read_note(&own_text(c))),
                "TaxPointDate" => {
                    inv.vat_point_date = self.date(root, "TaxPointDate", Term::new("", "BT-7"));
                }
                "DocumentCurrencyCode" => inv.currency = Some(Code::new(own_text(c))),
                "TaxCurrencyCode" => inv.vat_accounting_currency = Some(Code::new(own_text(c))),
                "AccountingCost" => inv.accounting_reference = non_empty(own_text(c)),
                "BuyerReference" => inv.buyer_reference = non_empty(own_text(c)),
                "InvoicePeriod" => {
                    // An `InvoicePeriod` carrying only a `DescriptionCode` is
                    // BT-8, not BG-14 (else `BR-CO-19` fires on a CEN example).
                    if let Some(dc) = code(c, "DescriptionCode") {
                        inv.vat_point_date_code = Some(dc);
                    }
                    self.unmapped
                        .rest(c, &["StartDate", "EndDate", "DescriptionCode"]);
                    let p = self.period(c, "BG-14", ["BT-73", "BT-74"]);
                    if p.start.is_some() || p.end.is_some() {
                        inv.invoicing_period = Some(p);
                    }
                }
                "OrderReference" => {
                    self.unmapped.rest(c, &["ID", "SalesOrderID"]);
                    inv.purchase_order_reference = text(c, "ID").map(DocumentReference::new);
                    inv.sales_order_reference = text(c, "SalesOrderID").map(DocumentReference::new);
                }
                "BillingReference" => {
                    self.unmapped.rest(c, &["InvoiceDocumentReference"]);
                    if let Some(r) = kid(c, "InvoiceDocumentReference") {
                        self.unmapped.rest(r, &["ID", "IssueDate"]);
                        let group = format!("BG-3[{}]", inv.preceding_invoices.len());
                        if text(r, "ID").is_none() {
                            self.missing(
                                r,
                                Term::new(&group, "BT-25"),
                                "the preceding invoice reference",
                            );
                        }
                        inv.preceding_invoices.push(PrecedingInvoice {
                            reference: text(r, "ID")
                                .map_or_else(|| DocumentReference::new(""), DocumentReference::new),
                            issue_date: self.date(r, "IssueDate", Term::new(&group, "BT-26")),
                        });
                    }
                }
                "DespatchDocumentReference" => {
                    self.reference(&mut inv.despatch_advice_reference, c, "BT-16");
                }
                "ReceiptDocumentReference" => {
                    self.reference(&mut inv.receiving_advice_reference, c, "BT-15");
                }
                "OriginatorDocumentReference" => {
                    self.reference(&mut inv.tender_reference, c, "BT-17");
                }
                "ContractDocumentReference" => {
                    self.reference(&mut inv.contract_reference, c, "BT-12");
                }
                "ProjectReference" => {
                    self.reference(&mut inv.project_reference, c, "BT-11");
                }
                "AdditionalDocumentReference" => self.additional_document(c, &mut inv),
                "AccountingSupplierParty" => {
                    self.unmapped.rest(c, &["Party"]);
                    if let Some(p) = kid(c, "Party") {
                        for extra in kids(p).filter(|c| name(*c) == "PartyTaxScheme").skip(2) {
                            self.syntax_rule(
                                extra,
                                "BG-4",
                                "UBL-SR-42",
                                "a third party tax scheme",
                            );
                        }
                        inv.seller = self.party(p, Role::Seller);
                    }
                }
                "AccountingCustomerParty" => {
                    self.unmapped.rest(c, &["Party"]);
                    if let Some(p) = kid(c, "Party") {
                        inv.buyer = self.party(p, Role::Buyer);
                    }
                }
                "PayeeParty" => inv.payee = Some(self.payee(c)),
                "TaxRepresentativeParty" => inv.tax_representative = Some(self.tax_rep(c)),
                "Delivery" => inv.delivery = Some(self.delivery(c)),
                // One BG-16 over several elements: CEN's binding requires the
                // code and the text to agree (`UBL-SR-46`, `-47`).
                "PaymentMeans" => {
                    let mut p = inv.payment.take().unwrap_or_default();
                    self.payment(&mut p, c);
                    inv.payment = Some(p);
                    if let Some(due) = kid(c, "PaymentDueDate") {
                        // BT-9 of a credit note, which has no `cbc:DueDate`.
                        if inv.kind == DocumentKind::CreditNote {
                            let term = Term::new("", "BT-9");
                            if inv.due_date.is_none() {
                                inv.due_date = self.date(c, "PaymentDueDate", term);
                            } else {
                                self.entries.push(further(due, term));
                            }
                        } else {
                            self.unmapped.element(due);
                        }
                    }
                }
                // Not trimmed: `BR-DE-18` requires the Skonto block to end
                // with a newline.
                "PaymentTerms" => {
                    self.unmapped.rest(c, &["Note"]);
                    keep(
                        &mut self.entries,
                        &mut inv.payment_terms,
                        kid(c, "Note"),
                        Term::new("", "BT-20"),
                        crate::xml::raw_text,
                    );
                }
                "AllowanceCharge" => {
                    let as_allowance = format!("BG-20[{}]", inv.allowances.len());
                    let is_charge =
                        self.charge_indicator(c, "AllowanceCharge", Term::new("", &as_allowance));
                    let index = if is_charge {
                        inv.charges.len()
                    } else {
                        inv.allowances.len()
                    };
                    let ac = self.allowance(c, is_charge, index);
                    if is_charge {
                        inv.charges.push(ac);
                    } else {
                        inv.allowances.push(ac);
                    }
                }
                "TaxTotal" => self.tax_total(c, &mut inv),
                // `cac:PrepaidPayment` is BG-DEX-09, the XRechnung Extension's
                // third-party payment. Core UBL maps BT-113 to the same element,
                // but the Extension's instances carry all three DEX terms.
                "PrepaidPayment" => {
                    self.unmapped
                        .rest(c, &["ID", "PaidAmount", "InstructionID"]);
                    let group = format!("BG-DEX-09[{}]", inv.extensions.third_party_payments.len());
                    inv.extensions
                        .third_party_payments
                        .push(en16931::ThirdPartyPayment {
                            payment_type: text(c, "ID"),
                            amount: self.amount(c, "PaidAmount", Term::new(&group, "BT-DEX-002")),
                            description: text(c, "InstructionID"),
                        });
                }
                "LegalMonetaryTotal" => {
                    self.totals(c, &mut inv);
                    self.required_totals(root, Some(c), &mut inv);
                }
                "InvoiceLine" | "CreditNoteLine" => {
                    let group = format!("BG-25[{}]", inv.lines.len());
                    let l = self.line(c, &group);
                    // BG-DEX-01 hangs beneath the line, keyed by its index.
                    let subs = self.sub_lines(c, &group);
                    if !subs.is_empty() {
                        inv.extensions
                            .sub_invoice_lines
                            .push((inv.lines.len(), subs));
                    }
                    inv.lines.push(l);
                }
                // Carries nothing: the document is read as UBL 2.1 whatever it says.
                "UBLVersionID" => {}
                _ => self.unmapped.element(c),
            }
        }
        self.after_payment(root, &mut inv);

        if kid(root, "LegalMonetaryTotal").is_none() {
            self.required_totals(root, None, &mut inv);
        }
        // Resolve BT-110 / BT-111 now that BT-5 and BT-6 are known. When the
        // two currencies coincide, one element is both, as CEN's `BR-53`
        // binding reads it.
        let doc_ccy = inv.currency.as_ref().map(|c| c.as_str().to_owned());
        let tax_ccy = inv
            .vat_accounting_currency
            .as_ref()
            .map(|c| c.as_str().to_owned());
        let (mut doc_taken, mut tax_taken) = (false, false);
        for seen in std::mem::take(&mut self.tax_amounts) {
            // No `@currencyID`, or a blank one, means the document currency.
            let ccy = seen.currency;
            let is_doc = ccy.is_none() || ccy == doc_ccy;
            let is_tax = tax_ccy.is_some() && ccy == tax_ccy;
            if (is_doc || is_tax) && (!is_doc || doc_taken) && (!is_tax || tax_taken) {
                // Two totals in one currency contradict each other or repeat.
                let (term, rule) = crate::xml::further_tax_total(is_doc);
                self.entries.push(
                    Entry::new(
                        Kind::Duplicate,
                        seen.path,
                        format!(
                            "a further tax total in one currency; {term} is read from the first"
                        ),
                    )
                    .term(term)
                    .value(seen.raw)
                    .rule(rule),
                );
                continue;
            }
            if !is_doc && !is_tax {
                // A total in a third currency: the model has no place for it,
                // and as information it let BT-110 go missing unremarked.
                let e = Entry::new(
                    Kind::Malformed,
                    seen.path,
                    format!(
                        "a tax total in {}, which is neither the invoice currency (BT-5{}) \
                         nor the VAT accounting currency (BT-6{}); not read",
                        ccy.as_deref().unwrap_or_default(),
                        doc_ccy
                            .as_deref()
                            .map(|c| format!(" = {c}"))
                            .unwrap_or_default(),
                        tax_ccy
                            .as_deref()
                            .map(|c| format!(" = {c}"))
                            .unwrap_or_default(),
                    ),
                )
                .value(seen.raw);
                self.entries.push(e);
                continue;
            }
            if is_doc && !doc_taken {
                doc_taken = true;
                inv.totals.vat_total = seen.amount;
            }
            if is_tax && !tax_taken {
                tax_taken = true;
                inv.totals.vat_total_accounting = seen.amount;
            }
        }
        inv
    }

    fn period(&mut self, n: Node<'_, '_>, group: &str, [start, end]: [&str; 2]) -> Period {
        Period {
            start: self.date(n, "StartDate", Term::new(group, start)),
            end: self.date(n, "EndDate", Term::new(group, end)),
        }
    }

    fn address(&mut self, n: Node<'_, '_>) -> PostalAddress {
        let mut a = PostalAddress::default();
        for c in kids(n) {
            match name(c) {
                "StreetName" => a.line1 = non_empty(own_text(c)),
                "AdditionalStreetName" => a.line2 = non_empty(own_text(c)),
                "AddressLine" => {
                    self.unmapped.rest(c, &["Line"]);
                    a.line3 = text(c, "Line");
                }
                "CityName" => a.city = non_empty(own_text(c)),
                "PostalZone" => a.post_code = non_empty(own_text(c)),
                "CountrySubentity" => a.subdivision = non_empty(own_text(c)),
                "Country" => {
                    self.unmapped.rest(c, &["IdentificationCode"]);
                    a.country = code(c, "IdentificationCode");
                }
                _ => self.unmapped.element(c),
            }
        }
        a
    }

    fn party(&mut self, n: Node<'_, '_>, role: Role) -> Party {
        let seller = role == Role::Seller;
        let trader = matches!(role, Role::Seller | Role::Buyer);
        let mut p = Party::default();
        for c in kids(n) {
            match name(c) {
                "EndpointID" if trader => p.electronic_address = Some(identifier(c)),
                "PartyIdentification" if role != Role::TaxRepresentative => {
                    self.unmapped.rest(c, &["ID"]);
                    if let Some(id) = kid(c, "ID") {
                        if is_sepa(id.attribute("schemeID")) {
                            self.creditors_seen += 1;
                            if self.creditors_seen > 1 {
                                self.duplicate(id, Term::new("", "BT-90"), "UBL-SR-29");
                            }
                        }
                        p.identifiers.push(identifier(id));
                    }
                }
                "PartyName" => {
                    self.unmapped.rest(c, &["Name"]);
                    // The payee's further ones are said by `payee`, under their rule.
                    if role != Role::Payee || p.trading_name.is_none() {
                        keep(
                            &mut self.entries,
                            &mut p.trading_name,
                            kid(c, "Name"),
                            Term::new(
                                "",
                                match role {
                                    Role::Seller => "BT-28",
                                    Role::Buyer => "BT-45",
                                    Role::Payee => "BT-59",
                                    Role::TaxRepresentative => "BT-62",
                                },
                            ),
                            crate::xml::text,
                        );
                    }
                }
                "PostalAddress" if role != Role::Payee => p.address = self.address(c),
                "PartyTaxScheme" => {
                    self.unmapped.rest(c, &["CompanyID", "TaxScheme"]);
                    if let Some(s) = kid(c, "TaxScheme") {
                        self.unmapped.rest(s, &["ID"]);
                    }
                    // BT-31 versus BT-32 is decided by the tax scheme, not by
                    // position: `VAT` is the VAT identifier, anything else the
                    // registration identifier.
                    let scheme = kid(c, "TaxScheme").and_then(|s| text(s, "ID"));
                    let id = text(c, "CompanyID");
                    // CEN binds both by the scheme, so neither holds without one.
                    if scheme.is_none() || kid(c, "CompanyID").is_none() {
                        let mut e = Entry::new(
                            Kind::Schema,
                            crate::xml::path_of(c),
                            "a party tax scheme needs its scheme and its identifier; not read",
                        )
                        .rule("UBL-SR-53");
                        e.value.clone_from(&id);
                        self.entries.push(e);
                    }
                    match scheme {
                        Some(s) if is_vat(Some(&s)) && role == Role::Payee => {
                            if let Some(id) = kid(c, "CompanyID") {
                                self.unmapped.element(id);
                            }
                        }
                        Some(s) if is_vat(Some(&s)) => keep(
                            &mut self.entries,
                            &mut p.vat_identifier,
                            kid(c, "CompanyID"),
                            Term::new(
                                "",
                                match role {
                                    Role::Seller => "BT-31",
                                    Role::TaxRepresentative => "BT-63",
                                    _ => "BT-48",
                                },
                            ),
                            crate::xml::text,
                        ),
                        Some(_) if seller => keep(
                            &mut self.entries,
                            &mut p.tax_registration,
                            kid(c, "CompanyID"),
                            Term::new("", "BT-32"),
                            crate::xml::text,
                        ),
                        Some(_) => self.entries.push(sellers_only(c, "BT-32", id)),
                        None => {}
                    }
                }
                "PartyLegalEntity" => {
                    self.unmapped
                        .rest(c, &["RegistrationName", "CompanyID", "CompanyLegalForm"]);
                    // BT-27 / BT-44 is the *registration* name in UBL, not
                    // `PartyName/Name` — that is BT-28 / BT-45.
                    if let Some(rn) = text(c, "RegistrationName") {
                        p.name = Some(rn);
                    }
                    match kid(c, "CompanyID") {
                        // BG-11 has no registration.
                        Some(id) if role == Role::TaxRepresentative => self.unmapped.element(id),
                        Some(id) => p.legal_registration = Some(identifier(id)),
                        None => {}
                    }
                    if let Some(form) = kid(c, "CompanyLegalForm") {
                        let extra = crate::xml::text(form);
                        if seller {
                            p.additional_legal_information = extra;
                        } else {
                            self.entries.push(sellers_only(form, "BT-33", extra));
                        }
                    }
                }
                "Contact" if trader => {
                    self.unmapped
                        .rest(c, &["Name", "Telephone", "ElectronicMail"]);
                    p.contact = Contact {
                        name: text(c, "Name"),
                        phone: text(c, "Telephone"),
                        email: text(c, "ElectronicMail"),
                    };
                }
                _ => self.unmapped.element(c),
            }
        }
        p
    }

    fn payee(&mut self, n: Node<'_, '_>) -> Payee {
        // `cac:PayeeParty` *is* a party in UBL, but CEN's suite also nests a
        // `cac:Party` inside it in a few cases. Accept both.
        let n = if let Some(party) = kid(n, "Party") {
            self.unmapped.rest(n, &["Party"]);
            party
        } else {
            n
        };
        let mut p = self.party(n, Role::Payee);
        let party_name = self.party_name(n, &mut p);
        let (sepa, ids): (Vec<_>, Vec<_>) =
            p.identifiers.into_iter().partition(|i| is_sepa(i.scheme()));
        self.payee_creditor = sepa.into_iter().next().map(|i| i.content().to_owned());
        for c in kids(n)
            .filter(|c| name(*c) == "PartyIdentification")
            .filter_map(|c| kid(c, "ID"))
            .filter(|c| !is_sepa(c.attribute("schemeID")))
            .skip(1)
        {
            self.duplicate(c, Term::new("", "BT-60"), "UBL-SR-20");
        }
        for c in kids(n).filter(|c| name(*c) == "PartyName").skip(1) {
            self.duplicate(c, Term::new("", "BT-59"), "UBL-SR-19");
        }
        Payee {
            name: party_name,
            identifier: ids.into_iter().next(),
            legal_registration: p.legal_registration,
        }
    }

    /// BT-59 and BT-62: `cac:PartyName`, or the registration name for want of one.
    fn party_name(&mut self, n: Node<'_, '_>, p: &mut Party) -> Option<String> {
        if p.trading_name.is_some()
            && let Some(unread) =
                kid(n, "PartyLegalEntity").and_then(|e| kid(e, "RegistrationName"))
        {
            self.unmapped.element(unread);
        }
        p.trading_name.take().or_else(|| p.name.take())
    }

    fn tax_rep(&mut self, n: Node<'_, '_>) -> TaxRepresentative {
        let mut p = self.party(n, Role::TaxRepresentative);
        TaxRepresentative {
            name: self.party_name(n, &mut p),
            vat_identifier: p.vat_identifier,
            address: p.address,
        }
    }

    fn delivery(&mut self, n: Node<'_, '_>) -> Delivery {
        let mut d = Delivery::default();
        for c in kids(n) {
            match name(c) {
                "ActualDeliveryDate" => {
                    d.date = self.date(n, "ActualDeliveryDate", Term::new("BG-13", "BT-72"));
                }
                "DeliveryLocation" => {
                    self.unmapped.rest(c, &["ID", "Address"]);
                    if let Some(id) = kid(c, "ID") {
                        d.location = Some(identifier(id));
                    }
                    if let Some(a) = kid(c, "Address") {
                        d.address = Some(self.address(a));
                    }
                }
                "DeliveryParty" => {
                    self.unmapped.rest(c, &["PartyName"]);
                    if let Some(p) = kid(c, "PartyName") {
                        self.unmapped.rest(p, &["Name"]);
                        d.party_name = text(p, "Name");
                    }
                }
                _ => self.unmapped.element(c),
            }
        }
        d
    }

    /// One `cac:PaymentMeans` into BG-16. Single terms keep their first value;
    /// a value that differs is a duplicate.
    fn payment(&mut self, p: &mut PaymentInstructions, n: Node<'_, '_>) {
        for c in kids(n) {
            match name(c) {
                "PaymentMeansCode" => {
                    let code = Code::new(own_text(c));
                    match &p.means_code {
                        None => p.means_code = Some(code),
                        Some(first) if *first != code => {
                            self.duplicate(c, Term::new("", "BT-81"), "UBL-SR-47");
                        }
                        Some(_) => {}
                    }
                    if let Some(t) = c.attribute("name") {
                        if p.means_text.is_none() {
                            p.means_text = Some(t.to_owned());
                        } else {
                            // CEN counts the attribute, equal or not.
                            self.entries.push(
                                Entry::new(
                                    Kind::Duplicate,
                                    format!("{}/@name", crate::xml::path_of(c)),
                                    "a further payment means text; the first is read",
                                )
                                .term("BT-82")
                                .value(t)
                                .rule("UBL-SR-46"),
                            );
                        }
                    }
                }
                "PaymentID" => {
                    let id = non_empty(own_text(c));
                    if p.remittance_information.is_none() {
                        p.remittance_information = id;
                    } else if p.remittance_information != id {
                        self.duplicate(c, Term::new("", "BT-83"), "UBL-SR-44");
                    }
                }
                "PayeeFinancialAccount" => {
                    self.unmapped
                        .rest(c, &["ID", "Name", "FinancialInstitutionBranch"]);
                    let branch = kid(c, "FinancialInstitutionBranch");
                    if let Some(b) = branch {
                        self.unmapped.rest(b, &["ID"]);
                    }
                    p.credit_transfers.push(CreditTransfer {
                        account_identifier: text(c, "ID"),
                        account_name: text(c, "Name"),
                        provider_identifier: branch.and_then(|b| text(b, "ID")),
                    });
                }
                "CardAccount" => {
                    self.unmapped
                        .rest(c, &["PrimaryAccountNumberID", "NetworkID", "HolderName"]);
                    // UBL requires it and no term holds it; `NA` says nothing.
                    if let Some(network) = kid(c, "NetworkID").filter(|n| own_text(*n) != "NA") {
                        self.unmapped.element(network);
                    }
                    p.card = Some(PaymentCard {
                        primary_account_number: text(c, "PrimaryAccountNumberID"),
                        holder_name: text(c, "HolderName"),
                    });
                }
                "PaymentMandate" => {
                    self.unmapped.rest(c, &["ID", "PayerFinancialAccount"]);
                    if let Some(a) = kid(c, "PayerFinancialAccount") {
                        self.unmapped.rest(a, &["ID"]);
                    }
                    p.direct_debit = Some(DirectDebit {
                        mandate_reference: text(c, "ID"),
                        creditor_identifier: None,
                        debited_account: kid(c, "PayerFinancialAccount")
                            .and_then(|a| text(a, "ID")),
                    });
                }
                // The caller's: BT-9 is not in this group.
                "PaymentDueDate" => {}
                _ => self.unmapped.element(c),
            }
        }
    }

    /// What needs the whole document: BT-90, which UBL puts on the seller or
    /// the payee, an account missing in one of several elements, and a payee
    /// that is the seller.
    fn after_payment(&mut self, root: Node<'_, '_>, inv: &mut Invoice) {
        if let Some(debit) = inv.payment.as_mut().and_then(|p| p.direct_debit.as_mut()) {
            // Moved into BG-19, not copied.
            let ids = &mut inv.seller.identifiers;
            debit.creditor_identifier = ids
                .iter()
                .position(|id| is_sepa(id.scheme()))
                .map(|i| ids.remove(i).content().to_owned())
                .or_else(|| self.payee_creditor.take());
        }
        if let Some(p) = &inv.payment
            && !p.credit_transfers.is_empty()
            && p.means_code
                .as_ref()
                .is_some_and(|c| matches!(c.as_str(), "30" | "58"))
        {
            let means = kids(root).filter(|n| name(*n) == "PaymentMeans");
            for (i, n) in means.enumerate() {
                if kid(n, "PayeeFinancialAccount").is_none() {
                    self.entries
                        .push(crate::xml::no_account(n, i).rule("BR-61"));
                }
            }
        }
        if let Some(payee) = &inv.payee {
            let shared_id = payee
                .identifier
                .as_ref()
                .filter(|i| i.scheme().is_some())
                .is_some_and(|i| {
                    inv.seller
                        .identifiers
                        .iter()
                        .any(|s| s.content() == i.content())
                });
            let shared_name = payee.name.is_some() && payee.name == inv.seller.trading_name;
            if (shared_id || shared_name)
                && let Some(n) = kid(root, "PayeeParty")
            {
                self.syntax_rule(n, "BG-10", "BR-17", "the payee is the seller");
            }
        }
    }

    /// A value the document gives once already, under a rule that allows one.
    fn duplicate(&mut self, n: Node<'_, '_>, term: Term<'_>, rule: &str) {
        self.entries.push(
            Entry::new(
                Kind::Duplicate,
                crate::xml::path_of(n),
                "a further, different value; the first is read",
            )
            .term(term.to_string())
            .value(own_text(n))
            .rule(rule),
        );
    }

    /// A CEN syntax rule the document breaks and the model cannot show.
    fn syntax_rule(&mut self, n: Node<'_, '_>, term: &str, rule: &str, what: &str) {
        self.entries.push(
            Entry::new(Kind::Schema, crate::xml::path_of(n), what)
                .term(term)
                .rule(rule),
        );
    }

    /// `UBL-SR-30`, `UBL-SR-31`: one reason per allowance or charge.
    fn one_reason(&mut self, n: Node<'_, '_>, is_charge: bool, term: Term<'_>) {
        let rule = if is_charge { "UBL-SR-31" } else { "UBL-SR-30" };
        for c in kids(n)
            .filter(|c| name(*c) == "AllowanceChargeReason")
            .skip(1)
        {
            self.duplicate(c, term, rule);
        }
    }

    /// The category and rate of a tax category; `read` is what of it is read,
    /// here or by the caller.
    fn tax_category(
        &mut self,
        n: Node<'_, '_>,
        category: Term<'_>,
        rate: Term<'_>,
        read: &[&str],
    ) -> LineVat {
        self.unmapped.rest(n, read);
        if let Some(s) = kid(n, "TaxScheme") {
            self.unmapped.rest(s, &["ID"]);
        }
        // The category is read whatever the scheme: CEN's own `BR-CL-17` /
        // `BR-CL-18` cases carry it with no `cac:TaxScheme` and expect it
        // checked. A scheme stated as something other than VAT is said —
        // EN 16931 carries VAT only, and `BR-47`'s binding would not count it.
        if let Some(scheme) = kid(n, "TaxScheme").and_then(|s| text(s, "ID"))
            && !is_vat(Some(&scheme))
        {
            self.entries.push(
                Entry::new(
                    Kind::Unmapped,
                    "TaxCategory/TaxScheme/ID",
                    "a tax category under a scheme other than VAT; EN 16931 carries VAT only, and \
                     the category is read as a VAT category",
                )
                .term(category.to_string())
                .value(scheme),
            );
        }
        LineVat {
            category: code(n, "ID").unwrap_or_else(|| {
                self.missing(n, category, "the VAT category code");
                Code::default()
            }),
            rate: self.decimal(n, "Percent", rate).map(Percentage::new),
        }
    }

    fn allowance(
        &mut self,
        n: Node<'_, '_>,
        is_charge: bool,
        index: usize,
    ) -> DocumentAllowanceCharge {
        let (group, [amount, base, pct, cat, rate]) = if is_charge {
            (
                format!("BG-21[{index}]"),
                ["BT-99", "BT-100", "BT-101", "BT-102", "BT-103"],
            )
        } else {
            (
                format!("BG-20[{index}]"),
                ["BT-92", "BT-93", "BT-94", "BT-95", "BT-96"],
            )
        };
        if kid(n, "TaxCategory").is_none() {
            self.missing(n, Term::new(&group, cat), "the VAT category code");
        }
        let mut vat = LineVat::default();
        let mut taxed = false;
        for c in kids(n) {
            match name(c) {
                // UBL allows several.
                "TaxCategory" if taxed => {
                    self.unmapped.rest(c, VAT_CATEGORY);
                    further_group(
                        &mut self.entries,
                        c,
                        &[
                            ("ID", Term::new(&group, cat)),
                            ("Percent", Term::new(&group, rate)),
                        ],
                    );
                }
                "TaxCategory" => {
                    taxed = true;
                    vat = self.tax_category(
                        c,
                        Term::new(&group, cat),
                        Term::new(&group, rate),
                        VAT_CATEGORY,
                    );
                }
                "ChargeIndicator"
                | "Amount"
                | "BaseAmount"
                | "MultiplierFactorNumeric"
                | "AllowanceChargeReason"
                | "AllowanceChargeReasonCode" => {}
                _ => self.unmapped.element(c),
            }
        }
        let reason = if is_charge { "BT-104" } else { "BT-97" };
        self.one_reason(n, is_charge, Term::new(&group, reason));
        DocumentAllowanceCharge {
            amount: self.required_amount(
                n,
                "Amount",
                Term::new(&group, amount),
                if is_charge {
                    "the charge amount"
                } else {
                    "the allowance amount"
                },
            ),
            base_amount: self.amount(n, "BaseAmount", Term::new(&group, base)),
            percentage: self
                .decimal(n, "MultiplierFactorNumeric", Term::new(&group, pct))
                .map(Percentage::new),
            vat,
            reason: text(n, "AllowanceChargeReason"),
            reason_code: code(n, "AllowanceChargeReasonCode"),
        }
    }

    fn tax_total(&mut self, n: Node<'_, '_>, inv: &mut Invoice) {
        // BT-110 and BT-111 are the same element, told apart by `@currencyID`;
        // resolved in `read` once BT-5 and BT-6 are known.
        self.unmapped.rest(n, &["TaxAmount", "TaxSubtotal"]);
        if let Some(ta) = kid(n, "TaxAmount") {
            let amount = self.amount_here(ta);
            self.tax_amounts.push(TaxAmountSeen {
                path: crate::xml::path_of(ta),
                currency: ta
                    .attribute("currencyID")
                    .map(|c| c.trim().to_owned())
                    .filter(|c| !c.is_empty()),
                raw: own_text(ta),
                amount,
            });
        }
        let subtotals: Vec<_> = kids(n).filter(|c| name(*c) == "TaxSubtotal").collect();
        if subtotals.is_empty() {
            return;
        }
        for st in subtotals {
            let group = format!("BG-23[{}]", inv.vat_breakdown.len());
            if kid(st, "TaxCategory").is_none() {
                self.missing(st, Term::new(&group, "BT-118"), "the VAT category code");
            }
            let mut vat = LineVat::default();
            let mut reason = None;
            let mut reason_code = None;
            for c in kids(st) {
                match name(c) {
                    "TaxCategory" => {
                        vat = self.tax_category(
                            c,
                            Term::new(&group, "BT-118"),
                            Term::new(&group, "BT-119"),
                            VAT_BREAKDOWN_CATEGORY,
                        );
                        reason = text(c, "TaxExemptionReason");
                        reason_code = code(c, "TaxExemptionReasonCode");
                    }
                    "TaxableAmount" | "TaxAmount" => {}
                    _ => self.unmapped.element(c),
                }
            }
            inv.vat_breakdown.push(VatBreakdown {
                taxable_amount: self.required_amount(
                    st,
                    "TaxableAmount",
                    Term::new(&group, "BT-116"),
                    "the VAT category taxable amount",
                ),
                tax_amount: self.required_amount(
                    st,
                    "TaxAmount",
                    Term::new(&group, "BT-117"),
                    "the VAT category tax amount",
                ),
                category: vat.category,
                rate: vat.rate,
                exemption_reason: reason,
                exemption_reason_code: reason_code,
            });
        }
    }

    /// An amount, recording the value if the model cannot hold it.
    fn opt_amt(&mut self, n: Node<'_, '_>, what: &str) -> Option<InvoiceAmount> {
        let term = Self::total_term(what);
        if !self.in_document_currency(n, term) {
            return None;
        }
        let raw = own_text(n);
        let parsed = InvoiceAmount::parse(&raw).ok();
        if parsed.is_none() && !raw.is_empty() {
            self.entries.push(
                Entry::new(
                    Kind::Malformed,
                    format!("LegalMonetaryTotal/{what}"),
                    "not an amount the model can hold (at most two decimals)",
                )
                .term(term.to_string())
                .value(raw),
            );
        }
        parsed
    }

    /// The BG-22 term each `cac:LegalMonetaryTotal` child carries.
    fn total_term(what: &str) -> Term<'static> {
        Term::new(
            "BG-22",
            match what {
                "LineExtensionAmount" => "BT-106",
                "TaxExclusiveAmount" => "BT-109",
                "TaxInclusiveAmount" => "BT-112",
                "AllowanceTotalAmount" => "BT-107",
                "ChargeTotalAmount" => "BT-108",
                "PrepaidAmount" => "BT-113",
                "PayableRoundingAmount" => "BT-114",
                _ => "BT-115",
            },
        )
    }

    /// BG-22's four required amounts, said when absent — whether the element
    /// or the whole `cac:LegalMonetaryTotal` is missing (`at` is then the
    /// document element).
    fn required_totals(
        &mut self,
        at: Node<'_, '_>,
        totals: Option<Node<'_, '_>>,
        inv: &mut Invoice,
    ) {
        for (what, label) in [
            ("LineExtensionAmount", "the sum of invoice line net amounts"),
            ("TaxExclusiveAmount", "the invoice total amount without VAT"),
            ("TaxInclusiveAmount", "the invoice total amount with VAT"),
            ("PayableAmount", "the amount due for payment"),
        ] {
            let el = totals.and_then(|t| kid(t, what));
            let value = match el {
                Some(e) if !own_text(e).is_empty() => self.opt_amt(e, what).unwrap_or_default(),
                _ => {
                    match totals {
                        Some(t) => self.missing(t, Self::total_term(what), label),
                        // The whole group is absent: its path is where it would be.
                        None => self.missing_at(
                            format!("{}/LegalMonetaryTotal", crate::xml::path_of(at)),
                            Self::total_term(what),
                            label,
                        ),
                    }
                    InvoiceAmount::default()
                }
            };
            let t = &mut inv.totals;
            match what {
                "LineExtensionAmount" => t.line_total = value,
                "TaxExclusiveAmount" => t.taxable_total = value,
                "TaxInclusiveAmount" => t.gross_total = value,
                _ => t.due = value,
            }
        }
    }

    fn totals(&mut self, n: Node<'_, '_>, inv: &mut Invoice) {
        let t = &mut inv.totals;
        for c in kids(n) {
            match name(c) {
                // Required: read by `required_totals`, so an absent one is said.
                "LineExtensionAmount"
                | "TaxExclusiveAmount"
                | "TaxInclusiveAmount"
                | "PayableAmount" => {}
                "AllowanceTotalAmount" => {
                    t.allowance_total = self.opt_amt(c, "AllowanceTotalAmount");
                }
                "ChargeTotalAmount" => t.charge_total = self.opt_amt(c, "ChargeTotalAmount"),
                "PrepaidAmount" => t.paid = self.opt_amt(c, "PrepaidAmount"),
                "PayableRoundingAmount" => t.rounding = self.opt_amt(c, "PayableRoundingAmount"),
                _ => self.unmapped.element(c),
            }
        }
    }

    /// One line or sub-line; `group` is its term path, `BG-25[0]` or
    /// `BG-25[0]/BG-DEX-01[1]`, passed in rather than counted, which would make
    /// a document quadratic.
    ///
    /// Which absent term is reported is [`crate::required::requirement`]'s
    /// call: no line rule holds beneath a sub-line, so a `cac:SubInvoiceLine`
    /// may leave BT-129, BT-130 and BG-29 out (the KoSIT validator accepts it).
    /// Present but empty is still refused there: UBL's schema requires a
    /// value wherever the element is. A refused value is held as a placeholder.
    fn line(&mut self, n: Node<'_, '_>, group: &str) -> InvoiceLine {
        let sub = name(n) == "SubInvoiceLine";
        let group = group.to_owned();
        let quantity_el = quantity_element(n);
        let id = text(n, "ID").unwrap_or_else(|| {
            self.missing(
                n,
                Term::new(&group, "BT-126"),
                "the invoice line identifier",
            );
            String::new()
        });
        let quantity = if text(n, quantity_el).is_some() {
            self.decimal(n, quantity_el, Term::new(&group, "BT-129"))
        } else {
            if sub && kid(n, quantity_el).is_some() {
                self.refused_on_sub_line(
                    n,
                    quantity_el,
                    Term::new(&group, "BT-129"),
                    "present without a value; the UBL schema requires a decimal",
                );
            } else {
                self.missing(n, Term::new(&group, "BT-129"), "the invoiced quantity");
            }
            None
        };
        // `cac:SubInvoiceLine` is UBL's `InvoiceLineType`, which has
        // `cbc:InvoicedQuantity` only; a credit note nests
        // `cac:SubCreditNoteLine`. The quantity is still read.
        if sub && quantity_el == "CreditedQuantity" && kid(n, quantity_el).is_some() {
            self.entries.push(
                Entry::new(
                    Kind::Schema,
                    format!("{}/CreditedQuantity", crate::xml::path_of(n)),
                    "a cac:SubInvoiceLine has cbc:InvoicedQuantity only; a credit note nests \
                     cac:SubCreditNoteLine",
                )
                .term(Term::new(&group, "BT-129").to_string()),
            );
        }
        let quantity = quantity.map_or(Quantity::ZERO, Quantity::new);
        let unit_code = if let Some(u) = kid(n, quantity_el)
            .and_then(|q| q.attribute("unitCode"))
            .map(str::trim)
            .filter(|u| !u.is_empty())
        {
            Code::new(u)
        } else {
            self.missing(
                n,
                Term::new(&group, "BT-130"),
                "the invoiced quantity unit of measure code",
            );
            Code::default()
        };
        let net_amount = self.required_amount(
            n,
            "LineExtensionAmount",
            Term::new(&group, "BT-131"),
            "the invoice line net amount",
        );
        if kid(n, "Price").is_none() {
            self.missing(n, Term::new(&group, "BT-146"), "the item net price");
        }
        // A sub-line's BG-DEX-06 is optional in the model (`BR-DEX-03` checks
        // it), so `requirement` reports BT-151 on a line only.
        if kid(n, "Item")
            .and_then(|i| kid(i, "ClassifiedTaxCategory"))
            .is_none()
        {
            self.missing(
                n,
                Term::new(&group, "BT-151"),
                "the invoiced item VAT category code",
            );
        }
        let mut l = InvoiceLine {
            id,
            note: text(n, "Note"),
            order_line_reference: None,
            accounting_reference: text(n, "AccountingCost"),
            object_identifier: None,
            quantity,
            unit_code,
            net_amount,
            period: None,
            allowances: vec![],
            charges: vec![],
            price: PriceDetails::default(),
            vat: LineVat::default(),
            item: Item::default(),
        };
        // CEN allows a line one of each; UBL allows several, and no rule counts a
        // sub-line's.
        for note in kids(n).filter(|c| name(*c) == "Note").skip(1) {
            self.entries
                .push(further(note, Term::new(&group, "BT-127")));
        }
        for c in kids(n) {
            match name(c) {
                "InvoicePeriod" if l.period.is_some() => {
                    self.unmapped.rest(c, &["StartDate", "EndDate"]);
                    further_group(
                        &mut self.entries,
                        c,
                        &[
                            ("StartDate", Term::new(&group, "BT-134")),
                            ("EndDate", Term::new(&group, "BT-135")),
                        ],
                    );
                }
                "InvoicePeriod" => {
                    self.unmapped.rest(c, &["StartDate", "EndDate"]);
                    l.period = Some(self.period(c, &group, ["BT-134", "BT-135"]));
                }
                "OrderLineReference" => {
                    self.unmapped.rest(c, &["LineID"]);
                    keep(
                        &mut self.entries,
                        &mut l.order_line_reference,
                        kid(c, "LineID"),
                        Term::new(&group, "BT-132"),
                        |id| crate::xml::text(id).map(DocumentReference::new),
                    );
                }
                "DocumentReference" => {
                    if text(c, "DocumentTypeCode").as_deref() == Some("130") {
                        self.unmapped.rest(c, &["ID", "DocumentTypeCode"]);
                        keep(
                            &mut self.entries,
                            &mut l.object_identifier,
                            kid(c, "ID"),
                            Term::new(&group, "BT-128"),
                            |id| Some(identifier(id)),
                        );
                    } else {
                        // BT-128 is the line's only document reference
                        // (`PEPPOL-EN16931-R101`); another is said, not dropped.
                        self.entries.push(crate::xml::other_line_document(
                            c,
                            "ID",
                            "DocumentTypeCode",
                            &group,
                        ));
                    }
                }
                "AllowanceCharge" => {
                    self.unmapped.rest(c, ALLOWANCE_CHARGE);
                    let is_charge = self.charge_indicator(
                        c,
                        &format!("{}/AllowanceCharge", name(n)),
                        Term::new(&group, &format!("BG-27[{}]", l.allowances.len())),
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
                    let reason = if is_charge { "BT-144" } else { "BT-139" };
                    self.one_reason(c, is_charge, Term::new(&sub, reason));
                    let a = LineAllowanceCharge {
                        amount: self.required_amount(
                            c,
                            "Amount",
                            Term::new(&sub, amount),
                            if is_charge {
                                "the line charge amount"
                            } else {
                                "the line allowance amount"
                            },
                        ),
                        base_amount: self.amount(c, "BaseAmount", Term::new(&sub, base)),
                        percentage: self
                            .decimal(c, "MultiplierFactorNumeric", Term::new(&sub, pct))
                            .map(Percentage::new),
                        reason: text(c, "AllowanceChargeReason"),
                        reason_code: code(c, "AllowanceChargeReasonCode"),
                    };
                    if is_charge {
                        l.charges.push(a);
                    } else {
                        l.allowances.push(a);
                    }
                }
                "Price" => l.price = self.price(c, &group, sub),
                "Item" => {
                    let (item, vat) = self.item(c, &group);
                    l.item = item;
                    l.vat = vat;
                }
                "ID" | "Note" | "LineExtensionAmount" | "AccountingCost" | "SubInvoiceLine" => {}
                read if read == quantity_el => {}
                _ => self.unmapped.element(c),
            }
        }
        l
    }

    /// What UBL's schema refuses in a sub-line although no rule requires the
    /// term there: a quantity element without a value, a `cac:Price` without
    /// `cbc:PriceAmount` (KoSIT answers 406).
    fn refused_on_sub_line(&mut self, at: Node<'_, '_>, element: &str, term: Term<'_>, why: &str) {
        self.entries.push(
            Entry::new(
                Kind::Malformed,
                format!("{}/{element}", crate::xml::path_of(at)),
                why.to_owned(),
            )
            .term(term.to_string()),
        );
    }

    /// `cac:SubInvoiceLine` children of the line or sub-line at `parent`,
    /// recursively — BG-DEX-01. Its quantity and price are `None` when the
    /// sub-line has no such element.
    fn sub_lines(&mut self, n: Node<'_, '_>, parent: &str) -> Vec<en16931::SubInvoiceLine> {
        kids(n)
            .filter(|c| name(*c) == "SubInvoiceLine")
            .enumerate()
            .map(|(i, c)| {
                let group = format!("{parent}/BG-DEX-01[{i}]");
                // `CreditNoteLineType` nests `cac:SubCreditNoteLine`, which no
                // authority binds; CEN's `UBL-CR-646` names this element there
                // too, so it is read, and the schema's refusal is said.
                if name(n) == "CreditNoteLine" {
                    self.entries.push(
                        Entry::new(
                            Kind::Schema,
                            crate::xml::path_of(c),
                            "a cac:CreditNoteLine nests cac:SubCreditNoteLine, not \
                             cac:SubInvoiceLine",
                        )
                        .term(group.clone()),
                    );
                }
                let stated_quantity = kid(c, quantity_element(c)).is_some();
                let stated_price = kid(c, "Price").is_some();
                // BG-DEX-06: `BR-DEX-03` requires exactly one, so two map to
                // `None` and the rule fires.
                let categories = kid(c, "Item").map_or(0, |i| {
                    kids(i)
                        .filter(|x| name(*x) == "ClassifiedTaxCategory")
                        .count()
                });
                let mut sub = en16931::SubInvoiceLine::from(self.line(c, &group));
                sub.quantity = sub.quantity.filter(|_| stated_quantity);
                sub.price = sub.price.filter(|_| stated_price);
                sub.vat = sub.vat.filter(|_| categories == 1);
                sub.children = self.sub_lines(c, &group);
                sub
            })
            .collect()
    }

    /// The price of a line, or of a sub-line when `sub` (see [`Self::line`]).
    fn price(&mut self, n: Node<'_, '_>, group: &str, sub: bool) -> PriceDetails {
        if text(n, "PriceAmount").is_none() {
            if sub {
                let why = if kid(n, "PriceAmount").is_some() {
                    "present without a value; the UBL schema requires a decimal"
                } else {
                    "missing; the UBL schema requires it in cac:Price"
                };
                self.refused_on_sub_line(n, "PriceAmount", Term::new(group, "BT-146"), why);
            } else {
                self.missing(n, Term::new(group, "BT-146"), "the item net price");
            }
        }
        let mut p = PriceDetails {
            net_price: self
                .unit_price(n, "PriceAmount", Term::new(group, "BT-146"))
                .unwrap_or_default(),
            price_discount: None,
            gross_price: None,
            base_quantity: self
                .decimal(n, "BaseQuantity", Term::new(group, "BT-149"))
                .map(Quantity::new),
            // An empty `unitCode` is an absent BT-150 (`PEPPOL-EN16931-R130`).
            base_quantity_code: kid(n, "BaseQuantity")
                .and_then(|q| q.attribute("unitCode"))
                .filter(|u| !u.trim().is_empty())
                .map(Code::new),
        };
        let mut discounted = false;
        for c in kids(n) {
            match name(c) {
                "AllowanceCharge" => {
                    self.unmapped
                        .rest(c, &["ChargeIndicator", "Amount", "BaseAmount"]);
                    // A price-level allowance: `Amount` is BT-147, `BaseAmount`
                    // BT-148. A price-level charge has no term in the model
                    // (`PEPPOL-EN16931-R044`) and is reported, not mapped.
                    let discount = Term::new(group, "BT-147");
                    if self.charge_indicator(c, "Price/AllowanceCharge", discount) {
                        self.entries.push(
                            Entry::new(
                                Kind::Malformed,
                                "Price/AllowanceCharge/ChargeIndicator",
                                "a price-level charge; BT-147 is a discount and EN 16931 has \
                                 no term for a price-level charge (R044)",
                            )
                            .term(discount.to_string())
                            .value("true"),
                        );
                        for amount in ["Amount", "BaseAmount"] {
                            if let Some(a) = kid(c, amount) {
                                self.unmapped.element(a);
                            }
                        }
                        continue;
                    }
                    // UBL allows several; BT-147 is one amount.
                    if discounted {
                        further_group(
                            &mut self.entries,
                            c,
                            &[
                                ("Amount", discount),
                                ("BaseAmount", Term::new(group, "BT-148")),
                            ],
                        );
                        continue;
                    }
                    discounted = true;
                    p.price_discount = self.unit_price(c, "Amount", discount);
                    p.gross_price = self.unit_price(c, "BaseAmount", Term::new(group, "BT-148"));
                }
                "PriceAmount" | "BaseQuantity" => {}
                _ => self.unmapped.element(c),
            }
        }
        p
    }

    fn item(&mut self, n: Node<'_, '_>, group: &str) -> (Item, LineVat) {
        let mut item = Item {
            name: text(n, "Name"),
            description: text(n, "Description"),
            seller_identifier: kid(n, "SellersItemIdentification").and_then(|i| text(i, "ID")),
            buyer_identifier: kid(n, "BuyersItemIdentification").and_then(|i| text(i, "ID")),
            standard_identifier: kid(n, "StandardItemIdentification")
                .and_then(|i| kid(i, "ID"))
                .map(identifier),
            classification_identifiers: vec![],
            origin_country: kid(n, "OriginCountry").and_then(|c| code(c, "IdentificationCode")),
            attributes: vec![],
        };
        for d in kids(n).filter(|c| name(*c) == "Description").skip(1) {
            self.entries.push(further(d, Term::new(group, "BT-154")));
        }
        // `BR-DEX-03` finds a sub-line without one, and `sub_lines` leaves it so.
        let undecided = n
            .parent_element()
            .is_some_and(|p| name(p) == "SubInvoiceLine")
            && kids(n)
                .filter(|c| name(*c) == "ClassifiedTaxCategory")
                .count()
                > 1;
        let mut vat = LineVat::default();
        let mut taxed = false;
        for c in kids(n) {
            match name(c) {
                "ClassifiedTaxCategory" if undecided => {
                    self.unmapped.rest(c, VAT_CATEGORY);
                    for (want, term) in [("ID", "BT-151"), ("Percent", "BT-152")] {
                        let Some(value) = text(c, want) else { continue };
                        self.entries.push(
                            Entry::new(
                                Kind::Unmapped,
                                format!("ClassifiedTaxCategory/{want}"),
                                "one of several VAT categories of a sub-line, which takes exactly \
                                 one; none is read",
                            )
                            .term(Term::new(group, term).to_string())
                            .value(value),
                        );
                    }
                }
                "ClassifiedTaxCategory" if taxed => {
                    self.unmapped.rest(c, VAT_CATEGORY);
                    further_group(
                        &mut self.entries,
                        c,
                        &[
                            ("ID", Term::new(group, "BT-151")),
                            ("Percent", Term::new(group, "BT-152")),
                        ],
                    );
                }
                "ClassifiedTaxCategory" => {
                    taxed = true;
                    vat = self.tax_category(
                        c,
                        Term::new(group, "BT-151"),
                        Term::new(group, "BT-152"),
                        VAT_CATEGORY,
                    );
                }
                "CommodityClassification" => {
                    self.unmapped.rest(c, &["ItemClassificationCode"]);
                    if let Some(icc) = kid(c, "ItemClassificationCode") {
                        // The scheme is `listID`, not `schemeID`, on this one.
                        let mut id = match icc.attribute("listID") {
                            Some(s) => Identifier::schemed(own_text(icc), s),
                            None => Identifier::new(own_text(icc)),
                        };
                        if let Some(v) = icc.attribute("listVersionID") {
                            id = id.with_scheme_version(v);
                        }
                        item.classification_identifiers.push(id);
                    }
                }
                "AdditionalItemProperty" => {
                    self.unmapped.rest(c, &["Name", "Value"]);
                    item.attributes.push(ItemAttribute {
                        name: text(c, "Name"),
                        value: text(c, "Value"),
                    });
                }
                "SellersItemIdentification"
                | "BuyersItemIdentification"
                | "StandardItemIdentification" => self.unmapped.rest(c, &["ID"]),
                "OriginCountry" => self.unmapped.rest(c, &["IdentificationCode"]),
                "Name" | "Description" => {}
                _ => self.unmapped.element(c),
            }
        }
        (item, vat)
    }

    fn additional_document(&mut self, n: Node<'_, '_>, inv: &mut Invoice) {
        // Document type code `130` is BT-18, the invoiced object identifier; `50`
        // in a credit note is BT-11. Everything else is BG-24.
        if text(n, "DocumentTypeCode").as_deref() == Some("130") {
            self.unmapped.rest(n, &["ID", "DocumentTypeCode"]);
            keep(
                &mut self.entries,
                &mut inv.object_identifier,
                kid(n, "ID"),
                Term::new("", "BT-18"),
                |id| Some(identifier(id)),
            );
            if text(n, "ID").is_none() {
                self.missing(n, Term::new("", "BT-18"), "the invoiced object identifier");
            }
            return;
        }
        // `<CreditNote>` has no `cac:ProjectReference`: both bindings put BT-11
        // here, under type code 50.
        if inv.kind == DocumentKind::CreditNote
            && text(n, "DocumentTypeCode").as_deref() == Some("50")
        {
            self.unmapped.rest(n, &["ID", "DocumentTypeCode"]);
            let project = text(n, "ID").map(DocumentReference::new);
            if inv.project_reference.is_none() {
                inv.project_reference = project;
            } else if let Some(further) = project {
                self.entries.push(
                    Entry::new(
                        Kind::Unmapped,
                        crate::xml::path_of(n),
                        "a further project reference; the first is read",
                    )
                    .term("BT-11")
                    .value(further.as_str()),
                );
            }
            return;
        }
        self.unmapped.rest(
            n,
            &[
                "ID",
                "DocumentTypeCode",
                "DocumentDescription",
                "Attachment",
            ],
        );
        if let Some(a) = kid(n, "Attachment") {
            self.unmapped
                .rest(a, &["EmbeddedDocumentBinaryObject", "ExternalReference"]);
            if let Some(e) = kid(a, "ExternalReference") {
                self.unmapped.rest(e, &["URI"]);
            }
        }
        let group = format!("BG-24[{}]", inv.attachments.len());
        // CEN's binding reads any other code as a supporting document and maps
        // no code there; it is said rather than dropped.
        if let Some(code) = text(n, "DocumentTypeCode") {
            self.entries.push(
                Entry::new(
                    Kind::Unmapped,
                    "AdditionalDocumentReference/DocumentTypeCode",
                    "a document type code on a supporting document (BG-24), which has no term \
                     for it; read as a supporting document, the code not mapped",
                )
                .term(group.clone())
                .value(code),
            );
        }
        if text(n, "ID").is_none() {
            self.missing(
                n,
                Term::new(&group, "BT-122"),
                "the supporting document reference",
            );
        }
        // An attachment without mime code or filename violates §6.5.11 and is
        // reported.
        let attachment = kid(n, "Attachment")
            .and_then(|a| kid(a, "EmbeddedDocumentBinaryObject"))
            .and_then(|b| {
                let bytes = match crate::xml::decode_base64(&own_text(b)) {
                    Ok(bytes) => bytes,
                    Err(e) => {
                        self.entries.push(
                            Entry::new(
                                Kind::Malformed,
                                "AdditionalDocumentReference/Attachment/EmbeddedDocumentBinaryObject",
                                e,
                            )
                            .term(format!("{group}/BT-125")),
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
                                "AdditionalDocumentReference/Attachment/EmbeddedDocumentBinaryObject",
                                e.to_string(),
                            )
                            .term(format!("{group}/BT-125")),
                        );
                        None
                    }
                }
            });
        let uri = kid(n, "Attachment")
            .and_then(|a| kid(a, "ExternalReference"))
            .and_then(|e| text(e, "URI"));
        inv.attachments.push(SupportingDocument {
            reference: text(n, "ID")
                .map_or_else(|| DocumentReference::new(""), DocumentReference::new),
            description: text(n, "DocumentDescription"),
            uri,
            attachment,
        });
    }
}

/// UBL embeds BT-21 in the note text as `#AAI#the text`.
fn read_note(raw: &str) -> InvoiceNote {
    if let Some(rest) = raw.strip_prefix('#')
        && let Some((subject, body)) = rest.split_once('#')
        && subject.len() == 3
    {
        return InvoiceNote {
            subject_code: Some(Code::new(subject)),
            note: non_empty(body.to_owned()),
        };
    }
    InvoiceNote {
        subject_code: None,
        note: non_empty(raw.to_owned()),
    }
}

#[cfg(test)]
mod tests {
    use super::xs_date;

    /// `xs:date` permits a time zone.
    #[test]
    fn a_ubl_date_may_carry_the_time_zone_xs_date_allows() {
        let expected = en16931::Date::parse("2026-07-31").ok();
        for spelling in [
            "2026-07-31",
            "2026-07-31Z",
            "2026-07-31+02:00",
            "2026-07-31-05:00",
            // Dropped, never applied.
            "2026-07-31+14:00",
            "  2026-07-31Z  ",
        ] {
            assert_eq!(xs_date(spelling), expected, "{spelling}");
        }
    }

    /// `cbc:ChargeIndicator` is `xs:boolean`, which has four lexical forms.
    #[test]
    fn a_charge_indicator_may_be_written_as_a_digit() {
        assert_eq!(super::xs_boolean("true"), Some(true));
        assert_eq!(super::xs_boolean("1"), Some(true));
        assert_eq!(super::xs_boolean("false"), Some(false));
        assert_eq!(super::xs_boolean("0"), Some(false));
        // `xs:boolean` is whitespace-collapsed.
        assert_eq!(super::xs_boolean("  true "), Some(true));
        // …and nothing else is a boolean. `None` is reported, never defaulted.
        for other in ["yes", "TRUE", "True", "2", "", "-1"] {
            assert_eq!(super::xs_boolean(other), None, "{other}");
        }
    }

    /// A malformed date still fails after zone-stripping.
    #[test]
    fn a_malformed_date_is_still_malformed() {
        for spelling in [
            "2026-13-01",          // no such month
            "2026-02-30",          // no such day
            "31/07/2026",          // not ISO at all
            "2026-07-31T00:00:00", // xs:dateTime, which cbc:IssueDate is not
            "2026-07-31+2:00",     // a zone, malformed
            "2026-07-31+99:99",    // no such offset
            "2026-07-31+14:30",    // beyond +14:00
            "2026-07-31+ab:cd",
            "2026-07-31QQ",
            "",
        ] {
            assert_eq!(xs_date(spelling), None, "{spelling}");
        }
    }
}
