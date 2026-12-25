//! The XML both bindings share: reading (bytes to a parsed tree, one set of
//! helpers, duplicates found and cut) and writing (a document tree that
//! serialises itself into schema order).
//!
//! The writer emits in any order; [`Xml::finish`] sorts each level by the
//! generated tables ([`crate::ubl::order`], [`crate::cii::order`]) and checks
//! every element path against the prohibitions. Anything removed is reported,
//! all into one list:
//!
//! | | |
//! |---|---|
//! | the sequence tables | an element the target document has no place for |
//! | the prohibitions | an element CEN fences out of the EN 16931 subset |
//! | [`Xml::note`] | what only the writer knows, e.g. CII's BT-147 without a gross price |

use core::fmt::Write as _;
use std::borrow::Cow;

use crate::report::{Collector, Entries, Entry, Kind};

// ── Decoding ──────────────────────────────────────────────────────────────────

/// The text of an XML document, from its bytes.
///
/// XML 1.0 (§4.3.3) obliges a processor to read **UTF-8 and UTF-16**, and
/// requires UTF-16 to begin with a byte-order mark. So:
///
/// | Bytes begin with | Read as |
/// |---|---|
/// | `EF BB BF` | UTF-8, the mark dropped |
/// | `FF FE` / `FE FF` | UTF-16 LE / BE, the mark dropped |
/// | anything else | UTF-8 |
///
/// The XML declaration's `encoding`, when present, must name the family that
/// was found; a contradicting mark is refused. Every other encoding
/// (`ISO-8859-1`, `windows-1252`) is refused by name.
pub(crate) fn decode(bytes: &[u8]) -> Result<Cow<'_, str>, crate::Error> {
    let refuse = |found: &str| crate::Error::Encoding {
        found: found.to_owned(),
    };
    let (text, family): (Cow<'_, str>, &str) =
        if let Some(rest) = bytes.strip_prefix(b"\xEF\xBB\xBF") {
            (
                Cow::Borrowed(core::str::from_utf8(rest).map_err(|_| refuse("invalid UTF-8"))?),
                "UTF-8",
            )
        } else if let Some(rest) = bytes.strip_prefix(b"\xFF\xFE") {
            (Cow::Owned(utf16(rest, u16::from_le_bytes)?), "UTF-16")
        } else if let Some(rest) = bytes.strip_prefix(b"\xFE\xFF") {
            (Cow::Owned(utf16(rest, u16::from_be_bytes)?), "UTF-16")
        } else if bytes.starts_with(b"<\0") || bytes.starts_with(b"\0<") {
            return Err(refuse("UTF-16 without a byte-order mark"));
        } else {
            (
                Cow::Borrowed(core::str::from_utf8(bytes).map_err(|_| refuse("invalid UTF-8"))?),
                "UTF-8",
            )
        };
    if let Some(declared) = declared_encoding(&text)
        && !declared.eq_ignore_ascii_case(family)
    {
        return Err(refuse(declared));
    }
    Ok(text)
}

/// UTF-16 code units to a `String`, refusing an unpaired surrogate or an odd
/// byte count rather than replacing it.
fn utf16(bytes: &[u8], unit: fn([u8; 2]) -> u16) -> Result<String, crate::Error> {
    if !bytes.len().is_multiple_of(2) {
        return Err(crate::Error::Encoding {
            found: "invalid UTF-16".to_owned(),
        });
    }
    char::decode_utf16(bytes.as_chunks::<2>().0.iter().map(|c| unit(*c)))
        .collect::<Result<String, _>>()
        .map_err(|_| crate::Error::Encoding {
            found: "invalid UTF-16".to_owned(),
        })
}

/// The `encoding` pseudo-attribute of the XML declaration, if there is one.
fn declared_encoding(text: &str) -> Option<&str> {
    let decl = text.strip_prefix("<?xml")?;
    let decl = &decl[..decl.find("?>")?];
    let at = decl.find("encoding")?;
    let rest = decl[at + "encoding".len()..]
        .trim_start()
        .strip_prefix('=')?;
    let rest = rest.trim_start();
    let quote = rest.chars().next().filter(|c| matches!(c, '"' | '\''))?;
    let rest = &rest[1..];
    Some(&rest[..rest.find(quote)?])
}

// ── Parsing ───────────────────────────────────────────────────────────────────

/// Parse, refusing nesting past [`MAX_DEPTH`] and tags past [`MAX_ATTRIBUTES`]
/// first. The only call of the parser: an XMP packet is as hostile as an invoice.
#[expect(clippy::disallowed_methods, reason = "the guarded parse")]
pub(crate) fn parse(text: &str) -> Result<roxmltree::Document<'_>, crate::Error> {
    let shape = shape(text);
    if shape.depth > MAX_DEPTH {
        return Err(crate::Error::TooDeep {
            depth: shape.depth,
            limit: MAX_DEPTH,
        });
    }
    if shape.attributes > MAX_ATTRIBUTES {
        return Err(crate::Error::TooManyAttributes {
            count: shape.attributes,
            limit: MAX_ATTRIBUTES,
        });
    }
    roxmltree::Document::parse(text).map_err(|e| {
        let pos = e.pos();
        // The parser's message ends in its own ` at ROW:COL`; the position is
        // carried as fields, so it is said once.
        let message = e.to_string();
        let suffix = format!(" at {}:{}", pos.row, pos.col);
        crate::Error::Xml {
            message: message
                .strip_suffix(&suffix)
                .map_or_else(|| message.clone(), str::to_owned),
            line: pos.row,
            column: pos.col,
        }
    })
}

// ── Reading helpers — one behaviour for both syntaxes ─────────────────────────

/// A parsed element.
pub(crate) type Node<'a, 'i> = roxmltree::Node<'a, 'i>;

/// The longest local name kept whole, in bytes. No element of either syntax has
/// one as long, so a longer one matches nothing and is only reported: cut, or
/// one name repeated in the path of every entry below it would multiply.
const MAX_NAME: usize = 64;

/// Local name, namespace-independent, cut at [`MAX_NAME`].
pub(crate) fn name<'i>(n: Node<'_, 'i>) -> &'i str {
    let name = n.tag_name().name();
    let mut end = name.len().min(MAX_NAME);
    while !name.is_char_boundary(end) {
        end -= 1;
    }
    &name[..end]
}

/// Direct element children.
pub(crate) fn kids<'a, 'i>(n: Node<'a, 'i>) -> impl Iterator<Item = Node<'a, 'i>> {
    n.children().filter(Node::is_element)
}

/// The first direct child with this local name.
pub(crate) fn kid<'a, 'i>(n: Node<'a, 'i>, want: &str) -> Option<Node<'a, 'i>> {
    kids(n).find(|c| name(*c) == want)
}

/// An element's text **as written**: every direct text child, concatenated.
///
/// `12<!-- note -->34` is `1234`, the `XPath` string value; CDATA is text.
/// Not trimmed: BT-20's trailing newline matters (`BR-DE-18`).
pub(crate) fn raw_text(n: Node<'_, '_>) -> Option<String> {
    let mut out = String::new();
    for c in n.children().filter(Node::is_text) {
        out.push_str(c.text().unwrap_or_default());
    }
    (!out.is_empty()).then_some(out)
}

/// An element's text, trimmed, and `None` when that leaves nothing.
///
/// An empty or whitespace-only element is an absent term, in both syntaxes.
pub(crate) fn text(n: Node<'_, '_>) -> Option<String> {
    let mut parts = n.children().filter(Node::is_text);
    let first = parts.next()?.text().unwrap_or_default();
    let whole = if parts.next().is_none() {
        Cow::Borrowed(first)
    } else {
        Cow::Owned(raw_text(n)?)
    };
    let trimmed = whole.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_owned())
}

/// [`text`] of the first child named `want`.
pub(crate) fn child_text(n: Node<'_, '_>, want: &str) -> Option<String> {
    kid(n, want).and_then(text)
}

/// The text of `n`, or of the one element it wraps (`udt:Indicator`).
pub(crate) fn wrapped_text(n: Node<'_, '_>) -> Option<String> {
    let mut at = n;
    loop {
        let mut inside = kids(at);
        match (inside.next(), inside.next()) {
            (None, _) => return text(at),
            (Some(only), None) => at = only,
            _ => return None,
        }
    }
}

/// Reads `leaf` into `slot`, which holds one value: the first is kept, and a
/// further one is an entry.
pub(crate) fn keep<'a, 'i, T>(
    entries: &mut Collector,
    slot: &mut Option<T>,
    leaf: Option<Node<'a, 'i>>,
    term: Term<'_>,
    read: impl FnOnce(Node<'a, 'i>) -> Option<T>,
) {
    let Some(leaf) = leaf else { return };
    if slot.is_none() {
        *slot = read(leaf);
    } else if text(leaf).is_some() {
        entries.push(further(leaf, term));
    }
}

/// The entry for a value after the first of a term the model holds once.
pub(crate) fn further(leaf: Node<'_, '_>, term: Term<'_>) -> Entry {
    let mut e = Entry::new(
        Kind::Unmapped,
        path_of(leaf),
        "a further occurrence of a term the model holds once; the first is read, this one is not",
    )
    .term(term.to_string());
    e.value = text(leaf);
    e
}

/// [`further`] of each of `terms` the group `n` gives a value.
pub(crate) fn further_group(entries: &mut Collector, n: Node<'_, '_>, terms: &[(&str, Term<'_>)]) {
    for (want, term) in terms {
        if let Some(leaf) = kid(n, want).filter(|l| text(*l).is_some()) {
            entries.push(further(leaf, *term));
        }
    }
}

/// `text` as a [`rust_decimal::Decimal`] when it is an `xs:decimal` a decimal
/// holds exactly ([`en16931::numeric::parse_decimal`]); the error is the
/// entry's message.
pub(crate) fn xs_decimal(text: &str) -> Result<rust_decimal::Decimal, String> {
    en16931::numeric::parse_decimal(text).map_err(|e| match e {
        en16931::ParseDecimalError::Malformed { .. } => "not an xs:decimal".to_owned(),
        en16931::ParseDecimalError::OutOfRange { .. } => {
            "outside the range a decimal holds".to_owned()
        }
        _ => "more digits than a decimal holds exactly; not rounded".to_owned(),
    })
}

/// A business-term path, `BG-23[0]` + `BT-117`, formatted only when an entry
/// is recorded (eager formatting at every field read cost ~10 % read time).
#[derive(Debug, Clone, Copy)]
pub(crate) struct Term<'a> {
    group: &'a str,
    term: &'a str,
}

impl<'a> Term<'a> {
    /// `term` within `group`; an empty group is the term alone.
    pub(crate) const fn new(group: &'a str, term: &'a str) -> Self {
        Self { group, term }
    }
}

impl std::fmt::Display for Term<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.group.is_empty() {
            f.write_str(self.term)
        } else {
            write!(f, "{}/{}", self.group, self.term)
        }
    }
}

/// The chain of local names from the document element down to `n`.
pub(crate) fn path_of(n: Node<'_, '_>) -> String {
    let mut names: Vec<&str> = n
        .ancestors()
        .filter(Node::is_element)
        .map(|a| name(a))
        .collect();
    names.reverse();
    names.join("/")
}

// ── Duplicates ────────────────────────────────────────────────────────────────

/// One row of a generated single-occurrence table, compiled.
struct Row {
    rule: &'static str,
    warning: bool,
    /// Level `exactly`: the child is also required, and its absence reported.
    required: bool,
    anchored: bool,
    context: Vec<&'static str>,
    /// A predicate the context element itself must satisfy.
    when: Option<Predicate>,
    steps: Vec<Step>,
}

/// One step of a relative path: a local name, whether it is reached through
/// `//`, and at most one predicate.
struct Step {
    name: &'static str,
    descend: bool,
    predicate: Option<Predicate>,
}

/// `[path = 'literal']`, `[path != 'literal']`, optionally comparing the value
/// upper-cased or with its whitespace normalised.
struct Predicate {
    path: Vec<&'static str>,
    negated: bool,
    upper: bool,
    normalise: bool,
    literal: &'static str,
}

fn local_of(qualified: &'static str) -> &'static str {
    qualified.rsplit(':').next().unwrap_or(qualified)
}

/// Split on `/` outside brackets.
fn split_steps(path: &'static str) -> Vec<&'static str> {
    let mut out = Vec::new();
    let (mut depth, mut start) = (0usize, 0usize);
    for (i, c) in path.char_indices() {
        match c {
            '[' => depth += 1,
            ']' => depth = depth.saturating_sub(1),
            '/' if depth == 0 => {
                out.push(&path[start..i]);
                start = i + 1;
            }
            _ => {}
        }
    }
    out.push(&path[start..]);
    out
}

/// One row of a generated single-occurrence table:
/// `(rule, level, context, relative path)`.
pub(crate) type OnceRow = (&'static str, &'static str, &'static str, &'static str);

/// Compile the canonical row spelling the generator writes:
/// `cac:A[upper:cac:B/cbc:C=VAT]/cbc:D`, a leading `//` for a descendant step.
fn compile(rows: impl IntoIterator<Item = &'static OnceRow>) -> Vec<Row> {
    rows.into_iter()
        .map(|(rule, level, context, relative)| {
            let anchored = context.starts_with('/') && !context.starts_with("//");
            let mut when = None;
            let context = split_steps(context.trim_start_matches('/'))
                .into_iter()
                .map(|step| match step.split_once('[') {
                    Some((head, pred)) => {
                        when = Some(predicate(pred.trim_end_matches(']')));
                        local_of(head)
                    }
                    None => local_of(step),
                })
                .collect();
            let mut steps = Vec::new();
            let mut descend = false;
            for raw in split_steps(relative) {
                if raw.is_empty() {
                    // `//x` splits into an empty step and `x`.
                    descend = true;
                    continue;
                }
                let (head, predicate) = match raw.split_once('[') {
                    Some((head, pred)) => (head, Some(predicate(pred.trim_end_matches(']')))),
                    None => (raw, None),
                };
                steps.push(Step {
                    name: local_of(head),
                    descend,
                    predicate,
                });
                descend = false;
            }
            Row {
                rule,
                warning: *level == "warning",
                required: *level == "exactly",
                anchored,
                context,
                when,
                steps,
            }
        })
        .collect()
}

fn predicate(body: &'static str) -> Predicate {
    let (upper, body) = match body.strip_prefix("upper:") {
        Some(rest) => (true, rest),
        None => (false, body),
    };
    let (normalise, body) = match body.strip_prefix("norm:") {
        Some(rest) => (true, rest),
        None => (false, body),
    };
    let (path, negated, literal) = if let Some((p, l)) = body.split_once("!=") {
        (p, true, l)
    } else {
        let (p, l) = body.split_once('=').unwrap_or((body, ""));
        (p, false, l)
    };
    Predicate {
        path: path.split('/').map(local_of).collect(),
        negated,
        upper,
        normalise,
        literal,
    }
}

impl Predicate {
    fn holds(&self, n: Node<'_, '_>) -> bool {
        let mut at = Some(n);
        for step in &self.path {
            at = at.and_then(|x| kid(x, step));
        }
        let mut value = at.and_then(raw_text).unwrap_or_default();
        if self.normalise {
            value = value.split_whitespace().collect::<Vec<_>>().join(" ");
        }
        if self.upper {
            value = value.to_uppercase();
        }
        (value == self.literal) != self.negated
    }
}

/// A compiled single-occurrence table, indexed by the last name of each row's
/// context.
pub(crate) struct Once {
    rows: Vec<Row>,
    by_context: std::collections::HashMap<&'static str, Vec<usize>>,
}

impl Once {
    /// Compile a generated table, or the rows of one a caller keeps. Where two
    /// rows report the same node, the earlier row reports it.
    pub(crate) fn new(rows: impl IntoIterator<Item = &'static OnceRow>) -> Self {
        let rows = compile(rows);
        let mut by_context: std::collections::HashMap<&'static str, Vec<usize>> =
            std::collections::HashMap::new();
        for (i, r) in rows.iter().enumerate() {
            if let Some(last) = r.context.last() {
                by_context.entry(last).or_default().push(i);
            }
        }
        Self { rows, by_context }
    }
}

/// The term a tax total is, and the rule that allows one: CEN's binding of
/// `BR-CO-15` for BT-110, Peppol's `R054` (which KoSIT merges) for BT-111.
pub(crate) const fn further_tax_total(document_currency: bool) -> (&'static str, &'static str) {
    if document_currency {
        ("BT-110", "BR-CO-15")
    } else {
        ("BT-111", "PEPPOL-EN16931-R054")
    }
}

/// A second or later occurrence of a single-occurrence element.
pub(crate) struct Duplicate<'a, 'i> {
    pub node: Node<'a, 'i>,
    pub rule: &'static str,
    /// The rule that forbids it is published as a warning.
    pub warning: bool,
}

/// A required child (a row of level `exactly`) that is absent.
pub(crate) struct Absent<'a, 'i> {
    pub parent: Node<'a, 'i>,
    pub child: &'static str,
    pub rule: &'static str,
}

/// Every second and later occurrence the table forbids, outermost only, in
/// document order; and every required child that is absent, in document order.
/// One walk finds both.
pub(crate) fn duplicates<'a, 'i>(
    doc: &'a roxmltree::Document<'i>,
    once: &Once,
) -> (Vec<Duplicate<'a, 'i>>, Vec<Absent<'a, 'i>>) {
    let mut found: Vec<Duplicate<'a, 'i>> = Vec::new();
    let mut absent: Vec<Absent<'a, 'i>> = Vec::new();
    let mut stack: Vec<&str> = Vec::new();
    walk(
        doc.root_element(),
        once,
        &mut stack,
        &mut found,
        &mut absent,
    );
    // A node two rows report keeps the stricter reading: fatal before warning.
    found.sort_by_key(|d| (d.node.range().start, d.warning));
    found.dedup_by_key(|d| d.node.id());
    // Outermost only: a duplicated group's own duplicates go with it. Elements
    // nest, so in document order one lies in an earlier duplicate exactly when it
    // starts before the end of the last one kept.
    let mut end = 0;
    found.retain(|d| {
        let range = d.node.range();
        let outermost = range.start >= end;
        if outermost {
            end = range.end;
        }
        outermost
    });
    (found, absent)
}

/// The nodes `steps` reach from `n`.
fn select<'a, 'i>(n: Node<'a, 'i>, steps: &[Step], out: &mut Vec<Node<'a, 'i>>) {
    let Some((step, rest)) = steps.split_first() else {
        out.push(n);
        return;
    };
    let mut take = |c: Node<'a, 'i>| {
        if name(c) == step.name && step.predicate.as_ref().is_none_or(|p| p.holds(c)) {
            select(c, rest, out);
        }
    };
    if step.descend {
        n.descendants()
            .skip(1)
            .filter(Node::is_element)
            .for_each(take);
    } else {
        kids(n).for_each(&mut take);
    }
}

fn walk<'a, 'i>(
    n: Node<'a, 'i>,
    once: &Once,
    stack: &mut Vec<&'i str>,
    found: &mut Vec<Duplicate<'a, 'i>>,
    absent: &mut Vec<Absent<'a, 'i>>,
) {
    stack.push(name(n));
    if let Some(rows) = once.by_context.get(name(n)) {
        // A run of one name is one to compare: a thousand lines are one name.
        let mut names: Vec<&str> = kids(n).map(name).collect();
        names.dedup();
        for &i in rows {
            let row = &once.rows[i];
            let matches = if row.anchored {
                stack.len() == row.context.len() && stack.iter().eq(row.context.iter())
            } else {
                stack.ends_with(&row.context)
            };
            if !matches || row.when.as_ref().is_some_and(|p| !p.holds(n)) {
                continue;
            }
            // Most rows name a child that is not here.
            let elsewhere = |s: &Step| !s.descend && !names.contains(&s.name);
            if !row.required && row.steps.first().is_some_and(elsewhere) {
                continue;
            }
            let mut nodes = Vec::new();
            select(n, &row.steps, &mut nodes);
            if row.required
                && nodes.is_empty()
                && let Some(last) = row.steps.last()
            {
                absent.push(Absent {
                    parent: n,
                    child: last.name,
                    rule: row.rule,
                });
            }
            nodes.sort_by_key(|n| n.range().start);
            for extra in nodes.into_iter().skip(1) {
                found.push(Duplicate {
                    node: extra,
                    rule: row.rule,
                    warning: row.warning,
                });
            }
        }
    }
    for c in kids(n) {
        walk(c, once, stack, found, absent);
    }
    stack.pop();
}

/// `text` without the byte ranges of `cut` — the document as it would be had
/// the duplicates not been there.
pub(crate) fn without(text: &str, cut: &[Duplicate<'_, '_>]) -> String {
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    for d in cut {
        let r = d.node.range();
        if r.start >= at {
            out.push_str(&text[at..r.start]);
            at = r.end;
        }
    }
    out.push_str(&text[at..]);
    out
}

/// The entry for a duplicate, before it is cut.
pub(crate) fn duplicate_entry(d: &Duplicate<'_, '_>, schema: &str) -> Entry {
    let leaf = kids(d.node).next().is_none();
    let mut e = Entry::new(
        if d.warning {
            Kind::Repeated
        } else {
            Kind::Duplicate
        },
        path_of(d.node),
        if d.rule.is_empty() {
            format!(
                "a second occurrence of an element {schema} allows once; the first is read, \
                 this one is not"
            )
        } else if d.warning {
            "a further occurrence of an element CEN's syntax rule (a warning) allows once; \
             the first is read, this one is not"
                .to_owned()
        } else {
            format!(
                "a further occurrence of an element {}'s syntax rule allows once; the first \
                 is read, this one is not",
                authority(d.rule)
            )
        },
    );
    if leaf && let Some(v) = text(d.node) {
        e = e.value(v);
    }
    if !d.rule.is_empty() {
        e = e.rule(d.rule);
    }
    e
}

/// Peppol's `R008`: no child element, and nothing but white space.
pub(crate) fn is_empty(n: Node<'_, '_>) -> bool {
    n.children()
        .all(|c| !c.is_element() && (!c.is_text() || c.text().is_none_or(|t| t.trim().is_empty())))
}

/// `of type code 916`, or that there is none.
pub(crate) fn of_type(code: Option<&str>) -> String {
    code.map_or_else(
        || "without a type code".to_owned(),
        |c| format!("of type code {}", cut(c)),
    )
}

/// The entry for a line's document reference that is not the invoiced object
/// (BT-128), by its identifier in `id`.
pub(crate) fn other_line_document(n: Node<'_, '_>, id: &str, code: &str, group: &str) -> Entry {
    let parent = n.parent_element().map_or("", |p| name(p));
    let mut e = Entry::new(
        Kind::Unmapped,
        format!("{parent}/{}", name(n)),
        format!(
            "a line-level document reference {}, where BT-128 is type code 130; not read",
            of_type(child_text(n, code).as_deref())
        ),
    )
    .term(format!("{group}/BT-128"));
    e.value = child_text(n, id);
    e
}

/// The entry for the payment means `n`, the document's `index`th, whose credit
/// transfer has no account. It is no BG-17 of the model, which the path makes up
/// for with its position.
pub(crate) fn no_account(n: Node<'_, '_>, index: usize) -> Entry {
    Entry::new(
        Kind::Schema,
        format!("{}[{}]", path_of(n), index + 1),
        "a credit transfer without an account identifier (BT-84)",
    )
    .term("BG-16")
}

/// The categories (BT-118) whose unused breakdown CEN's UBL assertion of
/// `BR-*-01` rejects; see `en16931::validation::Binding`.
#[cfg(feature = "ubl")]
pub(crate) const UNUSED_IN_UBL: &[&str] = &["S", "L", "M"];
/// The same for the CII assertions.
#[cfg(feature = "cii")]
pub(crate) const UNUSED_IN_CII: &[&str] = &["Z", "E", "AE", "K", "G", "O"];

/// Whether a writer leaves this breakdown out: the target syntax rejects it when
/// nothing uses it, nothing does, and it carries no amount.
pub(crate) fn leaves_out(
    inv: &en16931::Invoice,
    b: &en16931::invoice::VatBreakdown,
    rejected: &[&str],
) -> bool {
    let used = (inv.lines.iter().map(|l| &l.vat))
        .chain(inv.allowances.iter().map(|a| &a.vat))
        .chain(inv.charges.iter().map(|a| &a.vat))
        .any(|v| v.category == b.category);
    !used
        && rejected.contains(&b.category.as_str())
        && b.taxable_amount == en16931::InvoiceAmount::ZERO
        && b.tax_amount == en16931::InvoiceAmount::ZERO
}

/// The entry for a breakdown a writer left out ([`leaves_out`]).
/// A term the standard gives the seller alone (BT-32, BT-33), found on another
/// party and not read.
pub(crate) fn sellers_only(n: Node<'_, '_>, term: &str, value: Option<String>) -> Entry {
    let e = Entry::new(
        Kind::Unmapped,
        path_of(n),
        "EN 16931 gives this term to the seller only; not mapped",
    )
    .term(term);
    match value {
        Some(v) => e.value(v),
        None => e,
    }
}

/// The same on a buyer in the model, which the writer leaves out.
pub(crate) fn not_the_buyers(path: &str, term: &str, value: Option<&String>) -> Option<Entry> {
    Some(
        Entry::new(
            Kind::Dropped,
            path,
            "EN 16931 gives this term to the seller only",
        )
        .term(term)
        .value(value?),
    )
}

/// BT-111 and its currency, or the entry for one the syntax cannot carry. Both
/// tell BT-111 from BT-110 by currency, so where BT-6 is BT-5 the element of
/// BT-110, `written`, is both.
pub(crate) fn accounting_vat_total<'a>(
    inv: &'a en16931::Invoice,
    written: Option<en16931::InvoiceAmount>,
    path: &str,
) -> Option<Result<(&'a str, en16931::InvoiceAmount), Entry>> {
    let total = inv.totals.vat_total_accounting?;
    let currency = inv
        .vat_accounting_currency
        .as_ref()
        .map(en16931::invoice::Code::as_str);
    let same = inv.currency.as_ref().map(en16931::invoice::Code::as_str) == currency;
    match (currency, written) {
        (Some(_), Some(t)) if same && t == total => None,
        (Some(c), t) if !same || t.is_none() => Some(Ok((c, total))),
        _ => Some(Err(dropped_without(
            path,
            "BG-22/BT-111",
            total.to_string(),
            "a BT-6 other than BT-5",
        ))),
    }
}

/// The entry for what a writer leaves out because the term it hangs on is absent.
pub(crate) fn dropped_without(
    path: &str,
    term: impl Into<String>,
    value: impl Into<String>,
    needs: &str,
) -> Entry {
    Entry::new(
        Kind::Dropped,
        path,
        format!("this syntax carries it only beside {needs}, which is absent"),
    )
    .term(term)
    .value(value)
}

/// The entry for a scheme version on any identifier but BT-158, the one term EN
/// 16931 gives one.
pub(crate) fn scheme_version_entry(
    path: &str,
    term: &str,
    id: &en16931::Identifier,
) -> Option<Entry> {
    Some(
        Entry::new(
            Kind::Dropped,
            format!("{path}/@schemeVersionID"),
            "EN 16931 has a scheme version for BT-158 alone",
        )
        .term(term)
        .value(id.scheme_version()?),
    )
}

/// The line hierarchy of ZUGFeRD EXTENDED, which this crate reads and checks but
/// does not write.
pub(crate) fn hierarchy_entry(inv: &en16931::Invoice, path: &'static str) -> Option<Entry> {
    let x = &inv.extensions;
    (!x.grouping_lines.is_empty() || !x.line_parents.is_empty()).then(|| {
        Entry::new(
            Kind::Dropped,
            path,
            "the line hierarchy of ZUGFeRD EXTENDED is read, not written; the invoice lines are \
             written without it",
        )
        .term(en16931::extensions::GROUPING_LINES)
    })
}

pub(crate) fn left_out_entry(path: &str, i: usize) -> Entry {
    Entry::new(
        Kind::Dropped,
        path,
        "a VAT breakdown of zero no line, allowance or charge uses: CEN's assertion of BR-*-01 \
         rejects it in this syntax",
    )
    .term(format!("BG-23[{i}]"))
}

/// Who publishes a single-occurrence rule.
fn authority(rule: &str) -> &'static str {
    if rule.starts_with("PEPPOL-") {
        "Peppol"
    } else {
        "CEN"
    }
}

/// The [`Kind::Missing`] entry for an absent required child.
pub(crate) fn absent_entry(a: &Absent<'_, '_>) -> Entry {
    Entry::new(
        Kind::Missing,
        format!("{}/{}", path_of(a.parent), a.child),
        format!(
            "{}'s rule requires exactly one {} here, and there is none",
            authority(a.rule),
            a.child
        ),
    )
    .rule(a.rule)
}

// ── Guard ─────────────────────────────────────────────────────────────────────

/// The deepest element nesting either reader will accept.
///
/// A security limit: the readers recurse per level and a stack overflow aborts
/// the process, so deeper documents are refused by a linear byte scan before
/// parsing. Real UBL and CII instances nest about a dozen deep
/// (`tests/corpus.rs` checks the reference corpus); a debug build uses up to
/// 4 KB of stack per level, so 64 fits a 2 MB worker-thread stack many times.
pub const MAX_DEPTH: usize = 64;

/// The most attributes, namespace declarations included, either reader will
/// accept on one element; and the most namespaces it will accept in scope.
///
/// A security limit: the parser compares the attributes of an element pairwise,
/// and copies the namespaces in scope for every element that declares one. Real
/// documents have a few dozen at most (`tests/corpus.rs` checks the reference corpus).
pub const MAX_ATTRIBUTES: usize = 256;

/// The bounds on [`MAX_DEPTH`], checked at compile time.
const _: () = {
    assert!(
        MAX_DEPTH >= 32,
        "UBL and CII nest about a dozen deep; a limit this low would reject real invoices"
    );
    assert!(
        MAX_DEPTH <= 100,
        "a limit this high is not one: nothing real is deeper, and stack is spent per level"
    );
};

/// What [`parse`] guards against, measured without parsing.
#[derive(Debug, Default, PartialEq, Eq)]
struct Shape {
    /// The deepest element nesting.
    depth: usize,
    /// The most attributes on one element, or namespaces declared on one and its
    /// ancestors.
    attributes: usize,
}

/// The [`Shape`] of `xml`.
///
/// A scanner, so it answers before anything recurses. It must never
/// over-report: comments, CDATA, processing instructions and quoted attribute
/// values are skipped.
fn shape(xml: &str) -> Shape {
    let b = xml.as_bytes();
    let mut max = Shape::default();
    // Per open element, the namespaces it and its ancestors declare.
    let mut open: Vec<usize> = Vec::new();
    let mut i = 0usize;
    let after = |from: usize, needle: &[u8]| -> usize {
        b[from..]
            .windows(needle.len())
            .position(|w| w == needle)
            .map_or(b.len(), |p| from + p + needle.len())
    };
    while i < b.len() {
        if b[i] != b'<' {
            i += 1;
            continue;
        }
        let rest = &b[i + 1..];
        if rest.starts_with(b"!--") {
            i = after(i + 4, b"-->");
        } else if rest.starts_with(b"![CDATA[") {
            i = after(i + 9, b"]]>");
        } else if rest.starts_with(b"?") {
            i = after(i + 2, b"?>");
        } else if rest.starts_with(b"!") {
            // `<!DOCTYPE …>`: `roxmltree` refuses it later (no XXE, no
            // billion laughs); skipped here so the count stays right.
            i = after(i + 2, b">");
        } else if rest.starts_with(b"/") {
            open.pop();
            i = after(i + 2, b">");
        } else {
            // A start tag. `>` inside a quoted attribute value is legal, so the
            // end of the tag is found with the quoting respected.
            let tag = start_tag(b, i + 1);
            let namespaces = open.last().copied().unwrap_or(0) + tag.namespaces;
            max.attributes = max.attributes.max(tag.attributes).max(namespaces);
            if !tag.self_closing {
                open.push(namespaces);
                max.depth = max.depth.max(open.len());
            }
            i = tag.end;
        }
    }
    max
}

struct StartTag {
    /// Just past the `>`.
    end: usize,
    self_closing: bool,
    attributes: usize,
    /// Those of the attributes that declare a namespace.
    namespaces: usize,
}

/// Scan the start tag whose name begins at `i`.
fn start_tag(b: &[u8], mut i: usize) -> StartTag {
    let mut tag = StartTag {
        end: b.len(),
        self_closing: false,
        attributes: 0,
        namespaces: 0,
    };
    let mut quote = None::<u8>;
    let mut last = b'<';
    // Where the latest name begins; one `=` outside quotes follows each
    // attribute's.
    let mut name = i;
    while i < b.len() {
        let c = b[i];
        if let Some(q) = quote {
            if c == q {
                quote = None;
            }
        } else {
            match c {
                b'"' | b'\'' => quote = Some(c),
                b'>' => {
                    tag.end = i + 1;
                    tag.self_closing = last == b'/';
                    break;
                }
                b'=' => {
                    tag.attributes += 1;
                    let declares = b[name..i].strip_prefix(b"xmlns").is_some_and(|rest| {
                        rest.first()
                            .is_none_or(|c| *c == b':' || c.is_ascii_whitespace())
                    });
                    tag.namespaces += usize::from(declares);
                }
                _ if !c.is_ascii_whitespace()
                    && (last.is_ascii_whitespace() || matches!(last, b'"' | b'\'')) =>
                {
                    name = i;
                }
                _ => {}
            }
        }
        last = c;
        i += 1;
    }
    tag
}

/// How a syntax answers the serialiser's two questions.
pub(crate) struct Rules {
    /// The child order for a parent element, by local name.
    pub order: fn(&str) -> Option<&'static [&'static str]>,
    /// The rule forbidding this element path, if any.
    pub forbidden_path: fn(&str) -> Option<&'static str>,
    /// The rule forbidding this attribute anywhere, if any.
    pub forbidden_attribute: fn(&str) -> Option<&'static str>,
}

/// An element under construction.
#[derive(Clone)]
pub(crate) struct XNode {
    name: &'static str,
    attrs: Vec<(&'static str, String)>,
    text: Option<String>,
    children: Vec<XNode>,
    /// The business term the writer emitted this element for, when it said —
    /// so a drop the sequence tables or the prohibitions discover can name it.
    term: Option<&'static str>,
}

/// A document under construction.
pub(crate) struct Xml {
    stack: Vec<XNode>,
    rules: &'static Rules,
    /// Losses the *writer* knows about, as opposed to the ones the sequence
    /// tables and the prohibitions discover during rendering.
    ///
    /// E.g. CII nests BT-147 inside the gross-price aggregate, so a discount
    /// without a gross price cannot be written.
    notes: Collector,
    /// Prohibition ids this document is permitted to violate.
    ///
    /// A profile declaring an extension group (§4.3) waives the matching core
    /// prohibition: `UBL-CR-646` (`cac:SubInvoiceLine`, BG-DEX-01) and
    /// `UBL-CR-470` (`cac:PrepaidPayment`, BG-DEX-09). Decided from
    /// [`en16931::Profile::extensions`].
    waived: &'static [&'static str],
}

impl Xml {
    pub fn new(
        root: &'static str,
        attrs: Vec<(&'static str, String)>,
        rules: &'static Rules,
    ) -> Self {
        Self {
            stack: vec![XNode {
                name: root,
                attrs,
                text: None,
                children: Vec::new(),
                term: None,
            }],
            rules,
            notes: Collector::default(),
            waived: &[],
        }
    }

    /// Permit the prohibitions in `ids` for this document — see [`Xml::waived`].
    ///
    /// UBL only: the CII writer reports `BG-DEX-01` and `BG-DEX-09` as dropped.
    #[cfg(feature = "ubl")]
    pub fn waiving(mut self, ids: &'static [&'static str]) -> Self {
        self.waived = ids;
        self
    }

    /// Record what only the writer knows: a term this syntax has no place for,
    /// a required element the model lacks, a value derived because the syntax
    /// demands one.
    pub fn note(&mut self, entry: Entry) {
        self.notes.push(entry);
    }

    /// Run `f`, tagging every element it emits at this level with `term`.
    ///
    /// So a `Dropped` entry names the term (UBL's `<CreditNote>` has no
    /// `cbc:DueDate`: BT-9).
    #[cfg(feature = "ubl")]
    pub fn term(&mut self, term: &'static str, f: impl FnOnce(&mut Self)) {
        let before = self.stack.last().map_or(0, |n| n.children.len());
        f(self);
        if let Some(top) = self.stack.last_mut() {
            for c in top.children.iter_mut().skip(before) {
                c.term = Some(term);
            }
        }
    }

    fn push(&mut self, node: XNode) {
        self.stack
            .last_mut()
            .expect("the root is never popped")
            .children
            .push(node);
    }

    /// `<name attrs>text</name>`.
    pub fn leaf(&mut self, name: &'static str, attrs: &[(&'static str, &str)], text: &str) {
        self.push(XNode {
            name,
            attrs: attrs.iter().map(|(k, v)| (*k, (*v).to_owned())).collect(),
            text: Some(text.to_owned()),
            children: Vec::new(),
            term: None,
        });
    }

    /// Run `f` inside `name`, emitting nothing at all if `f` writes nothing.
    ///
    /// An empty aggregate is present-but-blank and rules count occurrences.
    pub fn group(&mut self, name: &'static str, f: impl FnOnce(&mut Self)) {
        self.stack.push(XNode {
            name,
            attrs: Vec::new(),
            text: None,
            children: Vec::new(),
            term: None,
        });
        f(self);
        let node = self.stack.pop().expect("group pushed a node");
        if !node.children.is_empty() {
            self.push(node);
        }
    }

    /// [`Xml::group`], saying whether the group was emitted (had children).
    #[cfg(feature = "ubl")]
    pub fn group_emitted(&mut self, name: &'static str, f: impl FnOnce(&mut Self)) -> bool {
        let before = self.stack.last().map_or(0, |n| n.children.len());
        self.group(name, f);
        self.stack.last().map_or(0, |n| n.children.len()) > before
    }

    /// Like [`Xml::group`], but emitted even when empty.
    ///
    /// For CII's `rsm:ExchangedDocumentContext` and
    /// `ram:ApplicableHeaderTradeDelivery`, mandatory in D16B and possibly
    /// empty. CII only.
    #[cfg(feature = "cii")]
    pub fn group_required(&mut self, name: &'static str, f: impl FnOnce(&mut Self)) {
        self.stack.push(XNode {
            name,
            attrs: Vec::new(),
            text: None,
            children: Vec::new(),
            term: None,
        });
        f(self);
        let node = self.stack.pop().expect("group pushed a node");
        self.push(node);
    }

    /// Serialise, ordering every level and enforcing the prohibitions.
    ///
    /// Returns the document and everything the syntax could not carry.
    pub fn finish(mut self) -> (String, Entries) {
        let mut root = self.stack.pop().expect("the root");
        debug_assert!(self.stack.is_empty(), "unbalanced group()");
        let mut out = String::with_capacity(4096);
        out.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
        let mut dropped = std::mem::take(&mut self.notes);
        let mut path = root.name.to_owned();
        render(
            &mut root,
            &mut path,
            0,
            &mut out,
            &mut dropped,
            self.rules,
            self.waived,
        );
        (out, dropped.finish())
    }
}

/// Does a document path fall under `context` with `relative` beneath it?
///
/// A context beginning with a single `/` anchors at the document element; `//`
/// or a bare name matches at any depth.
///
/// The document element is compared by local name (`Invoice` vs
/// `ubl:Invoice`); everything below it qualified.
pub(crate) fn path_matches(path: &str, context: &str, relative: &str) -> bool {
    let floating = context.starts_with("//") || !context.starts_with('/');
    let ctx = context.trim_start_matches('/');
    if floating {
        // `path == "{ctx}/{relative}"`, or `path` ends with `"/{ctx}/{relative}"`,
        // compared without allocating.
        return ends_with_segment_pair(path, ctx, relative);
    }
    // Anchored: the whole path must be the context element followed by the
    // relative path, and only the first segment is matched loosely.
    let Some((head, rest)) = path.split_once('/') else {
        return false;
    };
    rest == relative && local(head) == local(ctx)
}

/// A prohibition table indexed by the last segment of its relative path, since
/// a prohibition can only match a path ending in that name. `forbidden_path`
/// runs once per element emitted.
pub(crate) struct ProhibitionIndex {
    by_tail: std::collections::HashMap<&'static str, Vec<usize>>,
}

impl ProhibitionIndex {
    /// Index `table` by the last segment of each relative path.
    pub(crate) fn build(table: &'static [(&'static str, &'static str, &'static str)]) -> Self {
        let mut by_tail: std::collections::HashMap<&'static str, Vec<usize>> =
            std::collections::HashMap::new();
        for (i, (_, _, rel)) in table.iter().enumerate() {
            by_tail.entry(tail_of(rel)).or_default().push(i);
        }
        Self { by_tail }
    }

    /// The first entry in table order that `path` violates, so the reported
    /// rule id is stable when two match.
    pub(crate) fn find(
        &self,
        table: &'static [(&'static str, &'static str, &'static str)],
        path: &str,
    ) -> Option<&'static str> {
        let candidates = self.by_tail.get(tail_of(path))?;
        candidates
            .iter()
            .map(|&i| &table[i])
            .find(|(_, ctx, rel)| path_matches(path, ctx, rel))
            .map(|(id, _, _)| *id)
    }
}

/// The last `/`-separated segment.
fn tail_of(path: &str) -> &str {
    let start = path.bytes().rposition(|b| b == b'/').map_or(0, |i| i + 1);
    &path[start..]
}

/// Whether `path` ends with `a/b`, on a segment boundary — without building it.
///
/// Slices through `get`, so a non-ASCII name cannot panic.
fn ends_with_segment_pair(path: &str, a: &str, b: &str) -> bool {
    let needle_len = a.len() + 1 + b.len();
    let Some(start) = path.len().checked_sub(needle_len) else {
        return false;
    };
    // Either the whole path, or preceded by a separator — never mid-segment.
    if start > 0 && path.as_bytes().get(start - 1) != Some(&b'/') {
        return false;
    }
    let Some(tail) = path.get(start..) else {
        return false;
    };
    tail.get(..a.len()) == Some(a)
        && tail.as_bytes().get(a.len()) == Some(&b'/')
        && tail.get(a.len() + 1..) == Some(b)
}

/// The local name, as the order tables key them — `cac:Party` → `Party`.
fn local(name: &str) -> &str {
    name.split_once(':').map_or(name, |(_, l)| l)
}

/// Sort `children` into sequence order, reporting any the sequence cannot place.
///
/// Stable: repeated elements keep the order they were written in.
fn order_children(parent: &str, children: &mut Vec<XNode>, dropped: &mut Collector, r: &Rules) {
    let Some(seq) = (r.order)(local(parent)) else {
        return; // no evidence for this parent; leave the writer's order alone
    };
    children.retain(|c| {
        let known = seq.contains(&local(c.name));
        if !known {
            // Not in the parent's sequence (e.g. `cac:ProjectReference` under
            // `<CreditNote>`): emitting it would fail the schema.
            let mut e = Entry::new(
                Kind::Dropped,
                format!("{}/{}", local(parent), c.name),
                "the target document's element sequence has no place for it",
            );
            if let Some(t) = c.term {
                e = e.term(t);
            }
            dropped.push(e);
        }
        known
    });
    children.sort_by_key(|c| {
        seq.iter()
            .position(|e| *e == local(c.name))
            .unwrap_or(usize::MAX)
    });
}

/// Render `node`, sorting each level **in place**.
///
/// `&mut` so [`order_children`] sorts in place rather than cloning subtrees.
fn render(
    node: &mut XNode,
    path: &mut String,
    depth: usize,
    out: &mut String,
    dropped: &mut Collector,
    r: &Rules,
    waived: &[&str],
) {
    for _ in 0..depth {
        out.push_str("  ");
    }
    let _ = write!(out, "<{}", node.name);
    for (k, v) in &node.attrs {
        if let Some(rule) = (r.forbidden_attribute)(k) {
            dropped.push(
                Entry::new(
                    Kind::Prohibited,
                    format!("{path}/@{k}"),
                    "CEN's syntax rules fence it out of the EN 16931 subset",
                )
                .rule(rule),
            );
            continue;
        }
        let _ = write!(out, " {k}=\"");
        if escape_attribute(v, out) {
            dropped.push(unwritable_characters(format!("{path}/@{k}"), node.term));
        }
        out.push('"');
    }
    if node.children.is_empty() {
        // A required-but-empty aggregate serialises as `<x/>`.
        if node.text.is_none() {
            let _ = writeln!(out, "/>");
            return;
        }
        out.push('>');
        if escape(node.text.as_deref().unwrap_or_default(), out) {
            dropped.push(unwritable_characters(path.clone(), node.term));
        }
        let _ = writeln!(out, "</{}>", node.name);
        return;
    }
    let _ = writeln!(out, ">");
    // Disjoint field borrows: the sequence table is keyed by the parent's name
    // and the sort mutates its children, and the two are different fields.
    let XNode { name, children, .. } = node;
    order_children(name, children, dropped, r);
    for c in children.iter_mut() {
        let parent = path.len();
        path.push('/');
        path.push_str(c.name);
        // Enforced here for every element (e.g. `UBL-CR-244` forbids
        // `cbc:CompanyLegalForm` on the customer).
        if let Some(rule) = (r.forbidden_path)(path)
            && !waived.contains(&rule)
        {
            let mut e = Entry::new(
                Kind::Prohibited,
                path.clone(),
                "CEN's syntax rules fence it out of the EN 16931 subset",
            )
            .rule(rule);
            if let Some(t) = c.term {
                e = e.term(t);
            }
            dropped.push(e);
        } else {
            render(c, path, depth + 1, out, dropped, r, waived);
        }
        path.truncate(parent);
    }
    for _ in 0..depth {
        out.push_str("  ");
    }
    let _ = writeln!(out, "</{name}>");
}

/// Escape the five metacharacters and a carriage return, and drop the
/// characters XML 1.0 cannot represent at all (C0 controls, U+FFFE, U+FFFF) —
/// returning whether any were dropped, so the caller reports it.
///
/// A literal carriage return would reach the reader as a line feed (XML's
/// end-of-line normalisation), so it is written as `&#13;`, which survives.
pub(crate) fn escape(s: &str, out: &mut String) -> bool {
    let mut dropped = false;
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            '\r' => out.push_str("&#13;"),
            // Outside XML 1.0's `Char`: the C0 controls but tab and line feed
            // (carriage return is referenced above), and U+FFFE / U+FFFF.
            c if ((c as u32) < 0x20 && !matches!(c, '\t' | '\n'))
                || matches!(c, '\u{FFFE}' | '\u{FFFF}') =>
            {
                dropped = true;
            }
            c => out.push(c),
        }
    }
    dropped
}

/// [`escape`] for an attribute value, where a parser also turns a literal tab
/// or line feed into a space (XML 1.0 §3.3.3): both are written as character
/// references, which survive.
pub(crate) fn escape_attribute(s: &str, out: &mut String) -> bool {
    let mut dropped = false;
    for part in s.split_inclusive(['\t', '\n']) {
        let (body, end) = match part.strip_suffix(['\t', '\n']) {
            Some(body) => (body, &part[body.len()..]),
            None => (part, ""),
        };
        dropped |= escape(body, out);
        match end {
            "\t" => out.push_str("&#9;"),
            "\n" => out.push_str("&#10;"),
            _ => {}
        }
    }
    dropped
}

/// The entry for a value that lost control characters XML cannot carry.
fn unwritable_characters(path: String, term: Option<&'static str>) -> Entry {
    let e = Entry::new(
        Kind::Dropped,
        path,
        "characters XML 1.0 cannot represent were left out of the value",
    );
    match term {
        Some(t) => e.term(t),
        None => e,
    }
}

/// Base64, RFC 4648 §4, no line breaks.
///
/// For BT-125, an attachment's bytes inline.
pub(crate) fn base64(bytes: &[u8]) -> String {
    const A: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for c in bytes.chunks(3) {
        let b = [c[0], *c.get(1).unwrap_or(&0), *c.get(2).unwrap_or(&0)];
        let n = u32::from(b[0]) << 16 | u32::from(b[1]) << 8 | u32::from(b[2]);
        out.push(A[(n >> 18 & 63) as usize] as char);
        out.push(A[(n >> 12 & 63) as usize] as char);
        out.push(if c.len() > 1 {
            A[(n >> 6 & 63) as usize] as char
        } else {
            '='
        });
        out.push(if c.len() > 2 {
            A[(n & 63) as usize] as char
        } else {
            '='
        });
    }
    out
}

/// Decode `xs:base64Binary` (RFC 4648 §4), ignoring XML whitespace. Any other
/// byte outside the alphabet, misplaced padding or a length not a multiple of
/// four is refused, never skipped into plausible bytes.
pub(crate) fn decode_base64(s: &str) -> Result<Vec<u8>, &'static str> {
    let mut out = Vec::with_capacity(s.len() / 4 * 3);
    let mut acc: u32 = 0;
    let mut bits = 0u32;
    let mut count = 0usize;
    let mut padding = 0usize;
    for c in s.bytes() {
        let v = match c {
            b' ' | b'\t' | b'\n' | b'\r' => continue,
            b'=' => {
                padding += 1;
                count += 1;
                continue;
            }
            _ if padding > 0 => return Err("base64 content continues after its padding"),
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return Err("not base64: a character outside the base64 alphabet"),
        };
        count += 1;
        acc = acc << 6 | u32::from(v);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            // Truncation is the decode: six-bit groups are reassembled into
            // bytes, and the high bits shifted past are the previous byte's.
            #[allow(clippy::cast_possible_truncation)]
            out.push((acc >> bits) as u8);
        }
    }
    if padding > 2 || !count.is_multiple_of(4) {
        return Err("not base64: the length is not a multiple of four");
    }
    Ok(out)
}

/// `value`, cut where every element of a document may repeat it.
pub(crate) fn cut(value: &str) -> Cow<'_, str> {
    match value.char_indices().nth(20) {
        Some((at, _)) => Cow::Owned(format!("{}…", &value[..at])),
        None => Cow::Borrowed(value),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    static NO_RULES: Rules = Rules {
        order: |_| None,
        forbidden_path: |_| None,
        forbidden_attribute: |_| None,
    };

    /// One `text()` for both syntaxes: every text child, trimmed, and an empty
    /// or whitespace-only element is absent.
    #[test]
    fn text_is_the_whole_value_and_blank_is_absent() {
        let doc = parse(
            "<r><a> 12<!-- note -->34 </a><b>   </b><c/><d><![CDATA[x<y]]></d><e>\n7\n</e></r>",
        )
        .expect("well-formed");
        let r = doc.root_element();
        assert_eq!(child_text(r, "a").as_deref(), Some("1234"));
        assert_eq!(child_text(r, "b"), None, "whitespace-only is absent");
        assert_eq!(child_text(r, "c"), None, "empty is absent");
        assert_eq!(child_text(r, "d").as_deref(), Some("x<y"));
        assert_eq!(child_text(r, "missing"), None);
        // Untrimmed for the one term whose whitespace is load-bearing.
        assert_eq!(kid(r, "e").and_then(raw_text).as_deref(), Some("\n7\n"));
    }

    #[test]
    fn utf8_and_utf16_with_a_mark_decode_alike() {
        let xml = "<?xml version=\"1.0\"?><Invoice>Müller</Invoice>";
        let mut bom8 = b"\xEF\xBB\xBF".to_vec();
        bom8.extend_from_slice(xml.as_bytes());
        let le: Vec<u8> = [0xFF, 0xFE]
            .into_iter()
            .chain(xml.encode_utf16().flat_map(u16::to_le_bytes))
            .collect();
        let be: Vec<u8> = [0xFE, 0xFF]
            .into_iter()
            .chain(xml.encode_utf16().flat_map(u16::to_be_bytes))
            .collect();
        for bytes in [xml.as_bytes().to_vec(), bom8, le, be] {
            assert_eq!(decode(&bytes).expect("decodes"), xml);
        }
    }

    #[test]
    fn every_other_encoding_is_refused_by_name() {
        let found = |b: &[u8]| match decode(b) {
            Err(crate::Error::Encoding { found }) => found,
            other => panic!("{other:?}"),
        };
        assert_eq!(
            found(b"<?xml version=\"1.0\" encoding=\"ISO-8859-1\"?><a/>"),
            "ISO-8859-1"
        );
        assert_eq!(found(b"<a>\xFC</a>"), "invalid UTF-8");
        // A mark contradicting the declaration: refused, not one of them believed.
        let mut lying = b"\xEF\xBB\xBF".to_vec();
        lying.extend_from_slice(b"<?xml version='1.0' encoding='UTF-16'?><a/>");
        assert_eq!(found(&lying), "UTF-16");
        assert_eq!(found(b"<\0a\0/\0>\0"), "UTF-16 without a byte-order mark");
        // The declared family that was found is fine, in any case.
        assert!(decode(b"<?xml version='1.0' encoding='utf-8'?><a/>").is_ok());
    }

    /// The depth scanner never over-reports: each case is a `<` or `>` that is
    /// not a tag.
    #[test]
    fn depth_counts_elements_and_nothing_that_merely_looks_like_one() {
        assert_eq!(shape("").depth, 0);
        assert_eq!(
            shape("<a/>").depth,
            0,
            "a self-closing element opens nothing"
        );
        assert_eq!(shape("<a></a>").depth, 1);
        assert_eq!(shape("<a><b><c/></b></a>").depth, 2);
        // Siblings are not depth.
        assert_eq!(shape("<a><b/><b/><b/></a>").depth, 1);
        // Markup inside a comment or CDATA is text.
        assert_eq!(shape("<a><!-- <b><c><d> --></a>").depth, 1);
        assert_eq!(shape("<a><![CDATA[<b><c><d>]]></a>").depth, 1);
        assert_eq!(shape("<?xml version=\"1.0\"?><a></a>").depth, 1);
        assert_eq!(shape("<!DOCTYPE a><a></a>").depth, 1);
        // `>` inside a quoted attribute value is legal.
        assert_eq!(shape("<a x=\"1>2\"><b/></a>").depth, 1);
        assert_eq!(shape("<a x='a>b' y=\"c>d\"/>").depth, 0);
        // An unterminated construct ends the scan. A truncated start tag may
        // over-report by one; the document is not well-formed anyway.
        assert_eq!(shape("<a><!-- never closed").depth, 1);
        assert_eq!(shape("<a").depth, 1);
    }

    /// Nor the attribute count: `=` in a value, in text, in a comment.
    #[test]
    fn attributes_and_namespaces_in_scope_are_counted() {
        let count = |xml| shape(xml).attributes;
        assert_eq!(count("<a/>"), 0);
        assert_eq!(count("<a b='1' c = \"2\"\n\td='='/>"), 3);
        assert_eq!(count("<a>b=c=d<!-- <x a='' b=''/> --></a>"), 0);
        assert_eq!(count("<a b=''><c d=''/><e f='' g=''/></a>"), 2);
        // Declarations add up from the root down, not over siblings.
        assert_eq!(count("<a xmlns=''><b xmlns:x ='' c=''/></a>"), 2);
        assert_eq!(count("<a><b xmlns:x=''/><b xmlns:x=''/></a>"), 1);
        assert_eq!(count("<a><b xmlns:x=''></b><b xmlns:x=''/></a>"), 1);
        assert_eq!(count("<a xmlnsx=''><b xmlnsx=''/></a>"), 1);
    }

    /// The limit itself is allowed, one more is refused, whichever kind.
    #[test]
    fn a_tag_past_the_attribute_limit_is_refused() {
        type Tag = fn(usize) -> String;
        fn push(name: &'static str) -> impl Fn(String, usize) -> String {
            move |s, i| s + &format!("{name}{i}='u{i}'")
        }
        let attributes: Tag = |n| format!("<a{}/>", (0..n).fold(String::new(), push(" a")));
        let namespaces: Tag = |n| format!("<a{}/>", (0..n).fold(String::new(), push(" xmlns:a")));
        let nested: Tag = |n| {
            let half = (0..n / 2).fold(String::new(), push(" xmlns:a"));
            let rest = (n / 2..n).fold(String::new(), push(" xmlns:a"));
            format!("<a{half}><b{rest}/></a>")
        };
        for tag in [attributes, namespaces, nested] {
            parse(&tag(MAX_ATTRIBUTES)).expect("the limit is allowed");
            let refused = parse(&tag(MAX_ATTRIBUTES + 1)).map(|_| ());
            assert!(
                matches!(
                    refused,
                    Err(crate::Error::TooManyAttributes { count, limit })
                        if (count, limit) == (MAX_ATTRIBUTES + 1, MAX_ATTRIBUTES)
                ),
                "{refused:?}"
            );
        }
    }

    /// Not well-formed, though the parser once let both through: a character
    /// reference to no character, and one prefix declared twice.
    #[test]
    fn what_xml_forbids_is_refused() {
        for bad in [
            "<a>&#xD800;</a>",
            "<a b='&#57343;'/>",
            "<a xmlns:x='u' xmlns:x='v'/>",
            "<a xmlns='u' xmlns='u'/>",
        ] {
            let refused = parse(bad).map(|_| ());
            assert!(
                matches!(refused, Err(crate::Error::Xml { .. })),
                "{bad}: {refused:?}"
            );
        }
    }

    /// A duplicate inside a duplicate goes with it; one after it does not.
    #[test]
    fn only_the_outermost_duplicates_are_reported() {
        static ROWS: [OnceRow; 2] = [("R1", "fatal", "/R", "A"), ("R2", "fatal", "//A", "B")];
        let doc = parse("<R><A><B/><B/></A><A><B/><B/></A><A/><C/></R>").expect("well-formed");
        let (found, _) = duplicates(&doc, &Once::new(&ROWS));
        let at: Vec<_> = found.iter().map(|d| (d.rule, d.node.range())).collect();
        let text = doc.input_text();
        let named: Vec<_> = at.iter().map(|(r, n)| (*r, &text[n.clone()])).collect();
        assert_eq!(
            named,
            [("R2", "<B/>"), ("R1", "<A><B/><B/></A>"), ("R1", "<A/>")]
        );
    }

    /// Cutting a long name must not make it one the reader knows.
    #[test]
    fn a_name_is_cut_past_every_known_one() {
        let long = "é".repeat(MAX_NAME);
        let xml = format!("<{long}/>");
        let doc = parse(&xml).expect("well-formed");
        assert_eq!(name(doc.root_element()), "é".repeat(MAX_NAME / 2));
        let tables: &[&[(&str, &[&str])]] = &[
            #[cfg(feature = "ubl")]
            crate::ubl::order::ORDER,
            #[cfg(feature = "cii")]
            crate::cii::order::ORDER,
        ];
        for table in tables {
            let mut names = table.iter().flat_map(|(p, kids)| kids.iter().chain([p]));
            assert!(names.all(|n| n.len() < MAX_NAME));
        }
    }

    #[test]
    fn base64_matches_rfc_4648_vectors() {
        for (plain, encoded) in [
            (&b""[..], ""),
            (b"f", "Zg=="),
            (b"fo", "Zm8="),
            (b"foo", "Zm9v"),
            (b"foob", "Zm9vYg=="),
            (b"fooba", "Zm9vYmE="),
            (b"foobar", "Zm9vYmFy"),
        ] {
            assert_eq!(base64(plain), encoded);
            assert_eq!(
                decode_base64(encoded).unwrap(),
                plain,
                "round trip {encoded}"
            );
        }
    }

    #[test]
    fn decoding_ignores_the_whitespace_xml_permits() {
        assert_eq!(decode_base64("Zm9v\n  YmFy").unwrap(), b"foobar");
    }

    /// Corrupt content is refused, never decoded into plausible bytes.
    #[test]
    fn decoding_refuses_what_is_not_base64() {
        for bad in [
            "abc!",
            "abc",
            "Zg=",
            "Zg===",
            "Zg==Zg==",
            "Zm9v YmF",
            "Zm9-",
            "\u{e9}AAA",
        ] {
            assert!(decode_base64(bad).is_err(), "{bad:?} must be refused");
        }
    }

    #[test]
    fn text_is_escaped() {
        let mut s = String::new();
        assert!(escape("x<y & \"z\" 'q'\u{7}\r\u{FFFF}", &mut s));
        assert_eq!(s, "x&lt;y &amp; &quot;z&quot; &apos;q&apos;&#13;");
        assert!(!escape("tab\tand\nline", &mut String::new()));
        let mut a = String::new();
        assert!(!escape_attribute("a\tb\nc\rd", &mut a));
        assert_eq!(a, "a&#9;b&#10;c&#13;d");
    }

    #[test]
    fn empty_groups_vanish() {
        let mut x = Xml::new("Root", vec![], &NO_RULES);
        x.group("a:Empty", |_| {});
        let (xml, dropped) = x.finish();
        assert!(!xml.contains("Empty"), "{xml}");
        assert!(dropped.is_empty(), "{dropped:?}");
    }

    #[cfg(feature = "cii")]
    #[test]
    fn a_required_group_survives_being_empty() {
        let mut x = Xml::new("Root", vec![], &NO_RULES);
        x.group_required("a:Mandatory", |_| {});
        x.group("a:Optional", |_| {});
        let (xml, dropped) = x.finish();
        assert!(xml.contains("<a:Mandatory/>"), "{xml}");
        assert!(!xml.contains("Optional"), "{xml}");
        assert!(dropped.is_empty(), "{dropped:?}");
    }

    #[test]
    fn an_anchored_context_matches_only_at_the_root() {
        assert!(path_matches("Invoice/cbc:UUID", "/ubl:Invoice", "cbc:UUID"));
        // A default-namespace writer emits `Invoice`; the Schematron writes
        // `ubl:Invoice`. Only the document element is matched loosely.
        assert!(path_matches(
            "ubl:Invoice/cbc:UUID",
            "/ubl:Invoice",
            "cbc:UUID"
        ));
        assert!(!path_matches(
            "Invoice/cac:Party/cbc:UUID",
            "/ubl:Invoice",
            "cbc:UUID"
        ));
        assert!(!path_matches(
            "CreditNote/cbc:UUID",
            "/ubl:Invoice",
            "cbc:UUID"
        ));
    }

    #[test]
    fn a_floating_context_matches_at_any_depth() {
        assert!(path_matches(
            "Invoice/cac:Party/cbc:X",
            "//cac:Party",
            "cbc:X"
        ));
        assert!(path_matches("cac:Party/cbc:X", "//cac:Party", "cbc:X"));
        assert!(path_matches("A/B/cac:Party/cbc:X", "cac:Party", "cbc:X"));
        // Element boundaries are respected — no partial-name match.
        assert!(!path_matches(
            "Invoice/cac:MyParty/cbc:X",
            "//cac:Party",
            "cbc:X"
        ));
    }

    /// With no order table for a parent, the writer's own order is preserved.
    #[test]
    fn an_unknown_parent_keeps_the_writers_order() {
        let mut x = Xml::new("Root", vec![], &NO_RULES);
        x.leaf("a:Second", &[], "2");
        x.leaf("a:First", &[], "1");
        let (xml, dropped) = x.finish();
        assert!(xml.find("Second").unwrap() < xml.find("First").unwrap());
        assert!(dropped.is_empty(), "{dropped:?}");
    }
}
