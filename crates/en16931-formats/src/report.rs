//! What happened to a document, typed and in layers.
//!
//! * An [`Entry`] is one thing a reader, the container or a writer reports
//!   about the document: an unmapped element, a malformed value, a duplicate,
//!   a dropped term. It carries a syntax path and may cite an artefact rule
//!   (`UBL-CR-646`, `CII-SR-475`); unlike a [`Finding`](en16931::Finding) it is
//!   never counted as a failed business rule.
//! * A [`Report`] has four layers (container, syntax, schema, semantic), each
//!   [`Valid`](Validity::Valid), [`Invalid`](Validity::Invalid) or
//!   [`Skipped`](Validity::Skipped), under a header identifying the document
//!   and the rule set.
//!
//! `Display` on [`Entry`] and [`Report`] is the text rendering the command-line
//! tool prints:
//!
//! ```text
//! malformed    CrossIndustryInvoice/…/ChargeIndicator/Indicator (BG-20[0]) = "yes" — not an xs:boolean [hint: the value must be `true` or `false`]
//! ```

use core::fmt;
use std::collections::{HashMap, HashSet};

use en16931::fmt::Escaped;
pub use en16931::validation::MAX_PER_GROUP;
use en16931::{Severity, ValidationReport};

/// What an [`Entry`] is about.
///
/// [`Dropped`](Self::Dropped) and [`Derived`](Self::Derived) come from writing,
/// [`Schema`](Self::Schema) and [`Prohibited`](Self::Prohibited) from both, the
/// others from reading. Each kind has one [`level`](Kind::level).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "camelCase"))]
pub enum Kind {
    /// An element or attribute the reader does not map: outside the EN 16931
    /// subset, another CIUS's addition, an extension the declared profile does
    /// not define, or a further value of a term the model holds once.
    Unmapped,
    /// A value present and not representable in the model — `123` as a date,
    /// `yes` as a boolean, a code outside the binding's list. The term is left
    /// absent.
    Malformed,
    /// A required element that is absent or empty. Where the model's field
    /// cannot be absent it holds a placeholder (zero, an empty code), which is
    /// not the document's value.
    Missing,
    /// A second or later occurrence of an element the syntax allows once. The
    /// first occurrence is read; this one is not.
    Duplicate,
    /// As [`Duplicate`](Self::Duplicate), where the rule allowing it once is one
    /// CEN publishes as a warning (`CII-SR-475`: a second `ram:Name` in one
    /// BG-24). The first occurrence is read; the layer stays valid.
    Repeated,
    /// A breach of the schema or a syntax rule that is not a duplicate: an
    /// element out of place, absent or blank, a spelling the schema does not
    /// admit, or (writing) a required element the model lacks.
    Schema,
    /// The bytes could not be read as an invoice at all — not well-formed, an
    /// encoding refused, nested too deep, a PDF refused.
    Unreadable,
    /// A hybrid PDF whose metadata disagrees with its payload in a way that does
    /// not change what the document declares (filename, relationship, XMP).
    Container,
    /// The document declares two different things: the PDF's XMP profile and the
    /// payload's BT-24 disagree.
    Ambiguous,
    /// A term the target document has no place for.
    Dropped,
    /// What CEN's syntax rules fence out of the EN 16931 subset:
    /// an element a writer leaves out, an attribute a reader does not read.
    Prohibited,
    /// A value the writer derived because the syntax requires one and the model
    /// had none.
    Derived,
}

impl Kind {
    /// How much an entry of this kind matters.
    ///
    /// `Fatal` kinds make their layer [`Invalid`](Validity::Invalid).
    /// `Unmapped` is information — a document may carry what this crate does not
    /// map — and never invalidates.
    #[must_use]
    pub const fn level(self) -> Severity {
        match self {
            Self::Unmapped | Self::Derived => Severity::Info,
            Self::Repeated | Self::Container | Self::Dropped | Self::Prohibited => {
                Severity::Warning
            }
            Self::Malformed
            | Self::Missing
            | Self::Duplicate
            | Self::Schema
            | Self::Unreadable
            | Self::Ambiguous => Severity::Fatal,
        }
    }

    /// See [`Entry::is_loss`].
    pub(crate) const fn is_loss(self) -> bool {
        matches!(
            self,
            Self::Unmapped
                | Self::Malformed
                | Self::Missing
                | Self::Duplicate
                | Self::Repeated
                | Self::Dropped
                | Self::Prohibited
        )
    }

    /// The word the text rendering leads with.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Unmapped => "unmapped",
            Self::Malformed => "malformed",
            Self::Missing => "missing",
            Self::Duplicate => "duplicate",
            Self::Repeated => "repeated",
            Self::Schema => "schema",
            Self::Unreadable => "unreadable",
            Self::Container => "container",
            Self::Ambiguous => "ambiguous",
            Self::Dropped => "dropped",
            Self::Prohibited => "prohibited",
            Self::Derived => "derived",
        }
    }
}

impl fmt::Display for Kind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        en16931::fmt::padded(f, self.as_str())
    }
}

/// One thing a reader, the container or a writer has to say about a document.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "camelCase"))]
pub struct Entry {
    /// What kind of thing it is.
    pub kind: Kind,
    /// Where, as a syntax path: `Invoice/cac:Delivery`, `TradeParty/Foo`.
    /// A reader's path is the chain of local names it was walking.
    pub path: String,
    /// The business term or group, when the binding knows it — `BT-8`,
    /// `BG-25[2]/BT-147`.
    pub term: Option<String>,
    /// The value as the document carries it, when there is one.
    pub value: Option<String>,
    /// The artefact rule this entry cites, when one exists — `UBL-CR-646`,
    /// `CII-SR-475`, or a business rule whose assertion the syntax alone fails
    /// (`BR-47` on a tax category that is not VAT).
    pub rule: Option<String>,
    /// The binding's statement of what happened and why.
    pub message: String,
    /// What to do about it, where this crate knows. Advice; it never changes a
    /// verdict.
    pub hint: Option<String>,
}

impl Entry {
    /// An entry with only a kind, a path and a statement.
    #[must_use]
    pub fn new(kind: Kind, path: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            kind,
            path: path.into(),
            term: None,
            value: None,
            rule: None,
            message: message.into(),
            hint: None,
        }
    }

    /// With the business term.
    #[must_use]
    pub fn term(mut self, term: impl Into<String>) -> Self {
        self.term = Some(term.into());
        self
    }

    /// With the value as the document carries it.
    #[must_use]
    pub fn value(mut self, value: impl Into<String>) -> Self {
        self.value = Some(value.into());
        self
    }

    /// With the artefact rule it cites.
    #[must_use]
    pub fn rule(mut self, rule: impl Into<String>) -> Self {
        self.rule = Some(rule.into());
        self
    }

    /// With a hint.
    #[must_use]
    pub fn hint(mut self, hint: impl Into<String>) -> Self {
        self.hint = Some(hint.into());
        self
    }

    /// How much it matters — [`Kind::level`].
    #[must_use]
    pub fn level(&self) -> Severity {
        self.kind.level()
    }

    /// Whether this entry means document content did not reach the other side
    /// of a conversion: an element not mapped, a value not held, a duplicate not
    /// read, a term the target cannot or may not carry, or a required term the
    /// source lacks, whose placeholder would be written as the document's value.
    #[must_use]
    pub fn is_loss(&self) -> bool {
        self.kind.is_loss()
    }
}

impl fmt::Display for Entry {
    /// `kind         path (term) = "value" — message [rule] [hint: …]`
    ///
    /// The kind is padded to a column; optional parts appear only when present.
    /// Always one line: the document's text is escaped.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:<12} {}", self.kind, Escaped(&self.path))?;
        if let Some(t) = &self.term {
            write!(f, " ({})", Escaped(t))?;
        }
        if let Some(v) = &self.value {
            write!(f, " = {v:?}")?;
        }
        write!(f, " — {}", Escaped(&self.message))?;
        if let Some(r) = &self.rule {
            write!(f, " [{}]", Escaped(r))?;
        }
        if let Some(h) = &self.hint {
            write!(f, " [hint: {}]", Escaped(h))?;
        }
        Ok(())
    }
}

/// The most entries of one [`Kind`] kept that cite no rule. Such entries are
/// grouped by path, and a document can have as many paths as elements.
pub const MAX_WITHOUT_RULE: usize = 1000;

/// What a reader or writer reported, in order: the first [`MAX_PER_GROUP`]
/// entries of each kind and rule, or kind and path where no rule is cited, and
/// at most [`MAX_WITHOUT_RULE`] of a kind without a rule. The rest is counted
/// ([`omitted`](Self::omitted)), never dropped unsaid.
///
/// A slice of the entries kept. The first entry of a kind and rule always is, so
/// whether a layer is valid, or a conversion loses something, never depends on an
/// omitted one.
///
/// ```
/// use en16931_formats::report::{Entries, Entry, Kind};
///
/// let all: Entries = (0..250)
///     .map(|_| Entry::new(Kind::Duplicate, "Invoice/ID", "a second one"))
///     .collect();
/// assert_eq!((all.len(), all.total()), (100, 250));
/// assert_eq!(
///     all.omitted()[0].to_string(),
///     "duplicate    … and 150 more at Invoice/ID"
/// );
/// ```
#[derive(Debug, Clone, PartialEq, Eq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "camelCase"))]
pub struct Entries {
    pub(crate) kept: Vec<Entry>,
    pub(crate) omitted: Vec<Omitted>,
}

impl Entries {
    /// What was left out, by group.
    #[must_use]
    pub fn omitted(&self) -> &[Omitted] {
        &self.omitted
    }

    /// How many entries there were, the omitted ones included.
    #[must_use]
    pub fn total(&self) -> usize {
        self.kept.len() + self.omitted.iter().map(|o| o.count).sum::<usize>()
    }

    /// The entries for which `keep` holds, given the rule and whether KoSIT's
    /// configuration treats it otherwise there ([`kosit_differs`]). An omitted
    /// group shares both, so it is in or out as a whole.
    #[cfg(any(feature = "ubl", feature = "cii"))]
    pub(crate) fn under(&self, keep: impl Fn(Option<&str>, bool) -> bool) -> Self {
        let kept = self.kept.iter();
        let omitted = self.omitted.iter();
        Self {
            kept: kept
                .filter(|e| keep(e.rule.as_deref(), kosit_differs(e)))
                .cloned()
                .collect(),
            omitted: omitted
                .filter(|o| keep(o.rule.as_deref(), o.kosit_differs))
                .map(|o| Omitted {
                    kosit_differs: false,
                    ..o.clone()
                })
                .collect(),
        }
    }

    /// These, then `more`, whose groups are others.
    #[cfg(any(feature = "ubl", feature = "cii"))]
    pub(crate) fn and(mut self, more: Self) -> Self {
        self.kept.extend(more.kept);
        self.omitted.extend(more.omitted);
        self
    }

    /// Those of a kind for which `keep` holds.
    #[cfg(any(feature = "ubl", feature = "cii"))]
    pub(crate) fn of_kind(&self, keep: impl Fn(Kind) -> bool) -> Self {
        let kept = self.kept.iter().filter(|e| keep(e.kind));
        let omitted = self.omitted.iter().filter(|o| keep(o.kind));
        Self {
            kept: kept.cloned().collect(),
            omitted: omitted.cloned().collect(),
        }
    }
}

impl core::ops::Deref for Entries {
    type Target = [Entry];

    fn deref(&self) -> &[Entry] {
        &self.kept
    }
}

impl<'a> IntoIterator for &'a Entries {
    type Item = &'a Entry;
    type IntoIter = core::slice::Iter<'a, Entry>;

    fn into_iter(self) -> Self::IntoIter {
        self.kept.iter()
    }
}

impl FromIterator<Entry> for Entries {
    fn from_iter<I: IntoIterator<Item = Entry>>(entries: I) -> Self {
        let mut out = Collector::default();
        out.extend(entries);
        out.finish()
    }
}

/// Entries of one group beyond those a report keeps ([`Entries`]).
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "camelCase"))]
pub struct Omitted {
    /// Their kind.
    pub kind: Kind,
    /// The artefact rule all of them cite.
    pub rule: Option<String>,
    /// The path all of them are at, when they cite no rule. `None` beside no
    /// `rule`: the rest of the kind, at further paths.
    pub path: Option<String>,
    /// How many.
    pub count: usize,
    #[cfg_attr(feature = "serde", serde(skip))]
    kosit_differs: bool,
}

impl fmt::Display for Omitted {
    /// `duplicate    … and 9900 more [UBL-SR-02]`, `… at Invoice/ID`, or `… at
    /// further paths`.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:<12} … and {} more ", self.kind, self.count)?;
        match (&self.rule, &self.path) {
            (Some(rule), _) => write!(f, "[{}]", Escaped(rule)),
            (None, Some(path)) => write!(f, "at {}", Escaped(path)),
            (None, None) => f.write_str("at further paths"),
        }
    }
}

/// Whether KoSIT's configuration treats `e`'s rule otherwise than its authority
/// does, at this place:
///
/// * its UBL form of Peppol's `R008` lets the `cbc:ID` UBL requires beside BT-14
///   be empty;
/// * its older CEN artefact reaches `CII-DT-015` to `-030` on the header's
///   supporting documents (BG-24, BT-17, BT-18), where `CII-SR-475` shadows them
///   in CEN's own.
fn kosit_differs(e: &Entry) -> bool {
    e.rule.as_deref().is_some_and(|rule| {
        (rule == "PEPPOL-EN16931-R008" && e.path.ends_with("/OrderReference/ID"))
            || (("CII-DT-015"..="CII-DT-030").contains(&rule)
                && e.path
                    .contains("/ApplicableHeaderTradeAgreement/AdditionalReferencedDocument/"))
    })
}

/// The first of `names` joined, and how many of `total` they leave out: a
/// sentence names what a person reads, the report has the rest.
pub(crate) fn list(total: usize, separator: &str, names: impl Iterator<Item = String>) -> String {
    const NAMED: usize = 20;
    let mut out: Vec<String> = names.take(NAMED).collect();
    if total > out.len() {
        out.push(format!("and {} more", total - out.len()));
    }
    out.join(separator)
}

/// Builds [`Entries`], counting as entries come: a report cut at the end would
/// have needed the memory first.
#[derive(Debug, Default)]
pub(crate) struct Collector {
    out: Entries,
    groups: HashMap<Group, Seen>,
    /// How many entries without a rule are kept, by kind.
    without_rule: HashMap<Kind, usize>,
    /// Where a fatal entry was pushed, by [`tail`].
    fatal_at: HashSet<String>,
}

/// What [`Entries`] bounds together. `path` only where `rule` is `None`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct Group {
    kind: Kind,
    rule: Option<String>,
    path: Option<String>,
    kosit_differs: bool,
}

#[derive(Debug, Default)]
struct Seen {
    kept: usize,
    /// Its index in [`Entries::omitted`].
    omitted: Option<usize>,
}

impl Collector {
    pub(crate) fn push(&mut self, e: Entry) {
        if e.level() == Severity::Fatal {
            self.fatal_at.insert(tail(&e.path));
        }
        self.keep(e);
    }

    /// [`push`](Self::push), unless a fatal entry pushed there names the fault
    /// already: one fault, one entry. A warning reports no fault and stands.
    #[cfg(any(feature = "ubl", feature = "cii"))]
    pub(crate) fn push_unsaid(&mut self, e: Entry) {
        if e.level() != Severity::Fatal || !self.fatal_at.contains(&tail(&e.path)) {
            self.keep(e);
        }
    }

    /// Keep `e`, or count it.
    fn keep(&mut self, e: Entry) {
        let mut group = Group {
            kind: e.kind,
            rule: e.rule.clone(),
            path: e.rule.is_none().then(|| e.path.clone()),
            kosit_differs: kosit_differs(&e),
        };
        let without_rule = self.without_rule.entry(e.kind).or_default();
        let full = e.rule.is_none() && *without_rule >= MAX_WITHOUT_RULE;
        if full && !self.groups.contains_key(&group) {
            group.path = None;
        }
        let seen = self.groups.entry(group.clone()).or_default();
        if seen.kept < MAX_PER_GROUP && !full {
            seen.kept += 1;
            *without_rule += usize::from(e.rule.is_none());
            self.out.kept.push(e);
            return;
        }
        let at = *seen.omitted.get_or_insert_with(|| {
            self.out.omitted.push(Omitted {
                kind: group.kind,
                rule: group.rule,
                path: group.path,
                count: 0,
                kosit_differs: group.kosit_differs,
            });
            self.out.omitted.len() - 1
        });
        self.out.omitted[at].count += 1;
    }

    pub(crate) fn finish(self) -> Entries {
        self.out
    }
}

/// The last two segments of a path, the readers' own form, without an attribute.
fn tail(path: &str) -> String {
    let path = path.split_once("/@").map_or(path, |(element, _)| element);
    let cut = path.rmatch_indices('/').nth(1).map_or(0, |(i, _)| i + 1);
    path[cut..].to_owned()
}

impl Extend<Entry> for Collector {
    fn extend<I: IntoIterator<Item = Entry>>(&mut self, entries: I) {
        entries.into_iter().for_each(|e| self.push(e));
    }
}

/// Whether a layer passed.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "camelCase"))]
pub enum Validity {
    /// Nothing in the layer is fatal.
    Valid,
    /// At least one entry or finding in the layer is fatal.
    Invalid,
    /// The layer did not run, and why — a layer below it failed, or there is
    /// nothing for it to check.
    Skipped(String),
}

impl Validity {
    /// `Invalid` when any of `levels` is fatal, `Valid` otherwise.
    fn of(mut levels: impl Iterator<Item = Severity>) -> Self {
        if levels.any(|l| l == Severity::Fatal) {
            Self::Invalid
        } else {
            Self::Valid
        }
    }
}

impl fmt::Display for Validity {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Valid => f.write_str("valid"),
            Self::Invalid => f.write_str("INVALID"),
            Self::Skipped(why) => write!(f, "skipped ({why})"),
        }
    }
}

/// One of the container, syntax and schema layers.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "camelCase"))]
pub struct Layer {
    /// Whether it passed.
    pub validity: Validity,
    /// What it has to say, in the order reported.
    pub entries: Entries,
}

impl Layer {
    /// A layer whose validity follows from its entries.
    #[must_use]
    pub fn of(entries: impl IntoIterator<Item = Entry>) -> Self {
        Self::from(entries.into_iter().collect::<Entries>())
    }

    /// A layer that did not run.
    #[must_use]
    pub fn skipped(why: impl Into<String>) -> Self {
        Self {
            validity: Validity::Skipped(why.into()),
            entries: Entries::default(),
        }
    }
}

impl From<Entries> for Layer {
    fn from(entries: Entries) -> Self {
        Self {
            validity: Validity::of(entries.iter().map(Entry::level)),
            entries,
        }
    }
}

/// The semantic layer: the business rules of a profile.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "camelCase"))]
pub struct Semantic {
    /// Whether it passed.
    pub validity: Validity,
    /// The validation report, when the rules ran.
    pub report: Option<ValidationReport>,
}

/// Which document a report is about — what a person looks for first.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "camelCase"))]
pub struct Identity {
    /// BT-27, the seller's name.
    pub seller: Option<String>,
    /// BT-1, the invoice number.
    pub number: Option<String>,
    /// BT-2, the issue date, `YYYY-MM-DD`.
    pub issue_date: Option<String>,
}

impl Identity {
    /// The three terms, read off a model.
    #[must_use]
    pub fn of(invoice: &en16931::Invoice) -> Self {
        Self {
            seller: invoice.seller.name.clone(),
            number: invoice.number.clone(),
            issue_date: invoice.issue_date.map(|d| d.to_string()),
        }
    }
}

/// The rule set a report was checked against.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "camelCase"))]
pub struct RuleSet {
    /// The profile's id — `XRechnung 3.0`.
    pub profile: String,
    /// Its BT-24 identifier.
    pub specification_id: String,
    /// The authority releases its rules were verified against —
    /// `CEN validation-1.3.17`.
    pub artefacts: Vec<String>,
    /// Core rules the profile does not run, so that "no fatal finding" is not
    /// read as "every rule passed". Non-empty for ZUGFeRD MINIMUM and BASIC WL,
    /// and for EXTENDED, whose authority replaces some.
    pub left_out: Vec<String>,
}

impl RuleSet {
    /// The rule set of a profile.
    #[must_use]
    pub fn of(p: &en16931::Profile) -> Self {
        Self {
            profile: p.id.to_owned(),
            specification_id: p.specification_id.to_owned(),
            artefacts: p.artefacts.iter().map(ToString::to_string).collect(),
            left_out: p.left_out().into_iter().map(str::to_owned).collect(),
        }
    }
}

/// A received document, in four layers.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "camelCase"))]
pub struct Report {
    /// Which document — seller, number, date.
    pub identity: Identity,
    /// Which rule set the semantic layer ran, when one did.
    pub rule_set: Option<RuleSet>,
    /// The PDF around the payload, for a hybrid document.
    pub container: Layer,
    /// Reading the syntax: unreadable bytes, unmapped elements, malformed values.
    pub syntax: Layer,
    /// What this crate checks of the schema and the syntax rules: the place,
    /// presence and repetition of elements, and blank values. Not full XSD
    /// validation.
    pub schema: Layer,
    /// The business rules.
    pub semantic: Semantic,
}

impl Report {
    /// The most severe level of anything in the report — entries and findings —
    /// or `None` for a report with nothing in it.
    #[must_use]
    pub fn most_severe(&self) -> Option<Severity> {
        let entries = self.entries().map(Entry::level);
        let findings = self
            .semantic
            .report
            .iter()
            .flat_map(|r| r.findings().iter().map(|f| f.severity));
        // `Severity` orders most severe first.
        entries.chain(findings).min()
    }

    /// Whether no layer is invalid.
    #[must_use]
    pub fn is_valid(&self) -> bool {
        [
            &self.container.validity,
            &self.syntax.validity,
            &self.schema.validity,
            &self.semantic.validity,
        ]
        .iter()
        .all(|v| **v != Validity::Invalid)
    }

    /// The entries of the three document layers, container first.
    pub fn entries(&self) -> impl Iterator<Item = &Entry> {
        self.document_layers().into_iter().flat_map(|l| &l.entries)
    }

    /// What the three document layers left out, container first.
    pub fn omitted(&self) -> impl Iterator<Item = &Omitted> {
        let layers = self.document_layers().into_iter();
        layers.flat_map(|l| l.entries.omitted())
    }

    fn document_layers(&self) -> [&Layer; 3] {
        [&self.container, &self.syntax, &self.schema]
    }
}

impl fmt::Display for Report {
    /// The header — document, rule set, most severe level — then each layer
    /// with its validity and what it holds, then the findings.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let or_absent = |v: &Option<String>| match v {
            Some(v) => Escaped(v).to_string(),
            None => "(absent)".to_owned(),
        };
        writeln!(
            f,
            "document: {} — invoice {} of {}",
            or_absent(&self.identity.seller),
            or_absent(&self.identity.number),
            or_absent(&self.identity.issue_date)
        )?;
        match &self.rule_set {
            Some(rs) => {
                write!(f, "rule set: {} ({})", rs.profile, rs.artefacts.join(", "))?;
                if !rs.left_out.is_empty() {
                    // `left_out` has the ids; a line of hundreds helps nobody.
                    write!(
                        f,
                        " — {} core rule(s) not in this profile",
                        rs.left_out.len()
                    )?;
                }
                writeln!(f)?;
            }
            None => writeln!(f, "rule set: none ran")?,
        }
        match self.most_severe() {
            Some(level) => writeln!(f, "most severe: {level}")?,
            None => writeln!(f, "most severe: nothing to report")?,
        }
        for (name, layer) in [
            ("container", &self.container),
            ("syntax", &self.syntax),
            ("schema", &self.schema),
        ] {
            writeln!(f, "{name:<10} {}", layer.validity)?;
            for e in &layer.entries {
                writeln!(f, "  {e}")?;
            }
            for o in layer.entries.omitted() {
                writeln!(f, "  {o}")?;
            }
        }
        write!(f, "{:<10} {}", "semantic", self.semantic.validity)?;
        if let Some(r) = &self.semantic.report {
            for line in r.to_string().lines() {
                write!(f, "\n  {line}")?;
            }
        }
        Ok(())
    }
}

// ── The interchange shape ────────────────────────────────────────────────────

impl Entry {
    /// This entry in `en16931`'s syntax-neutral interchange shape.
    #[must_use]
    pub fn to_interchange(&self) -> en16931::report::DocumentEntry {
        en16931::report::DocumentEntry {
            kind: self.kind.as_str().to_owned(),
            level: self.level_name().into(),
            path: self.path.clone(),
            term: self.term.clone(),
            value: self.value.clone(),
            rule: self.rule.clone(),
            message: self.message.clone(),
            hint: self.hint.clone(),
        }
    }

    const fn level_name(&self) -> &'static str {
        en16931::report::severity_name(self.kind.level())
    }
}

impl Validity {
    /// `valid`, `invalid` or `skipped`, and the reason for `skipped`.
    fn to_interchange(&self) -> (&'static str, Option<String>) {
        match self {
            Self::Valid => ("valid", None),
            Self::Invalid => ("invalid", None),
            Self::Skipped(why) => ("skipped", Some(why.clone())),
        }
    }
}

/// One named layer in the interchange shape.
pub(crate) fn interchange_layer(
    name: &'static str,
    validity: &Validity,
    entries: &Entries,
) -> en16931::report::Layer {
    let (word, reason) = validity.to_interchange();
    en16931::report::Layer {
        name: name.into(),
        validity: word.into(),
        reason,
        entries: entries.iter().map(Entry::to_interchange).collect(),
        omitted: entries
            .omitted()
            .iter()
            .map(|o| en16931::report::Omitted {
                kind: Some(o.kind.as_str().to_owned()),
                level: en16931::report::severity_name(o.kind.level()).into(),
                rule: o.rule.clone(),
                path: o.path.clone(),
                count: o.count,
            })
            .collect(),
    }
}

impl Report {
    /// This report in `en16931`'s interchange shape
    /// ([`en16931::report::SCHEMA`]): the findings as
    /// [`en16931::report::Report::of`] gives them, and beside them the four
    /// layers, the document's identity and the rules left out.
    #[must_use]
    pub fn to_interchange(&self) -> en16931::report::Report {
        let mut out = self.semantic.report.as_ref().map_or_else(
            en16931::report::Report::unchecked,
            en16931::report::Report::of,
        );
        out.valid = self.is_valid();
        out.identity = Some(en16931::report::Identity {
            seller: self.identity.seller.clone(),
            number: self.identity.number.clone(),
            issue_date: self.identity.issue_date.clone(),
        });
        if let Some(rs) = &self.rule_set {
            out.profile.get_or_insert_with(|| rs.profile.clone());
            out.left_out.clone_from(&rs.left_out);
        }
        out.layers = vec![
            interchange_layer(
                "container",
                &self.container.validity,
                &self.container.entries,
            ),
            interchange_layer("syntax", &self.syntax.validity, &self.syntax.entries),
            interchange_layer("schema", &self.schema.validity, &self.schema.entries),
            interchange_layer("semantic", &self.semantic.validity, &Entries::default()),
        ];
        out
    }
}

/// Build a [`Semantic`] layer from a validation report.
#[cfg(any(feature = "ubl", feature = "cii"))]
pub(crate) fn semantic(report: ValidationReport) -> Semantic {
    Semantic {
        validity: if report.is_valid() {
            Validity::Valid
        } else {
            Validity::Invalid
        },
        report: Some(report),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(kind: Kind, paths: impl Iterator<Item = String>) -> Vec<Entry> {
        paths.map(|p| Entry::new(kind, p, "")).collect()
    }

    /// A document can have as many paths as elements; past a number of them the
    /// rest is one group. The other kinds are kept whatever came before.
    #[test]
    fn a_flood_of_paths_is_bounded_and_hides_no_other_kind() {
        let paths = (0..3000).map(|i| format!("Invoice/x{i}"));
        let mut all = at(Kind::Unmapped, paths);
        all.extend(at(Kind::Duplicate, ["Invoice/ID".to_owned()].into_iter()));
        let entries: Entries = all.into_iter().collect();
        assert_eq!(entries.total(), 3001);
        assert_eq!(entries.len(), MAX_WITHOUT_RULE + 1);
        let [rest] = entries.omitted() else {
            panic!("{:?}", entries.omitted());
        };
        assert_eq!(rest.count, 2000);
        assert_eq!(
            rest.to_string(),
            "unmapped     … and 2000 more at further paths"
        );
        assert_eq!(Layer::from(entries).validity, Validity::Invalid);
    }

    /// A rule judged by place is counted by place, so that a profile leaves out
    /// exactly its own share of what was not kept.
    #[cfg(any(feature = "ubl", feature = "cii"))]
    #[test]
    fn what_kosit_judges_otherwise_is_counted_apart() {
        let entry = |path: &str| Entry::new(Kind::Schema, path, "").rule("CII-DT-016");
        let header = "X/ApplicableHeaderTradeAgreement/AdditionalReferencedDocument/StatusCode";
        let entries: Entries = (0..300)
            .map(|i| entry(if i % 3 == 0 { header } else { "X/Y/StatusCode" }))
            .chain([entry(header)])
            .collect();
        assert_eq!(entries.under(|_, differs| differs).total(), 101);
        assert_eq!(entries.under(|_, differs| !differs).total(), 200);
        assert_eq!(entries.under(|_, _| true).total(), 301);
    }

    #[test]
    fn a_sentence_names_the_first_and_counts_the_rest() {
        let names = |n: usize| (0..n).map(|i| i.to_string());
        assert_eq!(list(3, ", ", names(3)), "0, 1, 2");
        assert!(list(500, ", ", names(100)).ends_with("19, and 480 more"));
    }
}
