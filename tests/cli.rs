//! The command-line interface.

#![cfg(feature = "cli")]

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use serde_json::Value;

const BIN: &str = env!("CARGO_BIN_EXE_usaddress-parser");
const REPEATED: &str = "1 Main St, 2 Oak St, Springfield, 3 Pine St";

fn run_with(args: &[&str], stdin: &[u8]) -> Output {
    let mut child = Command::new(BIN)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("start the binary");
    // The program may exit without reading, so a failed write is not an error.
    let _ = child.stdin.take().expect("stdin").write_all(stdin);
    child.wait_with_output().expect("wait")
}

fn run(args: &[&str]) -> Output {
    run_with(args, b"")
}

fn stdout(out: &Output) -> String {
    String::from_utf8(out.stdout.clone()).expect("UTF-8")
}

fn code(out: &Output) -> Option<i32> {
    out.status.code()
}

/// Exit status 2, a message on stderr and nothing on stdout.
fn assert_usage_error(args: &[&str]) {
    let out = run(args);
    assert_eq!(code(&out), Some(2), "{args:?}");
    assert!(out.stdout.is_empty(), "{args:?}");
    assert!(!out.stderr.is_empty(), "{args:?}");
}

/// A directory of its own, removed on drop.
struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Scratch {
        let path = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("cli-{name}"));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).expect("directory");
        Scratch(path)
    }

    fn path(&self, file: &str) -> String {
        self.0.join(file).to_str().expect("UTF-8 path").to_owned()
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn parse_prints_input_and_tokens_in_order() {
    let out = run(&["parse", "123 Main St"]);
    assert_eq!(code(&out), Some(0));
    assert_eq!(
        stdout(&out),
        "{\"input\":\"123 Main St\",\"tokens\":[\
         {\"token\":\"123\",\"label\":\"AddressNumber\"},\
         {\"token\":\"Main\",\"label\":\"StreetName\"},\
         {\"token\":\"St\",\"label\":\"StreetNamePostType\"}]}\n"
    );
}

#[test]
fn tag_keeps_the_order_of_keys_and_components() {
    let out = run(&["tag", "123 Main St"]);
    assert_eq!(code(&out), Some(0));
    assert_eq!(
        stdout(&out),
        "{\"input\":\"123 Main St\",\"address_type\":\"Street Address\",\"components\":{\
         \"AddressNumber\":\"123\",\"StreetName\":\"Main\",\"StreetNamePostType\":\"St\"}}\n"
    );
}

#[test]
fn a_repeated_label_exits_1_with_json_and_a_message() {
    let out = run(&["tag", REPEATED]);
    assert_eq!(code(&out), Some(1));
    let text = stdout(&out);
    assert!(text.starts_with(&format!(
        "{{\"input\":\"{REPEATED}\",\"error\":{{\"type\":\"RepeatedLabelError\",\"message\":"
    )));
    assert!(text.find("\"repeated_label\"") < text.find("\"tokens\""));
    let json: Value = serde_json::from_str(&text).expect("JSON");
    let error = &json["error"];
    assert_eq!(error["repeated_label"], "AddressNumber");
    assert_eq!(error["tokens"][0]["token"], "1");
    assert_eq!(error["tokens"][0]["label"], "AddressNumber");
    let message = error["message"].as_str().expect("message");
    assert!(message.contains("UNCERTAIN LABEL:"));
    assert!(String::from_utf8_lossy(&out.stderr).contains("UNCERTAIN LABEL:"));
}

#[test]
fn jsonl_answers_every_line_and_exits_0() {
    let input = format!("123 Main St\r\n\n{REPEATED}\nbad \u{e9}");
    let mut bytes = input.into_bytes();
    bytes.extend_from_slice(b" \xff byte\nlast");
    for command in ["parse", "tag"] {
        let out = run_with(&[command, "--jsonl"], &bytes);
        assert_eq!(code(&out), Some(0), "{command}");
        let lines: Vec<Value> = stdout(&out)
            .lines()
            .map(|l| serde_json::from_str(l).expect("JSON"))
            .collect();
        let inputs: Vec<&str> = lines.iter().filter_map(|l| l["input"].as_str()).collect();
        assert_eq!(
            inputs,
            [
                "123 Main St",
                "",
                REPEATED,
                "bad \u{e9} \u{fffd} byte",
                "last"
            ]
        );
        assert_eq!(lines[2]["error"].is_object(), command == "tag");
    }
}

#[test]
fn options_may_come_before_or_after_the_text() {
    let scratch = Scratch::new("options");
    let model = scratch.path("m.crfsuite");
    std::fs::copy(
        concat!(env!("CARGO_MANIFEST_DIR"), "/models/usaddr.crfsuite"),
        &model,
    )
    .expect("copy");
    let want = stdout(&run(&["tag", "123 Main St"]));
    let joined = format!("--model={model}");
    for args in [
        ["tag", "--model", &model, "123 Main St"].as_slice(),
        &["tag", "123 Main St", "--model", &model],
        &["tag", &joined, "123 Main St"],
        &["tag", "123 Main St", "--"],
    ] {
        assert_eq!(stdout(&run(args)), want, "{args:?}");
    }
    let out = run_with(&["parse", "--jsonl", "--model", &model], b"123 Main St\n");
    assert_eq!(stdout(&out), stdout(&run(&["parse", "123 Main St"])));
}

#[test]
fn double_dash_ends_the_options() {
    for text in ["-5 Main St", "--jsonl", "--help"] {
        let out = run(&["parse", "--", text]);
        assert_eq!(code(&out), Some(0), "{text}");
        let json: Value = serde_json::from_str(&stdout(&out)).expect("JSON");
        assert_eq!(json["input"], text);
    }
    assert_usage_error(&["parse", "-5 Main St"]);
}

#[test]
fn help_and_version_go_to_stdout() {
    for args in [
        [].as_slice(),
        &["--help"],
        &["-h"],
        &["parse", "--help"],
        &["tag", "123 Main St", "--help"],
        &["train", "--help"],
    ] {
        let out = run(args);
        assert_eq!(code(&out), Some(0), "{args:?}");
        assert!(stdout(&out).contains("USAGE:"), "{args:?}");
    }
    let out = run(&["--version"]);
    assert_eq!(code(&out), Some(0));
    assert_eq!(
        stdout(&out),
        format!("usaddress-parser {}\n", env!("CARGO_PKG_VERSION"))
    );
}

#[test]
fn usage_errors_exit_2_and_print_nothing_on_stdout() {
    for args in [
        ["nonsense"].as_slice(),
        &["parse"],
        &["parse", "a", "b"],
        &["parse", "--jsonl", "a"],
        &["parse", "--jsonl=1"],
        &["parse", "--jsonl", "--jsonl"],
        &["parse", "--model"],
        &["parse", "--type", "person", "a"],
        &["parse", "--bogus", "a"],
    ] {
        assert_usage_error(args);
    }
}

#[test]
fn an_unreadable_model_exits_2() {
    let scratch = Scratch::new("bad-model");
    let bad = scratch.path("bad.crfsuite");
    std::fs::write(&bad, b"not a model").expect("write");
    assert_usage_error(&["tag", "--model", &bad, "123 Main St"]);
    assert_usage_error(&["tag", "--model", &scratch.path("missing"), "--jsonl"]);
}

#[test]
fn a_closed_pipe_ends_quietly() {
    let mut child = Command::new(BIN)
        .args(["parse", "--jsonl"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("start");
    drop(child.stdout.take());
    let mut stdin = child.stdin.take().expect("stdin");
    // Far more output than a pipe holds; writing fails once the program has gone.
    let _ = stdin.write_all("123 Main St\n".repeat(20_000).as_bytes());
    drop(stdin);
    let mut message = String::new();
    child
        .stderr
        .take()
        .expect("stderr")
        .read_to_string(&mut message)
        .expect("read");
    assert_eq!(child.wait().expect("wait").code(), Some(0));
    assert!(message.is_empty(), "{message}");
}

#[cfg(not(feature = "train"))]
#[test]
fn train_without_the_feature_says_which_to_enable() {
    let out = run(&["train", "-o", "model", "data.xml"]);
    assert_eq!(code(&out), Some(2));
    assert!(out.stdout.is_empty());
    assert!(String::from_utf8_lossy(&out.stderr).contains("`train` feature"));
}

#[cfg(feature = "train")]
mod train {
    use super::*;

    const XML: &str = "<C>\n\
        <S><AddressNumber>123</AddressNumber> <StreetName>Main</StreetName></S>\n\
        <S><AddressNumber>123</AddressNumber> <StreetName>Main</StreetName></S>\n\
        <S><PlaceName>Reno</PlaceName> <StateName>NV</StateName></S>\n\
        </C>\n";

    #[test]
    fn train_writes_a_model_and_one_json_object() {
        let scratch = Scratch::new("train");
        let (xml, model) = (scratch.path("data.xml"), scratch.path("m.crfsuite"));
        std::fs::write(&xml, XML).expect("write");
        let output = format!("--output={model}");
        for args in [
            ["train", "-o", &model, &xml].as_slice(),
            &["train", &xml, "--output", &model, "--max-iterations=20"],
            &[
                "train",
                &output,
                "--c1",
                "0",
                "--c2=1",
                "--min-freq",
                "0",
                &xml,
            ],
        ] {
            let out = run(args);
            assert_eq!(code(&out), Some(0), "{args:?} {out:?}");
            assert_eq!(
                stdout(&out),
                format!(
                    "{{\"model\":{},\"examples_read\":3,\"duplicates_dropped\":1,\
                     \"examples_used\":2}}\n",
                    serde_json::to_string(&model).expect("JSON")
                ),
                "{args:?}"
            );
        }
        let out = run(&["tag", "--model", &model, "123 Main"]);
        assert_eq!(code(&out), Some(0));
    }

    #[test]
    fn train_errors() {
        let scratch = Scratch::new("train-errors");
        let (xml, model) = (scratch.path("data.xml"), scratch.path("m.crfsuite"));
        std::fs::write(&xml, XML).expect("write");

        // Usage errors.
        assert_usage_error(&["train", &xml]);
        assert_usage_error(&["train", "-o", &model]);
        assert_usage_error(&["train", "-o", &model, "--c1", "x", &xml]);
        assert_usage_error(&["train", "-o", &model, "--c1", "-1", &xml]);
        assert_usage_error(&["train", "-o", &model, "--max-iterations", "0", &xml]);
        // I/O errors.
        assert_usage_error(&["train", "-o", &model, &scratch.path("missing.xml")]);
        assert_usage_error(&["train", "-o", &scratch.path("no/dir/m"), &xml]);

        // Failed training: status 1, and an existing model is left alone.
        let bad = scratch.path("bad.xml");
        std::fs::write(&bad, "<C><S><Nope>x</Nope></S></C>").expect("write");
        std::fs::write(&model, b"old").expect("write");
        let out = run(&["train", "-o", &model, &xml, &bad]);
        assert_eq!(code(&out), Some(1));
        assert!(out.stdout.is_empty());
        let message = String::from_utf8_lossy(&out.stderr).into_owned();
        assert!(
            message.contains("bad.xml") && message.contains("row 1"),
            "{message}"
        );
        assert_eq!(std::fs::read(&model).expect("read"), b"old");
    }
}
