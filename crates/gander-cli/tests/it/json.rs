//! JSON output: `--json` objects for files, stdin and directories, bounded and escaped.

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::helpers::{VALIDATORS_PY, arg, dir_with, gander, scratch, scratch_dir, text};

fn file_with(name: &str, content: &[u8]) -> PathBuf {
    let path = scratch(name);
    fs::write(&path, content).unwrap();
    path
}

/// Returns `s` as a JSON string literal.
fn quoted(s: &str) -> String {
    serde_json::to_string(s).unwrap()
}

/// Parses each line of `out` as a JSON object.
fn objects(out: &[u8]) -> Vec<Value> {
    text(out)
        .lines()
        .map(|line| {
            let value: Value = serde_json::from_str(line).unwrap();
            assert!(value.is_object(), "{line}");
            value
        })
        .collect()
}

/// Returns the only object `out` holds.
fn object(out: &[u8]) -> Value {
    let mut objects = objects(out);
    assert_eq!(objects.len(), 1, "{}", text(out));
    objects.remove(0)
}

#[test]
fn two_files_print_one_object_each_in_order() {
    let a = file_with("json-two-a.txt", b"a\n");
    let b = file_with("json-two-b.txt", b"b\n");
    let out = gander(&["--json", arg(&a), arg(&b)], b"");
    assert!(out.status.success());
    let objects = objects(&out.stdout);
    assert_eq!(objects.len(), 2);
    assert_eq!(objects[0]["source"], arg(&a));
    assert_eq!(objects[1]["source"], arg(&b));
    assert!(out.stderr.is_empty());
}

#[test]
fn unreadable_file_prints_no_object_and_exits_1() {
    let a = file_with("json-unreadable-a.txt", b"a\n");
    let missing = "/nonexistent/gander/x";
    let out = gander(&["--json", missing, arg(&a)], b"");
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(object(&out.stdout)["source"], arg(&a));
    assert!(text(&out.stderr).starts_with(&format!("gander: {missing}: ")));
}

#[test]
fn output_file_receives_the_object() {
    let a = file_with("json-o-a.txt", b"a\n");
    let sum = scratch("json-o-sum.json");
    let out = gander(&["--json", "-o", arg(&sum), arg(&a)], b"");
    assert!(out.status.success());
    assert!(out.stdout.is_empty());
    assert_eq!(object(&fs::read(&sum).unwrap())["source"], arg(&a));
}

#[test]
fn if_empty_keeps_only_empty_inputs() {
    let e = file_with("json-if-empty-e.txt", b"");
    let a = file_with("json-if-empty-a.txt", b"a\n");
    let out = gander(&["--json", "--if-empty", arg(&e), arg(&a)], b"");
    assert!(out.status.success());
    assert_eq!(object(&out.stdout)["source"], arg(&e));
}

#[test]
fn live_is_refused() {
    let out = gander(&["--json", "-l"], b"a\n");
    assert_eq!(out.status.code(), Some(2));
    assert!(out.stdout.is_empty());
    let err = text(&out.stderr);
    assert!(err.contains("--live") && err.contains("--json"), "{err}");
}

#[test]
fn schema_comes_first() {
    let a = file_with("json-schema-a.txt", b"a\n");
    let out = gander(&["--json", arg(&a)], b"");
    assert!(text(&out.stdout).starts_with(r#"{"schema":1,"#));
}

#[test]
fn two_line_file_object() {
    let a = file_with("json-exact-a.txt", b"a\nb\n");
    let expected = format!(
        r#"{{"schema":1,"source":{},"kind":"file","partial":false,"lines":2,"bytes":4,"format":null,"first":["a"],"last":["b"]}}"#,
        quoted(arg(&a))
    ) + "\n";
    for args in [&["--json"][..], &["--json", "--no-detect"]] {
        let out = gander(&[args, &[arg(&a)]].concat(), b"");
        assert!(out.status.success());
        assert_eq!(text(&out.stdout), expected, "{args:?}");
    }
}

#[test]
fn empty_file_object() {
    let e = file_with("json-empty.txt", b"");
    let o = object(&gander(&["--json", arg(&e)], b"").stdout);
    assert_eq!(o["lines"], 0);
    assert_eq!(o["bytes"], 0);
    assert_eq!(o["first"], Value::Array(vec![]));
    assert_eq!(o["last"], Value::Array(vec![]));
}

#[test]
fn samples_follow_n_and_never_overlap() {
    let out = gander(
        &["--json", "-n", "3", "-L", "in", "-"],
        b"a\r\nb\r\nc\r\nd\r\n",
    );
    assert!(out.status.success());
    let o = object(&out.stdout);
    assert_eq!(o["source"], "in");
    assert_eq!(o["first"], serde_json::json!(["a", "b", "c"]));
    assert_eq!(o["last"], serde_json::json!(["d"]));
}

#[test]
fn unterminated_last_line_counts() {
    let u = file_with("json-unterminated.txt", b"a\nb");
    let o = object(&gander(&["--json", arg(&u)], b"").stdout);
    assert_eq!(o["lines"], 2);
    assert_eq!(o["bytes"], 3);
}

#[test]
fn mixed_directory_object() {
    let d = dir_with(
        "json-dir-mixed",
        &[
            ("sub/a.rs", b"//! alpha\n"),
            ("sub/b.rs", b"b\nb\n"),
            ("x.txt", b"\n\n  hello\n"),
            ("y.bin", b"\0\x01"),
        ],
    );
    let expected = format!(
        r#"{{"schema":1,"source":{},"kind":"directory","partial":false,"files":4,"lines":6,"bytes":26,"unreadable":0,"hidden":0,"children":[{{"name":"sub","kind":"directory","files":2,"lines":3,"bytes":14,"unreadable":0}},{{"name":"x.txt","kind":"file","lines":3,"bytes":10,"hint":"hello"}},{{"name":"y.bin","kind":"binary","bytes":2}}]}}"#,
        quoted(arg(&d))
    ) + "\n";
    for n in ["1", "5"] {
        let out = gander(&["--json", "-n", n, arg(&d)], b"");
        assert!(out.status.success());
        assert_eq!(text(&out.stdout), expected, "-n {n}");
        assert!(out.stderr.is_empty());
    }
}

#[cfg(unix)]
#[test]
fn unreadable_child_object() {
    let d = dir_with(
        "json-dir-locked",
        &[("ok.txt", b"a\n"), ("locked.txt", b"b\n")],
    );
    crate::helpers::lock(&d.join("locked.txt"));
    if fs::read(d.join("locked.txt")).is_ok() {
        return; // root reads mode 000 files
    }
    let out = gander(&["--json", arg(&d)], b"");
    assert_eq!(out.status.code(), Some(1));
    let o = object(&out.stdout);
    assert_eq!(o["unreadable"], 1);
    assert!(
        o["children"]
            .as_array()
            .unwrap()
            .contains(&serde_json::json!({"name": "locked.txt", "kind": "unreadable"}))
    );
}

#[test]
fn hidden_entries_are_counted() {
    let h = dir_with("json-dir-hidden", &[("a.txt", b"a\n"), (".env", b"x\n")]);
    let o = object(&gander(&["--json", arg(&h)], b"").stdout);
    assert_eq!(o["hidden"], 1);
    let children = o["children"].as_array().unwrap();
    assert_eq!(children.len(), 1);
    assert_eq!(children[0]["name"], "a.txt");
}

#[test]
fn file_without_a_hint_has_null_hint() {
    let d = dir_with("json-dir-no-hint", &[("blank.txt", b"\n  \n")]);
    let o = object(&gander(&["--json", arg(&d)], b"").stdout);
    assert_eq!(o["children"][0]["hint"], Value::Null);
    assert!(text(&gander(&["--json", arg(&d)], b"").stdout).contains(r#""hint":null"#));
}

#[test]
fn long_sample_is_cut_to_width() {
    let w = file_with("json-width.txt", &[b'x'; 500]);
    let o = object(&gander(&["--json", "--width", "10", arg(&w)], b"").stdout);
    assert_eq!(o["first"], serde_json::json!(["xxxxxxxxx…"]));
}

#[test]
fn control_characters_are_escaped() {
    let c = file_with("json-control.txt", "\x1b[31mred\x7f\u{9b}\n".as_bytes());
    let out = gander(&["--json", arg(&c)], b"");
    let stdout = &out.stdout;
    assert!(
        text(stdout).contains(r#"["\u001b[31mred\u007f\u009b"]"#),
        "{}",
        text(stdout)
    );
    let (last, body) = stdout.split_last().unwrap();
    assert_eq!(*last, b'\n');
    assert!(!body.iter().any(|&b| b < 0x20 || b == 0x7f));
    assert!(
        !body
            .windows(2)
            .any(|w| w[0] == 0xc2 && (0x80..=0x9f).contains(&w[1]))
    );
    assert_eq!(object(stdout)["first"][0], "\x1b[31mred\x7f\u{9b}");
}

#[test]
fn invalid_utf8_becomes_replacement_character() {
    let b = file_with("json-invalid-utf8.txt", b"a\xffb\n");
    let out = gander(&["--json", arg(&b)], b"");
    assert!(text(&out.stdout).contains(r#""first":["a�b"]"#));
    assert_eq!(object(&out.stdout)["first"][0], "a\u{fffd}b");
}

#[test]
fn object_over_the_budget_is_replaced_by_the_skipped_line() {
    let a = file_with("json-budget-a.txt", b"a\n");
    let b = file_with("json-budget-b.txt", b"b\n");
    let alone = |p: &Path| gander(&["--json", arg(p)], b"").stdout;
    let (a_line, b_line) = (alone(&a), alone(&b));
    let limit = (a_line.len() + b_line.len() - 1).to_string();
    let out = gander(&["--json", "--max-output", &limit, arg(&a), arg(&b)], b"");
    assert!(out.status.success());
    assert_eq!(
        text(&out.stdout),
        format!("{}{{\"schema\":1,\"skipped\":1}}\n", text(&a_line))
    );
}

#[test]
fn directory_children_are_cut_with_a_more_count() {
    let big = scratch_dir("json-dir-big");
    for i in 0..1000 {
        fs::write(big.join(format!("file-{i:04}.txt")), b"line\n").unwrap();
    }
    let a = file_with("json-dir-big-a.txt", b"a\n");
    let out = gander(&["--json", "--max-output", "2000", arg(&big), arg(&a)], b"");
    assert!(out.status.success());
    let objects = objects(&out.stdout);
    assert_eq!(objects.len(), 2, "{}", text(&out.stdout));
    let kept = objects[0]["children"].as_array().unwrap().len() as u64;
    let more = objects[0]["more"].as_u64().unwrap();
    assert!(kept > 0 && more > 0);
    assert_eq!(kept + more, 1000);
    assert_eq!(objects[1], serde_json::json!({"schema": 1, "skipped": 1}));
    let first = text(&out.stdout).lines().next().unwrap();
    let more_key = format!(r#","more":{more}"#);
    assert!(first.len() + 1 - more_key.len() <= 2000);
}

#[test]
fn csv_object_names_delimiter_header_and_columns() {
    let s = file_with(
        "json-s.csv",
        b"date,customer,amount\n2026-01-02,Acme,12.50\n2026-01-03,Beta,3.10\n",
    );
    let out = gander(&["--json", arg(&s)], b"");
    assert!(out.status.success());
    assert_eq!(
        text(&out.stdout),
        format!(
            r#"{{"schema":1,"source":{},"kind":"file","partial":false,"lines":3,"bytes":64,"format":"csv","delimiter":",","header":true,"columns":["date","customer","amount"],"first":["2026-01-02,Acme,12.50"],"last":["2026-01-03,Beta,3.10"]}}"#,
            quoted(arg(&s))
        ) + "\n"
    );
}

#[test]
fn tsv_without_header_has_empty_columns() {
    let n = file_with("json-n.tsv", b"1\t2\n3\t4\n");
    let o = object(&gander(&["--json", arg(&n)], b"").stdout);
    assert_eq!(o["format"], "tsv");
    assert_eq!(o["delimiter"], "\t");
    assert_eq!(o["header"], false);
    assert_eq!(o["columns"], Value::Array(vec![]));
    assert_eq!(o["first"], serde_json::json!(["1\t2"]));
}

#[test]
fn json_lines_object_has_no_table_keys() {
    let o = object(&gander(&["--json", "-"], b"{\"a\":1}\n{\"a\":2}\n").stdout);
    assert_eq!(o["format"], "jsonl");
    for key in ["delimiter", "header", "columns"] {
        assert!(o.get(key).is_none(), "{key}");
    }
}

#[test]
fn binary_object_has_no_samples() {
    let b = file_with("json-b.bin", b"\0\x01\n");
    let out = gander(&["--json", arg(&b)], b"");
    assert_eq!(
        text(&out.stdout),
        format!(
            r#"{{"schema":1,"source":{},"kind":"file","partial":false,"lines":1,"bytes":3,"format":"binary","first":[],"last":[]}}"#,
            quoted(arg(&b))
        ) + "\n"
    );
}

#[test]
fn no_detect_object_is_plain_text() {
    let s = file_with(
        "json-nd.csv",
        b"date,customer,amount\n2026-01-02,Acme,12.50\n2026-01-03,Beta,3.10\n",
    );
    let o = object(&gander(&["--json", "--no-detect", arg(&s)], b"").stdout);
    assert_eq!(o["format"], Value::Null);
    for key in ["delimiter", "header", "columns"] {
        assert!(o.get(key).is_none(), "{key}");
    }
    assert_eq!(o["first"], serde_json::json!(["date,customer,amount"]));
}

/// The `q` fixture from the directory-query spec.
fn q(name: &str) -> PathBuf {
    dir_with(
        name,
        &[
            ("a.ts", b"a\n"),
            ("a.test.ts", b"t\n"),
            ("lib/b.ts", b"b\nb\n"),
            ("lib/_tests_/c.ts", b"c\n"),
            ("notes.md", b"# n\n"),
        ],
    )
}

#[test]
fn selection_with_file_lines() {
    let d = q("json-query-files");
    let args = [
        "--json",
        arg(&d),
        "--glob",
        "*.ts",
        "--glob",
        "!*.test.ts",
        "--glob",
        "!_tests_",
    ];
    let out = gander(&args, b"");
    assert!(out.status.success());
    assert_eq!(
        text(&out.stdout),
        format!(
            concat!(
                r#"{{"schema":1,"source":{},"kind":"directory","glob":["*.ts","!*.test.ts","!_tests_"],"#,
                r#""partial":false,"files":2,"lines":3,"bytes":6,"unreadable":0,"hidden":0,"#,
                r#""view":"files","children":["#,
                r#"{{"name":"lib/b.ts","kind":"file","lines":2,"bytes":4,"hint":"b"}},"#,
                r#"{{"name":"a.ts","kind":"file","lines":1,"bytes":2,"hint":"a"}}]}}"#,
                "\n"
            ),
            quoted(arg(&d))
        )
    );
}

#[test]
fn top_without_a_selection() {
    let d = q("json-query-top");
    let out = gander(&["--json", "--top", "1", arg(&d)], b"");
    let object = object(&out.stdout);
    assert!(object.get("glob").is_none(), "{object}");
    assert_eq!(object["view"], "files");
    let children = object["children"].as_array().unwrap();
    assert_eq!(children.len(), 1);
    assert_eq!(children[0]["name"], "lib/b.ts");
}

#[test]
fn fan_in_children_add_importers() {
    let d = dir_with(
        "json-fan-in",
        &[("a.py", b"x = 1\n"), ("b.py", b"import a\n")],
    );
    let out = gander(&["--json", "--by", "fan-in", arg(&d)], b"");
    let object = object(&out.stdout);
    assert_eq!(object["view"], "files");
    let children = object["children"].as_array().unwrap();
    assert_eq!(children.len(), 1);
    assert_eq!(children[0]["name"], "a.py");
    assert_eq!(children[0]["importers"], 1);
}

#[test]
fn group_lines() {
    let mut files: Vec<String> = (1..=20)
        .map(|i| format!("src/features/f{i:02}.ts"))
        .collect();
    files.extend((1..=4).map(|i| format!("src/lib/l{i}.ts")));
    files.push("src/main.ts".to_owned());
    let all: Vec<(&str, &[u8])> = files.iter().map(|p| (p.as_str(), &b"x\n"[..])).collect();
    let g = dir_with("json-query-groups", &all);
    let out = gander(&["--json", arg(&g), "--glob", "*.ts"], b"");
    let object = object(&out.stdout);
    assert_eq!(object["view"], "groups");
    let children = object["children"].as_array().unwrap();
    let direct: Value = serde_json::from_str(
        r#"{"name":"src/*","kind":"direct","files":1,"lines":1,"bytes":2,"unreadable":0}"#,
    )
    .unwrap();
    assert!(children.contains(&direct), "{object}");
    assert!(
        children
            .iter()
            .any(|c| c["name"] == "src/lib" && c["kind"] == "directory"),
        "{object}"
    );
}

#[test]
fn directory_without_a_query_has_no_query_keys() {
    let d = q("json-query-none");
    let object = object(&gander(&["--json", arg(&d)], b"").stdout);
    assert!(object.get("glob").is_none(), "{object}");
    assert!(object.get("view").is_none(), "{object}");
}

#[test]
fn hint_is_the_meaningful_line() {
    let d = dir_with("json-dir-meaningful", &[("validators.py", VALIDATORS_PY)]);
    let o = object(&gander(&["--json", arg(&d)], b"").stdout);
    assert_eq!(o["children"][0]["name"], "validators.py");
    assert_eq!(
        o["children"][0]["hint"],
        r#"EMPTY_VALUES = (None, "", [], (), {})"#
    );
}

/// Returns the `--json` object of the directory `dir`.
fn directory_object(dir: &Path) -> Value {
    let out = gander(&["--json", arg(dir)], b"");
    assert!(out.status.success(), "{}", text(&out.stderr));
    objects(&out.stdout).remove(0)
}

fn child<'a>(object: &'a Value, name: &str) -> &'a Value {
    object["children"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["name"] == name)
        .unwrap()
}

#[test]
fn described_child_has_description_and_package() {
    let d = dir_with(
        "json-purpose-described",
        &[(
            "count/Cargo.toml",
            b"[package]\nname = \"count\"\ndescription = \"Line counting\"\n",
        )],
    );
    let count = child(&directory_object(&d), "count").clone();
    assert_eq!(count["description"], "Line counting");
    assert_eq!(count["package"], "count");
    assert!(count.get("packages").is_none());
}

#[test]
fn counted_child_has_packages_and_no_description() {
    let files: Vec<String> = (1..=7).map(|i| format!("crates/c{i}/Cargo.toml")).collect();
    let files: Vec<(&str, &[u8])> = files
        .iter()
        .map(|p| (p.as_str(), &b"[package]\n"[..]))
        .collect();
    let d = dir_with("json-purpose-counted", &files);
    let crates = child(&directory_object(&d), "crates").clone();
    assert_eq!(crates["packages"], 7);
    assert!(crates.get("description").is_none());
    assert!(crates.get("package").is_none());
}

#[test]
fn argument_has_description_and_package() {
    let d = dir_with(
        "json-purpose-argument",
        &[(
            "pyproject.toml",
            b"[project]\nname = \"pydantic-ai\"\ndescription = \"AI Agent Framework\"\n",
        )],
    );
    let object = directory_object(&d);
    assert_eq!(object["description"], "AI Agent Framework");
    assert_eq!(object["package"], "pydantic-ai");
    assert_eq!(object["schema"], 1);
}
