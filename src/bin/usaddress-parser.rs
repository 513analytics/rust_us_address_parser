//! Command-line interface of the `usaddress-parser` crate (feature `cli`).

use std::io::{self, BufRead, Write};
use std::process::ExitCode;

use usaddress_parser::{parse, tag};

const USAGE: &str = "\
usaddress-parser: tag the parts of a US address (a Rust port of usaddress 0.5.16)

USAGE:
    usaddress-parser parse <ADDRESS>     label every token, as JSON
    usaddress-parser tag <ADDRESS>       group tokens into components, as JSON
    usaddress-parser parse --jsonl       read addresses from stdin, one per line,
    usaddress-parser tag --jsonl         and write one JSON object per line

OPTIONS:
    -h, --help       print this help
    -V, --version    print the version

Exit status of `tag <ADDRESS>` is 1 when the address has a repeated label (the JSON
error object is still printed to stdout). With --jsonl a repeated label is reported on
its line and does not change the exit status.
";

fn json_str(s: &str) -> String {
    serde_json::to_string(s).unwrap_or_else(|_| "\"\"".to_owned())
}

fn parse_json(address: &str, with_input: bool) -> String {
    let tokens: Vec<String> = parse(address)
        .iter()
        .map(|(t, l)| {
            format!(
                "{{\"token\":{},\"label\":{}}}",
                json_str(t),
                json_str(l.as_str())
            )
        })
        .collect();
    let input = if with_input {
        format!("\"input\":{},", json_str(address))
    } else {
        String::new()
    };
    format!("{{{input}\"tokens\":[{}]}}", tokens.join(","))
}

/// The JSON for `tag`, and whether it succeeded.
fn tag_json(address: &str, with_input: bool) -> (String, bool) {
    let input = if with_input {
        format!("\"input\":{},", json_str(address))
    } else {
        String::new()
    };
    match tag(address) {
        Ok(tagged) => {
            let components: Vec<String> = tagged
                .components
                .iter()
                .map(|(k, v)| format!("{}:{}", json_str(k), json_str(v)))
                .collect();
            (
                format!(
                    "{{{input}\"address_type\":{},\"components\":{{{}}}}}",
                    json_str(tagged.address_type.as_str()),
                    components.join(",")
                ),
                true,
            )
        }
        Err(e) => (
            format!(
                "{{{input}\"error\":\"RepeatedLabelError\",\"repeated_label\":{},\"message\":{}}}",
                json_str(&e.repeated_label),
                json_str(&e.to_string())
            ),
            false,
        ),
    }
}

fn run(args: &[String]) -> Result<ExitCode, String> {
    let rest: Vec<&str> = args.iter().map(String::as_str).collect();
    match rest.as_slice() {
        [] | ["-h" | "--help"] => {
            print!("{USAGE}");
            Ok(ExitCode::SUCCESS)
        }
        ["-V" | "--version"] => {
            println!("usaddress-parser {}", env!("CARGO_PKG_VERSION"));
            Ok(ExitCode::SUCCESS)
        }
        [cmd @ ("parse" | "tag"), "--jsonl"] => {
            let stdin = io::stdin();
            let mut out = io::BufWriter::new(io::stdout().lock());
            for line in stdin.lock().lines() {
                let line = line.map_err(|e| format!("reading stdin: {e}"))?;
                let line = line.strip_suffix('\r').unwrap_or(&line);
                let json = if *cmd == "parse" {
                    parse_json(line, true)
                } else {
                    tag_json(line, true).0
                };
                writeln!(out, "{json}").map_err(|e| format!("writing stdout: {e}"))?;
            }
            out.flush().map_err(|e| format!("writing stdout: {e}"))?;
            Ok(ExitCode::SUCCESS)
        }
        ["parse", address] => {
            println!("{}", parse_json(address, false));
            Ok(ExitCode::SUCCESS)
        }
        ["tag", address] => {
            let (json, ok) = tag_json(address, false);
            println!("{json}");
            Ok(if ok {
                ExitCode::SUCCESS
            } else {
                ExitCode::from(1)
            })
        }
        _ => Err(format!("unrecognized arguments\n\n{USAGE}")),
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
        Ok(code) => code,
        Err(message) => {
            eprintln!("usaddress-parser: {message}");
            ExitCode::from(2)
        }
    }
}
