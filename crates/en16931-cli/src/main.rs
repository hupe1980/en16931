//! `en16931`: validate, convert, compare, inspect and embed EN 16931
//! e-invoices (UBL, CII, ZUGFeRD / Factur-X) on the command line.
//!
//! The exit codes are [`EXIT_STATUS`], which the help and the man page print.

#![forbid(unsafe_code)]
// `println!` and `eprintln!` panic on a closed pipe: use `write_out` and
// `to_stderr`.
#![deny(clippy::print_stdout, clippy::print_stderr)]

mod input;
mod output;

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::builder::PossibleValuesParser;
use clap::error::{ContextKind, ContextValue};
use clap::{Args, Parser, Subcommand, ValueEnum};
use en16931::fmt::Escaped;
use en16931::validation::profile::Profile;
use en16931::validation::rules as registry;
use en16931::{Severity, profiles};
use en16931_formats::{Loss, Policy, Recommendation, Syntax, zugferd};

use input::shown;

/// Exit code for "rejected", "undefined" or "differs".
const INVALID: u8 = 1;
/// Exit code for "could not read it, or the command was wrong".
const ERROR: u8 = 2;

const EXIT_STATUS: &str = "\
0  yes: every document is accepted; the two are identical; the command did its work
1  no: a document is rejected or undefined; the two differ; not converted or embedded;
   the categories may not share an invoice
2  a file could not be read (the others are still reported), or the command was misused";

#[derive(Parser)]
#[command(
    name = "en16931",
    version,
    about = "Validate, convert, compare and inspect European e-invoices (EN 16931)",
    long_about = None,
    max_term_width = 100,
    after_help = format!("Exit status:\n{EXIT_STATUS}\n\n`en16931 help <COMMAND>` has an example of each."),
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Receive one or more documents: validate and decide.
    ///
    /// Reads UBL, CII and ZUGFeRD / Factur-X PDFs, checks each under the profile
    /// it declares (BT-24) and, with `--require`, under yours, and recommends
    /// accept, reject or undefined.
    #[command(after_help = "Example:\n  en16931 validate inbox/*.xml --require xrechnung")]
    Validate {
        /// Documents to validate. `-` reads standard input.
        #[arg(required = true, value_name = "PATH")]
        paths: Vec<PathBuf>,

        /// The profile you require, by name from `en16931 profiles` or BT-24.
        ///
        /// Adds a second check beside the declared profile (BT-24); a German
        /// public buyer requires `xrechnung`.
        #[arg(long, short, value_name = "PROFILE")]
        require: Option<String>,

        /// Report a rule at another severity: `RULE=fatal|warning|information`.
        /// Repeatable, and recorded on the report.
        #[arg(long, value_name = "RULE=LEVEL", value_parser = relevelling)]
        relevel: Vec<(&'static str, Severity)>,

        /// Skip a rule. Repeatable, and recorded on the report as not checked.
        #[arg(long, value_name = "RULE", value_parser = rule_id)]
        without: Vec<&'static str>,

        /// Output shape.
        #[arg(long, value_enum, default_value_t = ReportFormat::Text)]
        format: ReportFormat,

        /// Fail an accepted document that reports anything at all — a warning,
        /// an unmapped element.
        ///
        /// Off by default: authorities accept documents with warnings.
        #[arg(long)]
        strict: bool,

        #[command(flatten)]
        limits: LimitArgs,

        /// Print no report; use the exit code.
        #[arg(long, short)]
        quiet: bool,
    },

    /// Convert a document to the other syntax.
    ///
    /// Goes through the semantic model. Anything that would not reach the
    /// target refuses the conversion unless `--allow-loss` is given; what
    /// was derived or lost is printed to standard error.
    #[command(after_help = "Example:\n  en16931 convert rechnung.xml --to cii -o rechnung.cii.xml")]
    Convert {
        /// The document to convert. `-` reads standard input.
        #[arg(value_name = "PATH")]
        path: PathBuf,

        /// Target syntax.
        #[arg(long, value_enum, value_name = "SYNTAX")]
        to: TargetSyntax,

        /// Convert even when something would be lost, and list it.
        #[arg(long)]
        allow_loss: bool,

        /// Convert only a document `validate --require PROFILE` accepts.
        #[arg(long, short, value_name = "PROFILE")]
        require: Option<String>,

        /// Write here instead of standard output.
        #[arg(long, short, value_name = "PATH")]
        output: Option<PathBuf>,
    },

    /// Extract the XML payload from a ZUGFeRD / Factur-X PDF.
    ///
    /// The bytes come out verbatim.
    #[command(after_help = "Example:\n  en16931 extract rechnung.pdf -o rechnung.xml")]
    Extract {
        /// The hybrid PDF. `-` reads standard input.
        #[arg(value_name = "PATH")]
        path: PathBuf,

        /// Write here instead of standard output.
        #[arg(long, short, value_name = "PATH")]
        output: Option<PathBuf>,

        #[command(flatten)]
        limits: LimitArgs,
    },

    /// Embed an invoice into a PDF/A-3 file: a ZUGFeRD / Factur-X hybrid.
    ///
    /// The invoice is validated first and written as CII. The PDF must already
    /// be PDF/A-3: nothing is converted.
    #[command(after_help = "Example:\n  en16931 embed rendered.pdf invoice.xml -o invoice.pdf")]
    Embed {
        /// The PDF/A-3 rendering of the invoice.
        #[arg(value_name = "PDF")]
        pdf: PathBuf,

        /// The invoice: UBL, CII or the JSON envelope. `-` reads standard input.
        #[arg(value_name = "INVOICE")]
        invoice: PathBuf,

        /// Where to write the hybrid PDF.
        #[arg(long, short, value_name = "PATH")]
        output: PathBuf,

        /// Validate and embed under this profile instead of the one BT-24
        /// declares: `en16931` or `xrechnung`.
        #[arg(long, short, value_name = "PROFILE")]
        profile: Option<String>,

        /// The PDF's `/AFRelationship`: how the XML relates to the pages.
        #[arg(long, value_enum, default_value_t = RelationshipArg::Alternative)]
        relationship: RelationshipArg,
    },

    /// Compare two documents as invoices, not as XML.
    ///
    /// Both are read into the semantic model first, so a UBL invoice and its
    /// CII translation compare equal.
    #[command(after_help = "Example:\n  en16931 diff rechnung.xml rechnung.cii.xml")]
    Diff {
        /// The document to compare from. `-` reads standard input.
        #[arg(value_name = "LEFT")]
        left: PathBuf,

        /// The document to compare to.
        #[arg(value_name = "RIGHT")]
        right: PathBuf,

        /// Output shape.
        #[arg(long, value_enum, default_value_t = Format::Text)]
        format: Format,
    },

    /// Say what a document is, without validating it.
    ///
    /// Syntax, declared profile, the totals, and everything the reader had to
    /// say.
    #[command(after_help = "Example:\n  en16931 inspect rechnung.pdf")]
    Inspect {
        /// Documents to inspect. `-` reads standard input.
        #[arg(required = true, value_name = "PATH")]
        paths: Vec<PathBuf>,

        /// Output shape. JSON is `validate`'s, with no rules run.
        #[arg(long, value_enum, default_value_t = Format::Text)]
        format: Format,
    },

    /// Look up any rule id a report prints.
    ///
    /// Business rules, profile restrictions and the syntax rules an entry cites,
    /// in any case and padding.
    #[command(after_help = "Example:\n  en16931 explain BR-CO-14")]
    Explain {
        /// The rule id — `BR-CO-14`, `br-co-3`, `UBL-CR-001`.
        #[arg(value_name = "RULE")]
        rule: String,
    },

    /// List the profiles this build can validate against.
    Profiles,

    /// Say whether VAT categories may share one invoice.
    ///
    /// Needs no document: the exclusivity rules depend on the codes alone.
    #[command(after_help = "Example:\n  en16931 categories S O      # refused: BR-O-11 … BR-O-14")]
    Categories {
        /// UNCL 5305 codes: `S`, `Z`, `E`, `AE`, `K`, `G`, `O`, `L`, `M`, `B`.
        #[arg(required = true, value_name = "CODE")]
        codes: Vec<String>,
    },

    /// List the rules and restrictions: id, severity, source and text.
    #[command(after_help = "Example:\n  en16931 rules --profile xrechnung --term BT-10")]
    Rules {
        /// Only the checks this profile runs, at its severities.
        #[arg(long, short, value_name = "PROFILE")]
        profile: Option<String>,

        /// Only rules touching this business term — `BT-117`, or `117`.
        #[arg(long, value_name = "TERM")]
        term: Option<String>,

        /// Output shape. JSON is one object: the edition, the artefact release
        /// and the array `rules`.
        #[arg(long, value_enum, default_value_t = Format::Text)]
        format: Format,
    },

    /// Print a shell completion script, or the man page.
    #[command(after_help = "Example:\n  en16931 generate man > /usr/share/man/man1/en16931.1")]
    Generate {
        /// What to write to standard output.
        #[arg(value_name = "WHAT")]
        what: Generate,
    },
}

/// The bounds a hybrid PDF is extracted under. The defaults are the
/// library's; lower them for a service that receives from strangers.
#[derive(Args)]
struct LimitArgs {
    /// The most bytes any one PDF stream may inflate to.
    #[arg(long, value_name = "BYTES", default_value_t = zugferd::Limits::DEFAULT_MAX_STREAM_BYTES)]
    max_stream_bytes: usize,

    /// The most bytes one PDF may inflate in all.
    #[arg(long, value_name = "BYTES", default_value_t = zugferd::Limits::DEFAULT_MAX_TOTAL_BYTES)]
    max_total_bytes: usize,

    /// The most PDF objects one walk may visit.
    #[arg(long, value_name = "COUNT", default_value_t = zugferd::Limits::DEFAULT_MAX_OBJECTS)]
    max_objects: usize,
}

impl LimitArgs {
    fn limits(&self) -> zugferd::Limits {
        zugferd::Limits::new()
            .with_max_stream_bytes(self.max_stream_bytes)
            .with_max_total_bytes(self.max_total_bytes)
            .with_max_objects(self.max_objects)
    }
}

#[derive(Clone, Copy, ValueEnum)]
enum Generate {
    Bash,
    Zsh,
    Fish,
    #[value(name = "powershell")]
    PowerShell,
    Elvish,
    /// One `man(1)` page for every command.
    Man,
}

#[derive(Clone, Copy, ValueEnum)]
enum Format {
    /// For a person.
    Text,
    /// For a program.
    Json,
}

#[derive(Clone, Copy, ValueEnum)]
enum ReportFormat {
    /// For a person.
    Text,
    /// An array with one `en16931-report/4` object per document.
    Json,
    /// One XML document, for a tool that reads Schematron output.
    Svrl,
}

#[derive(Clone, Copy, ValueEnum)]
enum RelationshipArg {
    /// The XML is another representation of the same invoice.
    Alternative,
    /// The pages were produced from the XML.
    Source,
}

#[derive(Clone, Copy, ValueEnum)]
enum TargetSyntax {
    /// OASIS UBL 2.1.
    Ubl,
    /// UN/CEFACT Cross Industry Invoice D16B.
    Cii,
}

fn main() -> ExitCode {
    match run(Cli::parse()) {
        Ok(code) => code,
        Err(message) => {
            to_stderr(format_args!("en16931: {message}"));
            ExitCode::from(ERROR)
        }
    }
}

/// Whether an I/O failure is the reader having gone away (`… | head`), which
/// is not reported.
fn is_broken_pipe(e: &std::io::Error) -> bool {
    e.kind() == std::io::ErrorKind::BrokenPipe
}

fn run(cli: Cli) -> Result<ExitCode, String> {
    match cli.command {
        Command::Validate {
            paths,
            require,
            relevel,
            without,
            format,
            strict,
            limits,
            quiet,
        } => {
            let policy = Policy {
                require: require.as_deref().map(resolve).transpose()?,
                relevel: relevel
                    .into_iter()
                    .map(|(rule, to)| (rule.to_owned(), to))
                    .collect(),
                without: without.into_iter().map(str::to_owned).collect(),
                limits: limits.limits(),
            };
            validate(&paths, &policy, format, strict, quiet)
        }
        Command::Convert {
            path,
            to,
            allow_loss,
            require,
            output,
        } => convert(&path, to, allow_loss, require.as_deref(), output.as_deref()),
        Command::Extract {
            path,
            output,
            limits,
        } => extract(&path, output.as_deref(), &limits.limits()),
        Command::Embed {
            pdf,
            invoice,
            output,
            profile,
            relationship,
        } => embed(&pdf, &invoice, &output, profile.as_deref(), relationship),
        Command::Inspect { paths, format } => inspect(&paths, format),
        Command::Diff {
            left,
            right,
            format,
        } => diff(&left, &right, format),
        Command::Explain { rule } => explain(&rule),
        Command::Profiles => {
            let mut out = String::new();
            output::profiles(&mut out);
            write_out(None, out.as_bytes())?;
            Ok(ExitCode::SUCCESS)
        }
        Command::Categories { codes } => categories(&codes),
        Command::Rules {
            profile,
            term,
            format,
        } => rules(profile.as_deref(), term.as_deref(), format),
        Command::Generate { what } => generate(what),
    }
}

// ── rules ────────────────────────────────────────────────────────────────────

fn rules(profile: Option<&str>, term: Option<&str>, format: Format) -> Result<ExitCode, String> {
    let profile = match profile {
        Some(name) => Some(resolve(name)?),
        None => None,
    };
    let term = match term {
        // `BT-117` and `117` are the same term.
        Some(t) => Some(
            t.trim_start_matches("BT-")
                .trim_start_matches("bt-")
                .parse::<u16>()
                .map(en16931::BtId)
                .map_err(|_| format!("not a business term: {t:?}. Try `BT-117` or `117`."))?,
        ),
        None => None,
    };
    let mut out = String::new();
    output::catalogue(&mut out, profile, term, format);
    write_out(None, out.as_bytes())?;
    Ok(ExitCode::SUCCESS)
}

// ── generate ─────────────────────────────────────────────────────────────────

fn generate(what: Generate) -> Result<ExitCode, String> {
    use clap::CommandFactory as _;
    let mut cmd = Cli::command();
    let mut out = Vec::new();
    match what {
        Generate::Man => man_page(cmd, &mut out).map_err(|e| format!("man: {e}"))?,
        shell => {
            let shell = match shell {
                Generate::Bash => clap_complete::Shell::Bash,
                Generate::Zsh => clap_complete::Shell::Zsh,
                Generate::Fish => clap_complete::Shell::Fish,
                Generate::PowerShell => clap_complete::Shell::PowerShell,
                Generate::Elvish => clap_complete::Shell::Elvish,
                Generate::Man => unreachable!("handled above"),
            };
            clap_complete::generate(shell, &mut cmd, "en16931", &mut out);
        }
    }
    write_out(None, &out)?;
    Ok(ExitCode::SUCCESS)
}

/// One page for every command. `clap_mangen` alone would list the commands as
/// pages of their own, which nothing writes.
fn man_page(cmd: clap::Command, out: &mut Vec<u8>) -> std::io::Result<()> {
    use std::io::Write as _;
    let mut cmd = cmd.disable_help_subcommand(true);
    cmd.build();
    let page = clap_mangen::Man::new(cmd.clone());
    page.render_title(out)?;
    page.render_name_section(out)?;
    page.render_synopsis_section(out)?;
    page.render_description_section(out)?;
    writeln!(out, ".SH COMMANDS")?;
    for sub in cmd.get_subcommands() {
        writeln!(out, ".SS {}", sub.get_name())?;
        let sub = clap_mangen::Man::new(sub.clone());
        let mut part = Vec::new();
        sub.render_description_section(&mut part)?;
        sub.render_synopsis_section(&mut part)?;
        sub.render_options_section(&mut part)?;
        sub.render_extra_section(&mut part)?;
        // Its sections are paragraphs of this one, and its preamble is there.
        for line in String::from_utf8_lossy(&part).lines() {
            if line.starts_with(".ie ") || line.starts_with(".el ") {
                continue;
            }
            writeln!(
                out,
                "{}",
                if line.starts_with(".SH ") {
                    ".PP"
                } else {
                    line
                }
            )?;
        }
    }
    writeln!(out, ".SH EXIT STATUS\n.nf\n{EXIT_STATUS}\n.fi")?;
    page.render_version_section(out)
}

// ── validate ─────────────────────────────────────────────────────────────────

fn validate(
    paths: &[PathBuf],
    policy: &Policy,
    format: ReportFormat,
    strict: bool,
    quiet: bool,
) -> Result<ExitCode, String> {
    // `ERROR` outranks `INVALID`.
    let mut worst = 0;
    let mut results = Vec::new();

    for path in paths {
        let Some(bytes) = or_report(input::bytes(path)) else {
            worst = ERROR;
            continue;
        };
        let received = en16931_formats::receive(&bytes, policy);
        let accepted = received.recommendation == Recommendation::Accept
            && !(strict && reports_anything(&received));
        if !accepted {
            worst = worst.max(INVALID);
        }
        results.push((path.clone(), received));
    }

    if !quiet {
        let mut out = String::new();
        output::validation(&mut out, &results, format);
        write_out(None, out.as_bytes())?;
    }
    Ok(ExitCode::from(worst))
}

/// Whether either report holds anything at all — what `--strict` fails on.
fn reports_anything(r: &en16931_formats::Received) -> bool {
    std::iter::once(&r.report_declared)
        .chain(&r.report_required)
        .any(|rep| rep.most_severe().is_some())
}

/// Resolve a profile by slug, display name, alias or BT-24, via the library's
/// parser.
fn resolve(name: &str) -> Result<&'static Profile, String> {
    name.parse()
        .map_err(|e: profiles::UnknownProfile| e.to_string())
}

/// `BR-CL-23=warning` → the rule and its new severity.
fn relevelling(arg: &str) -> Result<(&'static str, Severity), String> {
    let (rule, level) = arg
        .split_once('=')
        .ok_or("expected RULE=LEVEL, as BR-CL-23=warning")?;
    let level = level
        .parse()
        .map_err(|e: en16931::validation::UnknownSeverity| e.to_string())?;
    Ok((rule_id(rule)?, level))
}

/// The published spelling of a rule or restriction some profile runs.
fn rule_id(query: &str) -> Result<&'static str, String> {
    if let Some(rule) = registry::explain(query) {
        return Ok(rule.id.as_str());
    }
    if let Some((_, restriction)) = registry::explain_restriction(query) {
        return Ok(restriction.id());
    }
    Err(match en16931_formats::explain(query) {
        Some(rule) => format!(
            "{} is a syntax rule; only a check that `en16931 rules` lists can be set aside",
            rule.id
        ),
        None => unknown_rule(query),
    })
}

/// "No such rule", with the closest id there is.
fn unknown_rule(query: &str) -> String {
    // An older report cites them, and nothing close is the right answer.
    let old = query.trim().to_uppercase();
    if old.starts_with("BR-AF-") || old.starts_with("BR-AG-") {
        return format!(
            "no rule called {query:?}: since CEN 1.3.17 the IGIC rules are BR-IG-*, the IPSI \
             rules BR-IP-*"
        );
    }
    // The ids searched are the profiles'. A syntax rule's typo would be answered
    // with an unrelated one.
    if ["UBL", "CII", "PEPPOL"].iter().any(|p| old.starts_with(p)) {
        return format!("no rule or restriction called {query:?}");
    }
    // clap's own did-you-mean, over the ids instead of a flag's values.
    let ids = output::every_profile().flat_map(Profile::check_ids);
    let closest = clap::Command::new("")
        .no_binary_name(true)
        .arg(
            clap::Arg::new("rule")
                .allow_hyphen_values(true)
                .value_parser(PossibleValuesParser::new(ids)),
        )
        .try_get_matches_from([query.trim().to_uppercase()])
        .err()
        .and_then(|e| match e.get(ContextKind::SuggestedValue) {
            Some(ContextValue::String(id)) => Some(format!("; did you mean {id}?")),
            _ => None,
        });
    format!(
        "no rule or restriction called {query:?}{}",
        closest.unwrap_or_default()
    )
}

// ── convert ──────────────────────────────────────────────────────────────────

fn convert(
    path: &Path,
    to: TargetSyntax,
    allow_loss: bool,
    require: Option<&str>,
    out: Option<&Path>,
) -> Result<ExitCode, String> {
    let bytes = input::bytes(path)?;
    if let Some(name) = require {
        let policy = Policy {
            require: Some(resolve(name)?),
            ..Policy::default()
        };
        let received = en16931_formats::receive(&bytes, &policy);
        if received.recommendation != Recommendation::Accept {
            to_stderr(format_args!(
                "en16931: not converted: {}\n{received}",
                shown(path)
            ));
            return Ok(ExitCode::from(INVALID));
        }
    }

    let syntax = match to {
        TargetSyntax::Ubl => Syntax::Ubl,
        TargetSyntax::Cii => Syntax::Cii,
    };
    let loss = if allow_loss {
        Loss::Allow
    } else {
        Loss::Refuse
    };
    let converted = match en16931_formats::convert(&bytes, syntax, loss) {
        Ok(c) => c,
        Err(en16931_formats::ConvertError::Read(e)) => {
            return Err(format!("{}: {e}", shown(path)));
        }
        Err(en16931_formats::ConvertError::Lossy { lost }) => {
            to_stderr(format_args!(
                "en16931: {}: not converted — {} item(s) would be lost; \
                 --allow-loss converts and lists them",
                shown(path),
                lost.total()
            ));
            for e in &lost {
                to_stderr(format_args!("  {e}"));
            }
            for o in lost.omitted() {
                to_stderr(format_args!("  {o}"));
            }
            return Ok(ExitCode::from(INVALID));
        }
        Err(en16931_formats::ConvertError::Unwritable(u)) => {
            to_stderr(format_args!("en16931: {}: {u}", shown(path)));
            for e in &u.entries {
                to_stderr(format_args!("  {e}"));
            }
            for o in u.entries.omitted() {
                to_stderr(format_args!("  {o}"));
            }
            return Ok(ExitCode::from(INVALID));
        }
    };

    // Reader and writer entries go to stderr; stdout is only the document.
    for e in converted.report.entries().chain(&converted.written) {
        to_stderr(format_args!("en16931: {e}"));
    }
    for o in (converted.report.omitted()).chain(converted.written.omitted()) {
        to_stderr(format_args!("en16931: {o}"));
    }
    if !converted.report.is_valid() {
        to_stderr(format_args!(
            "en16931: the source is not valid as it declares itself; \
             `en16931 validate` says why"
        ));
    }
    write_out(out, converted.document.as_bytes())?;
    Ok(ExitCode::SUCCESS)
}

// ── extract ──────────────────────────────────────────────────────────────────

fn extract(path: &Path, out: Option<&Path>, limits: &zugferd::Limits) -> Result<ExitCode, String> {
    let bytes = input::bytes(path)?;
    let got = zugferd::extract(&bytes, limits).map_err(|e| format!("{}: {e}", shown(path)))?;
    for d in &got.divergence {
        to_stderr(format_args!("en16931: {d}"));
    }
    write_out(out, &got.xml)?;
    Ok(ExitCode::SUCCESS)
}

// ── embed ────────────────────────────────────────────────────────────────────

fn embed(
    pdf: &Path,
    invoice: &Path,
    out: &Path,
    profile: Option<&str>,
    relationship: RelationshipArg,
) -> Result<ExitCode, String> {
    use en16931::profiles::{En16931, XRechnung};
    use en16931::validation::profile::Validated;

    let pdf_bytes = input::bytes(pdf)?;
    let bytes = input::bytes(invoice)?;
    let model = if bytes.trim_ascii_start().starts_with(b"{") {
        serde_json::from_slice::<en16931::Invoice>(&bytes)
            .map_err(|e| format!("{}: {}", shown(invoice), Escaped(e)))?
    } else {
        en16931_formats::read(&bytes)
            .map_err(|e| format!("{}: {e}", shown(invoice)))?
            .invoice
    };
    let target = match profile {
        Some(name) => resolve(name)?,
        None => match profiles::classify(model.specification_id.as_deref()).profile() {
            Some(p) => p,
            None => {
                to_stderr(format_args!(
                    "en16931: {}: BT-24 names no profile this build knows; pass --profile en16931 or xrechnung",
                    shown(invoice)
                ));
                return Ok(ExitCode::from(INVALID));
            }
        },
    };
    let options = zugferd::EmbedOptions {
        relationship: match relationship {
            RelationshipArg::Alternative => zugferd::Relationship::Alternative,
            RelationshipArg::Source => zugferd::Relationship::Source,
        },
        ..zugferd::EmbedOptions::default()
    };
    let result = if std::ptr::eq(target, &profiles::EN16931) {
        match Validated::<En16931>::new(model) {
            Ok(proof) => zugferd::embed(&pdf_bytes, &proof, &options),
            Err(rejected) => return Ok(not_valid(invoice, rejected.report())),
        }
    } else if std::ptr::eq(target, &profiles::XRECHNUNG) {
        match Validated::<XRechnung>::new(model) {
            Ok(proof) => zugferd::embed(&pdf_bytes, &proof, &options),
            Err(rejected) => return Ok(not_valid(invoice, rejected.report())),
        }
    } else {
        to_stderr(format_args!(
            "en16931: {}: {} has no ZUGFeRD / Factur-X carrier; embed writes EN 16931 and XRechnung",
            shown(invoice),
            target.id
        ));
        return Ok(ExitCode::from(INVALID));
    };
    match result {
        Ok(hybrid) => {
            write_out(Some(out), &hybrid)?;
            Ok(ExitCode::SUCCESS)
        }
        Err(e) => {
            to_stderr(format_args!("en16931: {}: not embedded: {e}", shown(pdf)));
            Ok(ExitCode::from(INVALID))
        }
    }
}

/// An invoice that does not pass the profile it is embedded under.
fn not_valid(path: &Path, report: &en16931::ValidationReport) -> ExitCode {
    to_stderr(format_args!(
        "en16931: {}: not embedded — the invoice is not valid\n{report}",
        shown(path)
    ));
    ExitCode::from(INVALID)
}

// ── inspect ──────────────────────────────────────────────────────────────────

fn inspect(paths: &[PathBuf], format: Format) -> Result<ExitCode, String> {
    let loaded: Vec<_> = paths
        .iter()
        .filter_map(|path| or_report(input::load(path)))
        .collect();
    let mut out = String::new();
    match format {
        Format::Text => output::inspect_text(&mut out, &loaded),
        Format::Json => output::inspect_json(&mut out, &loaded),
    }
    write_out(None, out.as_bytes())?;
    Ok(ExitCode::from(if loaded.len() == paths.len() {
        0
    } else {
        ERROR
    }))
}

// ── diff ─────────────────────────────────────────────────────────────────────

/// Compare two documents as invoices, through the model, so different
/// syntaxes carrying the same invoice compare equal.
///
/// Exits `0` identical, `1` they differ, `2` one could not be read.
fn diff(left: &Path, right: &Path, format: Format) -> Result<ExitCode, String> {
    let a = input::load(left)?;
    let b = input::load(right)?;

    let differences = output::model_differences(&a.read.invoice, &b.read.invoice)?;
    let mut out = String::new();
    match format {
        Format::Text => output::diff_text(&mut out, &a, &b, &differences),
        Format::Json => output::diff_json(&mut out, &a, &b, &differences)?,
    }
    write_out(None, out.as_bytes())?;
    Ok(if differences.is_empty() {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(INVALID)
    })
}

// ── explain ──────────────────────────────────────────────────────────────────

fn explain(query: &str) -> Result<ExitCode, String> {
    let mut out = String::new();
    if let Some(rule) = registry::explain(query) {
        output::rule(&mut out, rule);
    } else if let Some((profile, restriction)) = registry::explain_restriction(query) {
        output::restriction(&mut out, profile, restriction);
    } else if let Some(rule) = en16931_formats::explain(query) {
        output::syntax_rule(&mut out, &rule);
    } else {
        return Err(unknown_rule(query));
    }
    write_out(None, out.as_bytes())?;
    Ok(ExitCode::SUCCESS)
}

/// `en16931 categories S O`: may these share one invoice? Takes no document.
fn categories(codes: &[String]) -> Result<ExitCode, String> {
    let mut cats = Vec::with_capacity(codes.len());
    for code in codes {
        let cat = en16931::VatCategory::from_code(code).ok_or_else(|| {
            // Built with `push_str`: `rustfmt` would bake indentation into a
            // `\`-continued literal.
            let known: Vec<&str> = en16931::VatCategory::ALL.iter().map(|c| c.code()).collect();
            let mut msg = format!("{code:?} is not a VAT category code. ");
            msg.push_str("EN 16931 has ten, and BR-CL-17 compares them literally, so they are ");
            msg.push_str("case-sensitive: ");
            msg.push_str(&known.join(", "));
            msg
        })?;
        cats.push(cat);
    }

    let mut out = String::new();
    output::categories(&mut out, &cats);
    write_out(None, out.as_bytes())?;
    Ok(match en16931::VatCategory::can_share_document(&cats) {
        Ok(()) => ExitCode::SUCCESS,
        Err(_) => ExitCode::from(INVALID),
    })
}

// ── shared ───────────────────────────────────────────────────────────────────

/// The value, or its error on standard error: the other paths go on.
fn or_report<T>(result: Result<T, String>) -> Option<T> {
    result
        .map_err(|message| to_stderr(format_args!("en16931: {message}")))
        .ok()
}

/// The one place anything reaches standard error. A failure to write there has
/// nowhere to be reported, and must not change the exit code.
fn to_stderr(line: std::fmt::Arguments<'_>) {
    use std::io::Write as _;
    let _ = writeln!(std::io::stderr().lock(), "{line}");
}

/// The one place anything reaches standard output (or `path`).
///
/// Not `println!`, which panics on a closed pipe; a broken pipe is silent here.
fn write_out(path: Option<&std::path::Path>, bytes: &[u8]) -> Result<(), String> {
    match path {
        Some(p) => std::fs::write(p, bytes).map_err(|e| format!("{}: {e}", shown(p))),
        None => {
            use std::io::Write as _;
            match std::io::stdout().write_all(bytes) {
                Ok(()) => Ok(()),
                Err(e) if is_broken_pipe(&e) => Ok(()),
                Err(e) => Err(format!("stdout: {e}")),
            }
        }
    }
}
