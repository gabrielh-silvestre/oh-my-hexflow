use crate::support;

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::process::ExitCode;

use hexlog::ErrorCode;
use omhl::app::USAGE_ERROR;
use omhl::error::RuleCode;
use serde_json::Value;
use support::inproc::run_cli_at;
use tempfile::TempDir;

const GROUPS: [&str; 3] = ["friction", "protection", "omhl-failure"];
const REASON_MAX: usize = 155;

struct Report {
    exit: ExitCode,
    stdout: String,
    stderr: String,
    start_folder: TempDir,
    data_folder: TempDir,
}

/// `omhl report codes` from a folder without the marker and with an empty data folder.
fn report_codes(args: &[&str]) -> Report {
    let start_folder = TempDir::new().expect("the folder is created");
    let data_folder = TempDir::new().expect("the folder is created");

    let (exit, stdout, stderr) = run_cli_at(
        start_folder.path(),
        data_folder.path(),
        false,
        &[["report", "codes"].as_slice(), args].concat(),
        "",
    );

    Report {
        exit,
        stdout,
        stderr,
        start_folder,
        data_folder,
    }
}

fn json_report() -> (ExitCode, Value) {
    let report = report_codes(&["--format", "json"]);
    let value = serde_json::from_str(report.stdout.trim_end())
        .unwrap_or_else(|_| panic!("the output is JSON: {}", report.stderr));

    (report.exit, value)
}

/// Every entry of the JSON: the code, its group and its reason.
fn json_entries(value: &Value) -> Vec<(String, String, String)> {
    value["groups"]
        .as_array()
        .expect("the output has the groups")
        .iter()
        .flat_map(|group| {
            group["codes"]
                .as_array()
                .expect("the group has the codes")
                .iter()
                .map(move |entry| {
                    let field = |name: &str| {
                        entry[name]
                            .as_str()
                            .or_else(|| group[name].as_str())
                            .unwrap_or_else(|| panic!("the entry has {name}"))
                            .to_owned()
                    };

                    (field("code"), field("group"), field("reason"))
                })
        })
        .collect()
}

/// The codes of the text output, each with its group and its reason.
fn text_entries(stdout: &str) -> Vec<(String, String, String)> {
    let mut group = String::new();

    stdout
        .lines()
        .skip(1)
        .filter_map(|line| {
            let trimmed = line.trim();

            if trimmed == line {
                group = trimmed
                    .split_once(" · ")
                    .map_or(trimmed, |(name, _)| name)
                    .to_owned();

                return None;
            }
            let (code, reason) = trimmed.split_once(char::is_whitespace)?;

            Some((code.to_owned(), group.clone(), reason.trim().to_owned()))
        })
        .collect()
}

fn by_code(entries: &[(String, String, String)]) -> BTreeMap<String, (String, String)> {
    entries
        .iter()
        .map(|(code, group, reason)| (code.clone(), (group.clone(), reason.clone())))
        .collect()
}

fn declared_codes() -> Vec<String> {
    let rules = RuleCode::ALL.iter().map(|code| code.as_str());
    let store = ErrorCode::ALL.iter().map(|code| code.as_str());

    rules
        .chain(store)
        .chain([USAGE_ERROR])
        .map(str::to_owned)
        .collect()
}

#[test]
fn it_should_list_every_command_and_store_code_once_in_json() {
    let (exit, value) = json_report();

    let listed = BTreeSet::from_iter(json_entries(&value).into_iter().map(|(code, _, _)| code));
    let missing: Vec<String> = declared_codes()
        .into_iter()
        .filter(|code| !listed.contains(code))
        .collect();

    assert_eq!(exit, ExitCode::SUCCESS);
    assert_eq!(listed.len(), json_entries(&value).len());
    assert_eq!(missing, Vec::<String>::new());
}

#[test]
fn it_should_put_every_code_of_json_under_one_of_the_three_groups() {
    let (_, value) = json_report();

    let entries = json_entries(&value);
    let groups: Vec<String> = value["groups"]
        .as_array()
        .expect("the output has the groups")
        .iter()
        .map(|group| {
            group["group"]
                .as_str()
                .expect("the group has a name")
                .to_owned()
        })
        .collect();
    let without_group: Vec<String> = entries
        .iter()
        .filter(|(_, group, _)| !GROUPS.contains(&group.as_str()))
        .map(|(code, group, _)| format!("{code} under {group}"))
        .collect();

    assert_eq!(without_group, Vec::<String>::new());
    assert_eq!(groups, GROUPS);
}

#[test]
fn it_should_give_every_reason_of_json_from_one_to_155_characters() {
    let (_, value) = json_report();

    let out_of_range: Vec<String> = json_entries(&value)
        .into_iter()
        .filter(|(_, _, reason)| !(1..=REASON_MAX).contains(&reason.chars().count()))
        .map(|(code, _, reason)| format!("{code}: {reason}"))
        .collect();

    assert_eq!(out_of_range, Vec::<String>::new());
}

#[test]
fn it_should_place_the_codes_of_the_documented_sample_in_their_groups() {
    let (_, value) = json_report();

    let entries = by_code(&json_entries(&value));
    let group_of = |code: &str| entries.get(code).map(|(group, _)| group.as_str());

    assert_eq!(
        [
            group_of("compound-command"),
            group_of("usage-error"),
            group_of("confirmation-required"),
            group_of("BUSY"),
            group_of("spec-lock-unavailable"),
        ],
        [
            Some("friction"),
            Some("friction"),
            Some("protection"),
            Some("omhl-failure"),
            Some("omhl-failure"),
        ]
    );
}

#[test]
fn it_should_list_in_text_the_same_codes_in_the_same_groups_as_in_json() {
    let (_, value) = json_report();
    let text = report_codes(&[]);

    let from_json: BTreeMap<String, String> = by_code(&json_entries(&value))
        .into_iter()
        .map(|(code, (group, _))| (code, group))
        .collect();
    let from_text: BTreeMap<String, String> = text_entries(&text.stdout)
        .into_iter()
        .map(|(code, group, _)| (code, group))
        .collect();

    assert_eq!(from_text, from_json);
}

#[test]
fn it_should_show_in_text_the_reason_of_each_code_that_json_gives() {
    let (_, value) = json_report();
    let text = report_codes(&[]);

    let from_json: BTreeMap<String, String> = json_entries(&value)
        .into_iter()
        .map(|(code, _, reason)| (code, reason))
        .collect();
    let from_text: BTreeMap<String, String> = text_entries(&text.stdout)
        .into_iter()
        .map(|(code, _, reason)| (code, reason))
        .collect();

    assert_eq!(from_text, from_json);
}

#[test]
fn it_should_work_outside_a_project_and_create_no_file() {
    let text = report_codes(&[]);
    let json = report_codes(&["--format", "json"]);

    let roots = [
        &text.start_folder,
        &text.data_folder,
        &json.start_folder,
        &json.data_folder,
    ];
    let files_per_folder: Vec<usize> = roots
        .iter()
        .map(|root| {
            fs::read_dir(root.path())
                .expect("the folder can be read")
                .count()
        })
        .collect();

    assert_eq!(
        (text.exit, json.exit),
        (ExitCode::SUCCESS, ExitCode::SUCCESS)
    );
    assert_eq!((text.stderr, json.stderr), (String::new(), String::new()));
    assert_eq!(files_per_folder, vec![0; roots.len()]);
}
