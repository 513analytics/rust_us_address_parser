//! Shows what the Rust trainer sees, for `parity/train_report.py`.
//!
//! ```text
//! train-trace rows XML...              the rows `train::train` uses, one JSON object per line
//! train-trace verbose OUT [--c1 F] XML...  train on those rows with crfs's progress output
//! train-trace train OUT XML...         `train::train` with the default options
//! train-trace parse MODEL              label each JSON string on stdin with `Parser`
//! ```

use std::collections::HashSet;
use std::error::Error;
use std::io::{BufRead, Write};

use usaddress_parser::train::{self, Example, Options};
use usaddress_parser::{__features, Parser};

fn rows(files: &[String]) -> Result<Vec<Example>, Box<dyn Error>> {
    let mut all = Vec::new();
    for file in files {
        all.extend(train::read_xml(file)?);
    }
    Ok(all)
}

fn unique(examples: Vec<Example>) -> Vec<Example> {
    let mut seen = HashSet::new();
    examples
        .into_iter()
        .filter(|e| seen.insert(e.clone()))
        .collect()
}

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (command, rest) = args.split_first().ok_or("no command")?;
    let mut out = std::io::stdout().lock();
    match command.as_str() {
        "rows" => {
            for example in unique(rows(rest)?) {
                let labels: Vec<&str> = example.labels().iter().map(|l| l.as_str()).collect();
                let row = serde_json::json!({
                    "text": example.text(), "tokens": example.tokens(), "labels": labels,
                });
                writeln!(out, "{row}")?;
            }
        }
        "verbose" => {
            let (model, mut files) = rest.split_first().ok_or("no output")?;
            let mut c1 = Options::default().c1;
            if let [flag, value, tail @ ..] = files
                && flag == "--c1"
            {
                c1 = value.parse()?;
                files = tail;
            }
            let mut trainer = crfs::Trainer::lbfgs();
            trainer.verbose(true);
            trainer.params_mut().set_c1(c1)?;
            trainer.params_mut().set_c2(Options::default().c2)?;
            for example in unique(rows(files)?) {
                let xseq: Vec<Vec<crfs::Attribute>> = __features(example.tokens())
                    .into_iter()
                    .map(|item| item.into_iter().map(crfs::Attribute::from).collect())
                    .collect();
                let labels: Vec<&str> = example.labels().iter().map(|l| l.as_str()).collect();
                trainer.append(&xseq, &labels)?;
            }
            drop(out);
            trainer.train(model.as_ref())?;
        }
        "train" => {
            let (model, files) = rest.split_first().ok_or("no output")?;
            let summary = train::train(&rows(files)?, &Options::default(), model)?;
            writeln!(out, "{summary:?}")?;
        }
        "parse" => {
            let parser = Parser::from_path(rest.first().ok_or("no model")?)?;
            for line in std::io::stdin().lock().lines() {
                let text: String = serde_json::from_str(&line?)?;
                let labels: Vec<&str> = parser
                    .parse(&text)
                    .iter()
                    .map(|(_, l)| l.as_str())
                    .collect();
                writeln!(out, "{}", serde_json::json!(labels))?;
            }
        }
        other => return Err(format!("unknown command {other}").into()),
    }
    Ok(())
}
