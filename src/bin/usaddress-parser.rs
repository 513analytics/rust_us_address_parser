//! Command-line interface of the `usaddress-parser` crate (feature `cli`).

use std::ffi::OsString;
use std::io::{self, BufRead, Write};
use std::path::PathBuf;
use std::process::ExitCode;

use serde::Serialize;
use serde::ser::{SerializeMap, Serializer};
use usaddress_parser::{Label, Parser, RepeatedLabelError, Tagged, parse, tag};

const NAME: &str = "usaddress-parser";

const USAGE: &str = "\
usaddress-parser: tag the parts of a US address (a Rust port of usaddress 0.5.16)

USAGE:
    usaddress-parser parse [OPTIONS] [TEXT]    label every token
    usaddress-parser tag   [OPTIONS] [TEXT]    group tokens into components
    usaddress-parser train [OPTIONS] -o MODEL XML...
    usaddress-parser --help | --version

Every input gives one JSON object on stdout. `usaddress-parser <COMMAND> --help` lists
the options of a command.
";

const PARSE_USAGE: &str = "\
USAGE:
    usaddress-parser parse [OPTIONS] [TEXT]
    usaddress-parser tag   [OPTIONS] [TEXT]

OPTIONS:
    --jsonl          read one input per line from stdin and write one JSON object per
                     line; not allowed together with TEXT
    --model PATH     use a custom model file instead of the embedded model
    --               end of options, so TEXT may start with \"-\"
    -h, --help       print this help

EXIT STATUS:
    0  success
    1  `tag` of a single TEXT found a repeated label (the JSON still goes to stdout);
       with --jsonl this is reported on its line and the status stays 0
    2  usage error, unreadable model or I/O error
";

const TRAIN_USAGE: &str = "\
USAGE:
    usaddress-parser train [OPTIONS] -o MODEL XML...

Train a model from parserator XML files. Needs the `train` feature.

OPTIONS:
    -o, --output PATH       where to write the model (required)
    --c1 F                  L1 regularization (default 0.1)
    --c2 F                  L2 regularization (default 0.01)
    --min-freq F            drop features seen less often than this (default 0)
    --max-iterations N      take at most N optimizer steps (default 1000)
    --                      end of options
    -h, --help              print this help

EXIT STATUS:
    0  success
    1  training failed (bad training data or trainer error)
    2  usage error or I/O error
";

/// A failure that ends the program with a message on stderr.
enum Failure {
    /// Exit status 2.
    Usage(String),
    /// Exit status 2.
    Fatal(String),
    /// Exit status 1.
    #[cfg(feature = "train")]
    Failed(String),
    /// Stdout was closed; exit quietly with status 0.
    PipeClosed,
}

fn output_error(e: io::Error) -> Failure {
    if e.kind() == io::ErrorKind::BrokenPipe {
        Failure::PipeClosed
    } else {
        Failure::Fatal(format!("writing stdout: {e}"))
    }
}

fn say(text: &str) -> Result<ExitCode, Failure> {
    let mut out = io::stdout().lock();
    out.write_all(text.as_bytes()).map_err(output_error)?;
    out.flush().map_err(output_error)?;
    Ok(ExitCode::SUCCESS)
}

fn complain(message: &str) {
    // Nothing is left to do if stderr cannot be written either.
    let _ = writeln!(io::stderr(), "{NAME}: {message}");
}

#[derive(Serialize)]
struct Token<'a> {
    token: &'a str,
    label: &'a str,
}

/// `(label, value)` pairs as a JSON object that keeps their order.
struct Components<'a>(&'a [(String, String)]);

impl Serialize for Components<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(Some(self.0.len()))?;
        for (label, value) in self.0 {
            map.serialize_entry(label, value)?;
        }
        map.end()
    }
}

#[derive(Serialize)]
struct Parsed<'a> {
    input: &'a str,
    tokens: Vec<Token<'a>>,
}

#[derive(Serialize)]
struct TaggedLine<'a> {
    input: &'a str,
    address_type: &'a str,
    components: Components<'a>,
}

#[derive(Serialize)]
struct ErrorLine<'a> {
    input: &'a str,
    error: ErrorBody<'a>,
}

#[derive(Serialize)]
struct ErrorBody<'a> {
    r#type: &'a str,
    message: String,
    repeated_label: &'a str,
    tokens: Vec<Token<'a>>,
}

fn write_json(out: &mut impl Write, value: &impl Serialize) -> Result<(), Failure> {
    let line = serde_json::to_string(value).map_err(|e| Failure::Fatal(format!("JSON: {e}")))?;
    writeln!(out, "{line}").map_err(output_error)
}

#[derive(Clone, Copy, PartialEq)]
enum Command {
    Parse,
    Tag,
}

/// The embedded model or the one of `--model`.
struct Engine(Option<Parser>);

impl Engine {
    fn parse(&self, s: &str) -> Vec<(String, Label)> {
        match &self.0 {
            Some(parser) => parser.parse(s),
            None => parse(s),
        }
    }

    fn tag(&self, s: &str) -> Result<Tagged, RepeatedLabelError> {
        match &self.0 {
            Some(parser) => parser.tag(s),
            None => tag(s),
        }
    }

    /// Write the line for one input; the error if `tag` found a repeated label.
    fn answer(
        &self,
        command: Command,
        input: &str,
        out: &mut impl Write,
    ) -> Result<Option<RepeatedLabelError>, Failure> {
        if command == Command::Parse {
            let parsed = self.parse(input);
            let tokens = parsed
                .iter()
                .map(|(token, label)| Token {
                    token,
                    label: label.as_str(),
                })
                .collect();
            write_json(out, &Parsed { input, tokens })?;
            return Ok(None);
        }
        match self.tag(input) {
            Ok(tagged) => {
                let line = TaggedLine {
                    input,
                    address_type: tagged.address_type.as_str(),
                    components: Components(&tagged.components),
                };
                write_json(out, &line)?;
                Ok(None)
            }
            Err(e) => {
                let tokens = e
                    .parsed_string
                    .iter()
                    .map(|(token, label)| Token { token, label })
                    .collect();
                let error = ErrorBody {
                    r#type: "RepeatedLabelError",
                    message: e.to_string(),
                    repeated_label: &e.repeated_label,
                    tokens,
                };
                write_json(out, &ErrorLine { input, error })?;
                Ok(Some(e))
            }
        }
    }
}

/// The arguments of one command.
#[derive(Default)]
struct Arguments {
    help: bool,
    /// `(name, value)`; the value is `None` for a flag.
    options: Vec<(String, Option<OsString>)>,
    positional: Vec<OsString>,
}

impl Arguments {
    fn read(args: &[OsString], flags: &[&str], with_value: &[&str]) -> Result<Arguments, Failure> {
        let mut read = Arguments::default();
        let mut rest = args.iter();
        while let Some(arg) = rest.next() {
            let text = arg.to_string_lossy();
            if text == "--" {
                read.positional.extend(rest.by_ref().cloned());
            } else if text == "-h" || text == "--help" {
                read.help = true;
            } else if text.len() > 1 && text.starts_with('-') {
                let (name, inline) = match arg.to_str().and_then(|a| a.split_once('=')) {
                    Some((name, value)) if name.starts_with("--") => {
                        (name.to_owned(), Some(OsString::from(value)))
                    }
                    _ => (text.into_owned(), None),
                };
                let name = if name == "-o" {
                    "--output".to_owned()
                } else {
                    name
                };
                let value = if flags.contains(&name.as_str()) {
                    if inline.is_some() {
                        return Err(Failure::Usage(format!("{name} takes no value")));
                    }
                    None
                } else if with_value.contains(&name.as_str()) {
                    let value = inline.or_else(|| rest.next().cloned());
                    Some(value.ok_or_else(|| Failure::Usage(format!("{name} needs a value")))?)
                } else {
                    return Err(Failure::Usage(format!("unknown option {name}")));
                };
                if read.options.iter().any(|(n, _)| *n == name) {
                    return Err(Failure::Usage(format!("{name} is given twice")));
                }
                read.options.push((name, value));
            } else {
                read.positional.push(arg.clone());
            }
        }
        Ok(read)
    }

    fn has(&self, name: &str) -> bool {
        self.options.iter().any(|(n, _)| n == name)
    }

    fn value(&self, name: &str) -> Option<&OsString> {
        self.options
            .iter()
            .find(|(n, _)| n == name)
            .and_then(|(_, v)| v.as_ref())
    }
}

fn run_parse(command: Command, args: &[OsString]) -> Result<ExitCode, Failure> {
    let args = Arguments::read(args, &["--jsonl"], &["--model"])?;
    if args.help {
        return say(PARSE_USAGE);
    }
    let jsonl = args.has("--jsonl");
    let text = match (jsonl, args.positional.as_slice()) {
        (true, []) => None,
        (false, [text]) => Some(text.to_string_lossy()),
        (true, _) => return Err(Failure::Usage("--jsonl does not take TEXT".to_owned())),
        (false, []) => return Err(Failure::Usage("give TEXT or --jsonl".to_owned())),
        (false, _) => {
            return Err(Failure::Usage(
                "more than one TEXT (quote an address that has spaces)".to_owned(),
            ));
        }
    };
    let engine = Engine(
        args.value("--model")
            .map(|path| {
                let path = PathBuf::from(path);
                Parser::from_path(&path)
                    .map_err(|e| Failure::Fatal(format!("{}: {e}", path.display())))
            })
            .transpose()?,
    );

    let mut out = io::BufWriter::new(io::stdout().lock());
    let mut code = ExitCode::SUCCESS;
    match text {
        Some(text) => {
            if let Some(error) = engine.answer(command, &text, &mut out)? {
                out.flush().map_err(output_error)?;
                complain(&error.to_string());
                code = ExitCode::from(1);
            }
        }
        None => {
            let mut stdin = io::stdin().lock();
            let mut line = Vec::new();
            loop {
                line.clear();
                let read = stdin
                    .read_until(b'\n', &mut line)
                    .map_err(|e| Failure::Fatal(format!("reading stdin: {e}")))?;
                if read == 0 {
                    break;
                }
                let line = line.strip_suffix(b"\n").unwrap_or(&line);
                let line = line.strip_suffix(b"\r").unwrap_or(line);
                engine.answer(command, &String::from_utf8_lossy(line), &mut out)?;
            }
        }
    }
    out.flush().map_err(output_error)?;
    Ok(code)
}

fn run_train(args: &[OsString]) -> Result<ExitCode, Failure> {
    let args = Arguments::read(
        args,
        &[],
        &["--output", "--c1", "--c2", "--min-freq", "--max-iterations"],
    );
    #[cfg(not(feature = "train"))]
    {
        match args {
            Ok(args) if args.help => say(TRAIN_USAGE),
            _ => Err(Failure::Fatal(
                "`train` is not in this build: enable the `train` feature, for example \
                 `cargo install usaddress-parser --features cli,train`"
                    .to_owned(),
            )),
        }
    }
    #[cfg(feature = "train")]
    {
        let args = args?;
        if args.help {
            say(TRAIN_USAGE)
        } else {
            training::run(&args)
        }
    }
}

#[cfg(feature = "train")]
mod training {
    use std::str::FromStr;

    use usaddress_parser::train::{self, Options, TrainError};

    use super::{Arguments, ExitCode, Failure, PathBuf, Serialize, io, output_error, write_json};

    #[derive(Serialize)]
    struct Report {
        model: String,
        examples_read: usize,
        duplicates_dropped: usize,
        examples_used: usize,
    }

    fn number<T: FromStr>(args: &Arguments, name: &str) -> Result<Option<T>, Failure> {
        args.value(name)
            .map(|value| {
                value.to_str().and_then(|v| v.parse().ok()).ok_or_else(|| {
                    Failure::Usage(format!(
                        "{name}: {:?} is not a valid number",
                        value.to_string_lossy()
                    ))
                })
            })
            .transpose()
    }

    fn failure(e: TrainError) -> Failure {
        match e {
            TrainError::Io { .. } => Failure::Fatal(e.to_string()),
            TrainError::Options(_) => Failure::Usage(e.to_string()),
            _ => Failure::Failed(e.to_string()),
        }
    }

    pub(super) fn run(args: &Arguments) -> Result<ExitCode, Failure> {
        let Some(out) = args.value("--output").map(PathBuf::from) else {
            return Err(Failure::Usage("-o/--output is required".to_owned()));
        };
        if args.positional.is_empty() {
            return Err(Failure::Usage("give at least one XML file".to_owned()));
        }
        let defaults = Options::default();
        let options = Options {
            c1: number(args, "--c1")?.unwrap_or(defaults.c1),
            c2: number(args, "--c2")?.unwrap_or(defaults.c2),
            min_freq: number(args, "--min-freq")?.unwrap_or(defaults.min_freq),
            max_iterations: number(args, "--max-iterations")?,
        };
        let mut examples = Vec::new();
        for file in &args.positional {
            examples.extend(train::read_xml(PathBuf::from(file)).map_err(failure)?);
        }
        let summary = train::train(&examples, &options, &out).map_err(failure)?;

        let mut stdout = io::stdout().lock();
        let report = Report {
            model: out.to_string_lossy().into_owned(),
            examples_read: summary.examples_read,
            duplicates_dropped: summary.duplicates_dropped,
            examples_used: summary.examples_used,
        };
        write_json(&mut stdout, &report)?;
        io::Write::flush(&mut stdout).map_err(output_error)?;
        Ok(ExitCode::SUCCESS)
    }
}

fn run(args: &[OsString]) -> Result<ExitCode, Failure> {
    let Some((first, rest)) = args.split_first() else {
        return say(USAGE);
    };
    match first.to_str() {
        Some("-h" | "--help") => say(USAGE),
        Some("-V" | "--version") => say(&format!("{NAME} {}\n", env!("CARGO_PKG_VERSION"))),
        Some("parse") => run_parse(Command::Parse, rest),
        Some("tag") => run_parse(Command::Tag, rest),
        Some("train") => run_train(rest),
        _ => Err(Failure::Usage(format!(
            "unknown command {:?}",
            first.to_string_lossy()
        ))),
    }
}

fn main() -> ExitCode {
    let args: Vec<OsString> = std::env::args_os().skip(1).collect();
    match run(&args) {
        Ok(code) => code,
        Err(Failure::PipeClosed) => ExitCode::SUCCESS,
        Err(Failure::Usage(message)) => {
            complain(&format!("{message}\nTry `{NAME} --help`."));
            ExitCode::from(2)
        }
        Err(Failure::Fatal(message)) => {
            complain(&message);
            ExitCode::from(2)
        }
        #[cfg(feature = "train")]
        Err(Failure::Failed(message)) => {
            complain(&message);
            ExitCode::from(1)
        }
    }
}
