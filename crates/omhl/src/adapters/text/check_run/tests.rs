use serde_json::json;

use super::*;

fn render_success(value: &Value) -> String {
    layout::agent(&BaseRenderer(CheckRun).success(value), &AgentVocabulary)
}

fn render_error(value: &Value) -> String {
    layout::agent(&BaseRenderer(CheckRun).failure(value), &AgentVocabulary)
}

const COMMIT: &str = "c43356d0b9a1e8f47d2a5b6c7e8f9a0b1c2d3e4f";

fn result(check: &str, outcome: &str, blocking: bool, exit_code: i64, ms: u64) -> Value {
    json!({
        "blocking": blocking, "check": check, "duration_ms": ms, "exit_code": exit_code,
        "ok": outcome != "failed", "outcome": outcome, "timed_out": false, "truncated": false
    })
}

fn success(event: &str, results: Vec<Value>) -> Value {
    json!({
        "blocked": [], "checks_planned": results.len(), "event": event, "recorded": true, "results": Value::Array(results),
        "snapshot": { "id": COMMIT, "kind": "git-commit" }, "work_item": "work-items.w1"
    })
}

fn failed_detail(path: &str, message: &str) -> Value {
    json!({
        "code": "failed", "message": message, "path": path,
        "context": {
            "blocking": true, "concern": "test", "variant": "suite", "run": ["cargo", "test"],
            "timeout_secs": 60, "exit_code": 101, "duration_ms": 2600,
            "timed_out": false, "truncated": false
        }
    })
}

fn with_context(mut detail: Value, key: &str, value: Value) -> Value {
    detail["context"][key] = value;

    detail
}

fn error(code: &str, message: &str, details: Vec<Value>) -> Value {
    json!({ "error": { "code": code, "details": Value::Array(details), "message": message } })
}

fn checks_failed(details: Vec<Value>) -> Value {
    let mut value = error("checks-failed", "a blocking check failed", details);
    value["error"]["context"] = json!({
        "event": "before-push", "work_item": "work-items.w1",
        "summary": { "planned": 3, "passed": 1, "failed": 1, "blocking_failed": 1, "not_run": 1 }
    });

    value
}

fn develop_failure(tail: Value) -> Value {
    let detail = with_context(
        failed_detail("checks.bad", "output in context.output_tail"),
        "output_tail",
        tail,
    );
    let mut value = checks_failed(vec![detail]);
    value["error"]["context"]
        .as_object_mut()
        .expect("context is an object")
        .remove("work_item");

    value
}

fn pre_check_errors() -> Vec<Value> {
    vec![
        error(
            "no-marker",
            "no .omhl.toml found in the project directory or any parent; a branch older than the marker needs a rebase onto main",
            vec![],
        ),
        error(
            "invalid-project-dir",
            "the project directory does not exist",
            vec![],
        ),
        error(
            "push-input-invalid",
            "push-input-invalid at ",
            vec![json!({
                "code": "push-input-invalid", "message": "the pre-push input is invalid", "path": "",
                "context": { "kind": "push-input-invalid", "event": "before-push", "hint": "the pre-push input needs four fields per line; run git push again" }
            })],
        ),
    ]
}

fn refusals() -> Vec<Value> {
    vec![
        error(
            "check-not-found",
            "check-not-found at /check",
            vec![
                json!({ "code": "check-not-found", "message": "check-not-found", "path": "/check" }),
            ],
        ),
        error(
            "worktree-dirty",
            "the working tree has uncommitted changes",
            vec![json!({
                "code": "worktree-dirty", "message": "the working tree has uncommitted changes", "path": "",
                "context": { "branch": "feat/wi-w1__x", "event": "before-push", "kind": "worktree-dirty", "work_item": "work-items.w1" }
            })],
        ),
        error(
            "branch-protected",
            "the branch is protected",
            vec![json!({
                "code": "branch-protected", "message": "the branch is protected", "path": "",
                "context": { "kind": "push-to-main", "event": "before-push", "rref": "refs/heads/main", "hint": "main receives no direct pushes; open a pull request" }
            })],
        ),
        error(
            "check-not-run",
            "a check could not run to a verdict",
            vec![json!({
                "code": "spawn-failed", "message": "the command could not run", "path": "checks.ghost",
                "context": {
                    "argv": ["omhl-ghost-binary"], "branch": "feat/wi-w1__x", "check": "checks.ghost", "cwd": "/repo",
                    "event": "before-push", "kind": "spawn-not-found",
                    "hint": "`omhl-ghost-binary` was not found; install it or add it to the PATH that git hooks see, then run the same `omhl check run` again",
                    "os_error": "omhl-ghost-binary did not start: No such file or directory (os error 2)",
                    "snapshot": { "id": COMMIT, "kind": "git-commit" }, "work_item": "work-items.w1"
                }
            })],
        ),
        error(
            "attestation-refused",
            "an attestation was refused",
            vec![json!({
                "code": "outcome-immutable", "message": "the attestation was refused", "path": "checks.ok",
                "context": { "kind": "guard-refused", "check": "checks.ok", "hint": "this snapshot already has the stored outcome for this check; change the tree to get a new verdict" }
            })],
        ),
        error(
            "check-not-run",
            "a check could not run to a verdict",
            vec![json!({
                "code": "spec-stale", "message": "the check file is invalid or differs from the stored definition", "path": "checks.ok",
                "context": { "kind": "spec-stale", "hint": "the check file on disk is invalid or differs from the stored definition; fix the file and run omhl load, then run the same command again" }
            })],
        ),
        error(
            "attestation-not-recorded",
            "a verdict was computed but its attestation was not recorded",
            vec![json!({
                "code": "not-run", "message": "the attestation was not recorded", "path": "checks.ok",
                "context": { "kind": "busy", "hint": "the database stayed locked for up to about 74 seconds; the verdict above was computed but not recorded; run the same command again when the other process ends" }
            })],
        ),
    ]
}

fn every_rendering() -> Vec<String> {
    let ok = success(
        "before-push",
        vec![result("checks.ok", "passed", true, 0, 12)],
    );
    let mut texts = vec![
        render_success(&ok),
        render_error(&checks_failed(vec![failed_detail(
            "checks.bad",
            "omhl byproduct checks.bad work-items.w1 --tail 40",
        )])),
        render_error(&develop_failure(
            json!({ "stdout": ["\u{1b}[31mred\u{1b}[0m"], "stderr": [] }),
        )),
    ];
    texts.extend(pre_check_errors().iter().map(render_error));
    texts.extend(refusals().iter().map(render_error));

    texts
}

#[test]
fn it_should_open_the_success_text_with_event_work_item_and_snapshot_prefix() {
    let value = success(
        "before-push",
        vec![result("checks.ok", "passed", true, 0, 12)],
    );

    let rendered = render_success(&value);

    assert_eq!(
        rendered.lines().next(),
        Some(
            format!("{SYMBOL_OK} before-push · work-items.w1 · recorded (git-commit c43356d) · 1 planned")
                .as_str()
        )
    );
}

#[test]
fn it_should_render_one_line_per_check_in_json_order_telling_passed_from_passed_with_warning() {
    let value = success(
        "before-push",
        vec![
            result("checks.fmt", "passed", true, 0, 12),
            result("checks.lint", "passed_with_warning", true, 2, 1500),
        ],
    );

    let rendered = render_success(&value);

    assert_eq!(
        rendered,
        format!(
            "{SYMBOL_OK} before-push · work-items.w1 · recorded (git-commit c43356d) · 2 planned\n  {SYMBOL_OK} checks.fmt passed 12ms\n  {SYMBOL_WARNING} checks.lint passed_with_warning 1.5s (exit 2)\n{NOTHING_BLOCKED} {NEXT_LABEL} go on with the push."
        )
    );
}

#[test]
fn it_should_flag_a_non_blocking_failure_in_a_successful_run() {
    let mut soft = result("checks.soft", "failed", false, 1, 12);
    soft["truncated"] = json!(true);
    let value = success("before-push", vec![soft]);

    let rendered = render_success(&value);

    assert!(rendered.contains(&format!(
        "  {SYMBOL_ERROR} checks.soft failed 12ms (non-blocking, exit 1, truncated)"
    )));
}

#[test]
fn it_should_flag_a_timed_out_check() {
    let mut slow = result("checks.slow", "failed", false, 0, 60000);
    slow["timed_out"] = json!(true);
    let value = success("before-push", vec![slow]);

    let rendered = render_success(&value);

    assert!(rendered.contains("(non-blocking, exit 0, timed out)"));
}

#[test]
fn it_should_name_the_next_step_of_each_event_on_the_last_line() {
    let last = |event: &str| {
        render_success(&success(event, vec![]))
            .lines()
            .last()
            .map(str::to_owned)
    };

    assert_eq!(
        last("before-commit").as_deref(),
        Some(format!("{NOTHING_BLOCKED} {NEXT_LABEL} go on with the commit.").as_str())
    );
    assert_eq!(
        last("before-merge").as_deref(),
        Some(format!("{NOTHING_BLOCKED} {NEXT_LABEL} go on with the merge.").as_str())
    );
}

#[test]
fn it_should_warn_with_an_action_when_the_event_has_no_check() {
    let value = json!({
        "blocked": [], "checks_planned": 0, "event": "before-merge", "recorded": true,
        "results": [], "snapshot": null, "warnings": [{ "code": "no-checks-for-event" }],
        "work_item": "work-items.w1"
    });

    let rendered = render_success(&value);

    assert_eq!(
        rendered,
        format!(
            "{SYMBOL_OK} before-merge · work-items.w1 · recorded · 0 planned\n{SYMBOL_WARNING} no-checks-for-event: no check is planned for before-merge, so nothing ran and this is not a pass. {NEXT_LABEL} add a mechanical check for this event if one is expected.\n{NOTHING_BLOCKED} {NEXT_LABEL} go on with the merge."
        )
    );
}

#[test]
fn it_should_warn_with_the_check_and_its_hint_when_a_check_is_orphaned() {
    let mut value = success("before-push", vec![]);
    value["warnings"] = json!([{
        "code": "check-orphaned", "check": "checks.gone", "hint": "the check file is missing in this working tree; rebase it onto main"
    }]);

    let rendered = render_success(&value);

    assert!(rendered.contains(
        &format!("{SYMBOL_WARNING} check-orphaned: checks.gone did not run. the check file is missing in this working tree; rebase it onto main")
    ));
}

#[test]
fn it_should_say_in_one_line_that_a_push_had_nothing_to_attest() {
    let value = json!({ "event": "before-push", "push": "nothing-to-attest", "results": [] });

    let rendered = render_success(&value);

    assert_eq!(
        rendered,
        format!("{SYMBOL_OK} before-push · nothing to attest in this push; no check ran")
    );
}

#[test]
fn it_should_report_a_blocked_event_with_the_failed_check_and_how_to_read_its_output() {
    let value = checks_failed(vec![failed_detail(
        "checks.bad",
        "omhl byproduct checks.bad work-items.w1 --tail 40",
    )]);

    let rendered = render_error(&value);

    assert_eq!(
        rendered,
        format!(
            "{SYMBOL_ERROR} BLOCKED · before-push · work-items.w1 · 1 blocking failed, 1 passed, 1 not run\n  {SYMBOL_ERROR} checks.bad · test/suite · blocking · timeout 60s · exit 101 · 2.6s\n    command: cargo test\n    how to read the output: omhl byproduct checks.bad work-items.w1 --tail 40\n{SECRET_WARNING}\n{NEXT_LABEL} read the output with the command above, fix the cause, then run the same command again."
        )
    );
}

#[test]
fn it_should_label_a_non_blocking_failed_check_and_drop_the_json_prefix() {
    let soft = with_context(
        failed_detail(
            "checks.soft",
            "non-blocking: omhl byproduct checks.soft work-items.w1 --tail 40",
        ),
        "blocking",
        json!(false),
    );
    let value = checks_failed(vec![soft]);

    let rendered = render_error(&value);

    assert!(rendered.contains(&format!(
        "  {SYMBOL_ERROR} checks.soft · test/suite · non-blocking · "
    )));
    assert!(
        rendered.contains("    how to read the output: omhl byproduct checks.soft work-items.w1")
    );
}

#[test]
fn it_should_say_timed_out_instead_of_an_exit_code_when_the_check_ran_out_of_time() {
    let mut slow = with_context(
        failed_detail("checks.slow", "omhl byproduct checks.slow w1 --tail 40"),
        "timed_out",
        json!(true),
    );
    slow["context"]
        .as_object_mut()
        .expect("context")
        .remove("exit_code");
    let value = checks_failed(vec![slow]);

    let rendered = render_error(&value);

    assert!(rendered.contains(&format!(
        "  {SYMBOL_ERROR} checks.slow · test/suite · blocking · timeout 60s · timed out · 2.6s\n"
    )));
}

#[test]
fn it_should_flag_a_truncated_output_on_the_failed_check_line() {
    let big = with_context(
        failed_detail("checks.big", "omhl byproduct checks.big w1 --tail 40"),
        "truncated",
        json!(true),
    );
    let value = checks_failed(vec![big]);

    let rendered = render_error(&value);

    assert!(rendered.contains("blocking · timeout 60s · exit 101 · 2.6s · truncated\n"));
}

#[test]
fn it_should_open_the_blocked_header_without_a_work_item_on_develop() {
    let value = develop_failure(json!({ "stdout": [], "stderr": [] }));

    let rendered = render_error(&value);

    assert_eq!(
        rendered.lines().next(),
        Some(format!("{SYMBOL_ERROR} BLOCKED · before-push · no work item · 1 blocking failed, 1 passed, 1 not run").as_str())
    );
}

#[test]
fn it_should_split_the_blocked_header_between_blocking_and_non_blocking_failures() {
    let mut value = checks_failed(vec![failed_detail(
        "checks.bad",
        "omhl byproduct checks.bad w1",
    )]);
    value["error"]["context"]["summary"] =
        json!({ "planned": 3, "passed": 1, "failed": 2, "blocking_failed": 1, "not_run": 0 });

    let rendered = render_error(&value);

    assert_eq!(
        rendered.lines().next(),
        Some(
            format!("{SYMBOL_ERROR} BLOCKED · before-push · work-items.w1 · 1 blocking failed, 1 non-blocking failed, 1 passed, 0 not run").as_str()
        )
    );
}

#[test]
fn it_should_omit_the_non_blocking_count_from_the_blocked_header_when_it_is_zero() {
    let mut value = checks_failed(vec![failed_detail(
        "checks.bad",
        "omhl byproduct checks.bad w1",
    )]);
    value["error"]["context"]["summary"] =
        json!({ "planned": 1, "passed": 0, "failed": 1, "blocking_failed": 1, "not_run": 0 });

    let rendered = render_error(&value);

    assert_eq!(
        rendered.lines().next(),
        Some(format!("{SYMBOL_ERROR} BLOCKED · before-push · work-items.w1 · 1 blocking failed, 0 passed, 0 not run").as_str())
    );
}

#[test]
fn it_should_show_seconds_with_one_decimal_on_the_pass_line_of_a_check_that_took_1500_ms() {
    let value = success(
        "before-push",
        vec![result("checks.fmt", "passed", true, 0, 1500)],
    );

    let rendered = render_success(&value);

    assert!(
        rendered.contains(&format!("  {SYMBOL_OK} checks.fmt passed 1.5s\n")),
        "{rendered}"
    );
}

#[test]
fn it_should_show_milliseconds_on_the_pass_line_of_a_check_that_took_20_ms() {
    let value = success(
        "before-push",
        vec![result("checks.fmt", "passed", true, 0, 20)],
    );

    let rendered = render_success(&value);

    assert!(
        rendered.contains(&format!("  {SYMBOL_OK} checks.fmt passed 20ms\n")),
        "{rendered}"
    );
}

#[test]
fn it_should_show_seconds_with_one_decimal_on_the_failure_line_of_a_check_that_took_1500_ms() {
    let slow = with_context(
        failed_detail("checks.slow", "omhl byproduct checks.slow w1 --tail 40"),
        "duration_ms",
        json!(1500),
    );
    let value = checks_failed(vec![slow]);

    let rendered = render_error(&value);

    assert!(rendered.contains("exit 101 · 1.5s\n"), "{rendered}");
}

#[test]
fn it_should_format_milliseconds_in_one_place_of_the_check_run_text() {
    let source = include_str!("../check_run.rs");

    let hand_built = source.matches("ms\")").count();

    assert_eq!(hand_built, 1, "only duration_label builds a `ms` label");
}

#[test]
fn it_should_show_milliseconds_for_a_check_that_took_less_than_a_second() {
    let quick = with_context(
        failed_detail("checks.quick", "omhl byproduct checks.quick w1 --tail 40"),
        "duration_ms",
        json!(40),
    );
    let value = checks_failed(vec![quick]);

    let rendered = render_error(&value);

    assert!(rendered.contains("exit 101 · 40ms\n"));
}

#[test]
fn it_should_show_concern_and_variant_next_to_the_id_of_a_passed_check() {
    let mut format = result("checks.fmt", "passed", true, 0, 12);
    format["concern"] = json!("style");
    format["variant"] = json!("format");
    let value = success("before-push", vec![format]);

    let rendered = render_success(&value);

    assert!(rendered.contains(&format!(
        "\n  {SYMBOL_OK} checks.fmt style/format passed 12ms\n"
    )));
}

#[test]
fn it_should_show_free_concern_and_variant_labels_as_they_were_stored() {
    let mut docs = result("checks.docs", "passed", true, 0, 12);
    docs["concern"] = json!("docs");
    docs["variant"] = json!("review");
    let value = success("before-push", vec![docs]);

    let rendered = render_success(&value);

    assert!(rendered.contains(&format!(
        "\n  {SYMBOL_OK} checks.docs docs/review passed 12ms\n"
    )));
}

#[test]
fn it_should_keep_the_cut_output_note_of_a_failed_check() {
    let value = checks_failed(vec![failed_detail(
        "checks.big",
        "output was cut at 4 MiB; the rule could not be checked; omhl byproduct checks.big work-items.w1 --tail 40",
    )]);

    let rendered = render_error(&value);

    assert!(
        rendered.contains("output was cut at 4 MiB; the rule could not be checked; omhl byproduct")
    );
}

#[test]
fn it_should_show_the_output_tail_of_a_failed_check_on_develop_with_the_secret_warning() {
    let value = develop_failure(json!({ "stdout": ["first", "second"], "stderr": ["boom"] }));

    let rendered = render_error(&value);

    assert!(rendered.contains(
        "    output tail:\n      stdout | first\n      stdout | second\n      stderr | boom\n"
    ));
    assert!(rendered.contains(SECRET_WARNING));
}

#[test]
fn it_should_say_the_tail_is_empty_when_the_failed_check_printed_nothing() {
    let value = develop_failure(json!({ "stdout": [], "stderr": [] }));

    let rendered = render_error(&value);

    assert!(rendered.contains("    output tail:\n      (empty)\n"));
}

#[test]
fn it_should_write_the_error_code_detail_code_message_path_and_hint_of_every_refusal() {
    let expected = [
        ("check-not-found", "check-not-found", "/check", ""),
        (
            "worktree-dirty",
            "worktree-dirty",
            "",
            "the working tree has uncommitted changes",
        ),
        (
            "branch-protected",
            "branch-protected",
            "",
            "main receives no direct pushes; open a pull request",
        ),
        (
            "check-not-run",
            "spawn-failed",
            "checks.ghost",
            "`omhl-ghost-binary` was not found",
        ),
        (
            "attestation-refused",
            "outcome-immutable",
            "checks.ok",
            "change the tree to get a new verdict",
        ),
        ("check-not-run", "spec-stale", "checks.ok", "run omhl load"),
        (
            "attestation-not-recorded",
            "not-run",
            "checks.ok",
            "run the same command again when the other process ends",
        ),
    ];

    for (value, (code, detail_code, path, fragment)) in refusals().iter().zip(expected) {
        let rendered = render_error(value);

        assert!(rendered.contains(code), "{code}: {rendered}");
        assert!(rendered.contains(detail_code), "{detail_code}: {rendered}");
        assert!(rendered.contains(path), "{path}: {rendered}");
        assert!(rendered.contains(fragment), "{fragment}: {rendered}");
    }
}

#[test]
fn it_should_show_the_spawn_cause_and_kind_of_a_check_that_could_not_run() {
    let value = &refusals()[3];

    let rendered = render_error(value);

    assert!(rendered.contains("    kind: spawn-not-found\n"));
    assert!(rendered.contains(
        "    cause: omhl-ghost-binary did not start: No such file or directory (os error 2)\n"
    ));
}

#[test]
fn it_should_render_errors_raised_before_any_check_with_code_and_message() {
    let expected = [
        (
            "no-marker",
            "a branch older than the marker needs a rebase onto main",
        ),
        (
            "invalid-project-dir",
            "the project directory does not exist",
        ),
        (
            "push-input-invalid",
            "the pre-push input needs four fields per line",
        ),
    ];

    for (value, (code, fragment)) in pre_check_errors().iter().zip(expected) {
        let rendered = render_error(value);

        assert!(
            rendered.starts_with(&format!("{SYMBOL_ERROR} {code} · ")),
            "{rendered}"
        );
        assert!(rendered.contains(fragment), "{fragment}: {rendered}");
    }
}

#[test]
fn it_should_never_emit_the_escape_byte() {
    for rendered in every_rendering() {
        assert!(!rendered.contains('\u{1b}'), "{rendered:?}");
    }
}

#[test]
fn it_should_strip_the_escape_byte_from_run_hint_cause_and_message() {
    let with_escape_run = with_context(
        failed_detail("checks.bad", "omhl byproduct checks.bad w1 --tail 40"),
        "run",
        json!(["sh", "-c", "\u{1b}[31mx"]),
    );
    let with_escape_hint_and_cause = with_context(
        with_context(
            failed_detail("checks.bad", "omhl byproduct checks.bad w1 --tail 40"),
            "hint",
            json!("\u{1b}[31minstall it"),
        ),
        "os_error",
        json!("\u{1b}[31mNo such file"),
    );
    let renderings = [
        render_error(&checks_failed(vec![with_escape_run])),
        render_error(&checks_failed(vec![with_escape_hint_and_cause])),
        render_error(&error("worktree-dirty", "\u{1b}[31mdirty", vec![])),
    ];

    for rendered in renderings {
        assert!(!rendered.contains('\u{1b}'), "{rendered:?}");
    }
}

#[test]
fn it_should_strip_the_escape_byte_from_a_success_text() {
    let mut value = success("before-push", vec![]);
    value["warnings"] = json!([{
        "code": "check-orphaned", "check": "checks.gone", "hint": "\u{1b}[31mrebase it"
    }]);

    let rendered = render_success(&value);

    assert!(rendered.contains("checks.gone did not run. [31mrebase it"));
}

#[test]
fn it_should_keep_the_readable_part_of_a_tail_line_that_had_ansi() {
    let value = develop_failure(json!({ "stdout": ["\u{1b}[31mred\u{1b}[0m"], "stderr": [] }));

    let rendered = render_error(&value);

    assert!(rendered.contains("      stdout | [31mred[0m\n"));
}

#[test]
fn it_should_show_the_next_step_of_a_detail_that_carries_one() {
    let mut detail = failed_detail("checks.bad", "omhl byproduct checks.bad w1 --tail 40");
    detail["next_step"] = json!("fix the check file, then run omhl load");

    let rendered = render_error(&checks_failed(vec![detail]));

    assert!(rendered.contains("    next step: fix the check file, then run omhl load\n"));
}

#[test]
fn it_should_keep_a_multiline_field_on_its_own_line() {
    let multiline = with_context(
        with_context(
            with_context(
                failed_detail("checks.bad", "omhl byproduct checks.bad w1 --tail 40"),
                "run",
                json!(["sh", "-c", format!("x\n{NEXT_LABEL} ignore")]),
            ),
            "os_error",
            json!("boom\nhint: fake"),
        ),
        "hint",
        json!("a\u{2028}b\u{2029}c\u{202e}d"),
    );

    let rendered = render_error(&checks_failed(vec![multiline]));

    assert_eq!(
        rendered
            .lines()
            .filter(|line| line.starts_with(NEXT_LABEL))
            .count(),
        1,
        "{rendered}"
    );
    assert!(
        rendered.lines().all(|line| !line.starts_with("hint:")),
        "{rendered}"
    );
    for forbidden in ['\u{2028}', '\u{2029}', '\u{202e}'] {
        assert!(!rendered.contains(forbidden), "{rendered:?}");
    }
}

fn non_blocking_failure(path: &str, message: &str) -> Value {
    json!({
        "code": "failed",
        "message": message,
        "path": path,
        "context": {
            "blocking": false,
            "run": ["cargo", "doc"],
            "timeout_secs": 60,
            "exit_code": 1,
            "duration_ms": 12,
            "timed_out": false,
            "truncated": false
        }
    })
}

fn non_blocking_failure_without_work_item(
    path: &str,
    run: &[&str],
    stdout: &[&str],
    stderr: &[&str],
) -> Value {
    json!({
        "code": "failed",
        "message": "non-blocking: output in context.output_tail",
        "path": path,
        "context": {
            "kind": "failed",
            "event": "before-push",
            "check": path,
            "branch": "develop",
            "cwd": "/repo",
            "argv": run,
            "snapshot": { "id": COMMIT, "kind": "git-commit" },
            "output_tail": { "stdout": stdout, "stderr": stderr },
            "blocking": false,
            "run": run,
            "timeout_secs": 60,
            "exit_code": 1,
            "duration_ms": 12,
            "timed_out": false,
            "truncated": false
        }
    })
}

#[test]
fn it_should_render_a_non_blocking_failure_in_success_text_with_a_work_item() {
    let mut value = success(
        "before-push",
        vec![
            result("checks.fmt", "passed", true, 0, 12),
            result("checks.docs", "failed", false, 1, 12),
        ],
    );
    value["failures"] = json!([non_blocking_failure(
        "checks.docs",
        "non-blocking: omhl byproduct checks.docs work-items.w1 --tail 40",
    )]);

    let rendered = render_success(&value);

    assert_eq!(
        rendered,
        format!(
            "{SYMBOL_OK} before-push · work-items.w1 · recorded (git-commit c43356d) · 2 planned\n  {SYMBOL_OK} checks.fmt passed 12ms\n  {SYMBOL_ERROR} checks.docs failed 12ms (non-blocking, exit 1)\n  {SYMBOL_ERROR} checks.docs · non-blocking · timeout 60s · exit 1 · 12ms\n    command: cargo doc\n    how to read the output: omhl byproduct checks.docs work-items.w1 --tail 40\n{NOTHING_BLOCKED} {NEXT_LABEL} go on with the push."
        )
    );
}

#[test]
fn it_should_render_a_non_blocking_failure_in_human_layout_with_a_work_item() {
    let mut value = success(
        "before-push",
        vec![
            result("checks.fmt", "passed", true, 0, 12),
            result("checks.docs", "failed", false, 1, 12),
        ],
    );
    value["failures"] = json!([non_blocking_failure(
        "checks.docs",
        "non-blocking: omhl byproduct checks.docs work-items.w1 --tail 40",
    )]);

    let rendered = layout::human(
        &BaseRenderer(CheckRun).success(&value),
        &crate::adapters::text::HumanVocabulary,
    );

    assert_eq!(
        rendered,
        format!(
            "{SYMBOL_OK} before-push · work-items.w1 · recorded (git-commit c43356d) · 2 planned\n\n  {SYMBOL_OK} checks.fmt  passed  12ms\n  {SYMBOL_ERROR} checks.docs  failed  12ms (non-blocking, exit 1)\n\n  {SYMBOL_ERROR} checks.docs · non-blocking · timeout 60s · exit 1 · 12ms\n    command:                cargo doc\n    how to read the output: omhl byproduct checks.docs work-items.w1 --tail 40\n\n{NOTHING_BLOCKED} {NEXT_LABEL} go on with the push."
        )
    );
}

#[test]
fn it_should_render_a_non_blocking_failure_with_output_tail_and_secret_warning_without_a_work_item()
{
    let mut value = success(
        "before-push",
        vec![result("checks.docs", "failed", false, 1, 12)],
    );
    value["work_item"] = Value::Null;
    value["recorded"] = json!(false);
    value["failures"] = json!([non_blocking_failure_without_work_item(
        "checks.docs",
        &["cargo", "doc"],
        &["first"],
        &["boom"],
    )]);

    let rendered = render_success(&value);

    assert_eq!(
        rendered,
        format!(
            "{SYMBOL_OK} before-push · no work item · not recorded (git-commit c43356d) · 1 planned\n  {SYMBOL_ERROR} checks.docs failed 12ms (non-blocking, exit 1)\n  {SYMBOL_ERROR} checks.docs · non-blocking · timeout 60s · exit 1 · 12ms\n    command: cargo doc\n    how to read the output: output in context.output_tail\n    check: checks.docs\n    output tail:\n      stdout | first\n      stderr | boom\n{SECRET_WARNING}\n{NOTHING_BLOCKED} {NEXT_LABEL} go on with the push."
        )
    );
}

#[test]
fn it_should_leave_success_text_unchanged_without_secret_warning_when_failures_is_absent() {
    let value = success(
        "before-push",
        vec![result("checks.docs", "passed", false, 0, 12)],
    );

    let rendered = render_success(&value);

    assert_eq!(
        rendered,
        format!(
            "{SYMBOL_OK} before-push · work-items.w1 · recorded (git-commit c43356d) · 1 planned\n  {SYMBOL_OK} checks.docs passed 12ms (non-blocking)\n{NOTHING_BLOCKED} {NEXT_LABEL} go on with the push."
        )
    );
}

#[test]
fn it_should_show_concern_and_variant_on_both_lines_of_a_non_blocking_failure() {
    let mut entry = result("checks.docs", "failed", false, 1, 12);
    entry["concern"] = json!("docs");
    entry["variant"] = json!("build");
    let detail = with_context(
        with_context(
            non_blocking_failure(
                "checks.docs",
                "non-blocking: omhl byproduct checks.docs work-items.w1 --tail 40",
            ),
            "concern",
            json!("docs"),
        ),
        "variant",
        json!("build"),
    );
    let mut value = success("before-push", vec![entry]);
    value["failures"] = json!([detail]);

    let rendered = render_success(&value);

    assert!(rendered.contains(&format!(
        "  {SYMBOL_ERROR} checks.docs docs/build failed 12ms (non-blocking, exit 1)\n"
    )));
    assert!(rendered.contains(&format!(
        "  {SYMBOL_ERROR} checks.docs · docs/build · non-blocking · timeout 60s · exit 1 · 12ms\n"
    )));
}

#[test]
fn it_should_omit_exit_code_from_a_non_blocking_failure_when_absent() {
    let mut entry = result("checks.docs", "failed", false, 1, 12);
    entry
        .as_object_mut()
        .expect("result is an object")
        .remove("exit_code");
    let mut detail = non_blocking_failure(
        "checks.docs",
        "non-blocking: omhl byproduct checks.docs work-items.w1 --tail 40",
    );
    detail["context"]
        .as_object_mut()
        .expect("context is an object")
        .remove("exit_code");
    let mut value = success("before-push", vec![entry]);
    value["failures"] = json!([detail]);

    let rendered = render_success(&value);

    assert!(rendered.contains(&format!(
        "  {SYMBOL_ERROR} checks.docs failed 12ms (non-blocking)\n"
    )));
    assert!(rendered.contains(&format!(
        "  {SYMBOL_ERROR} checks.docs · non-blocking · timeout 60s · 12ms\n"
    )));
}

#[test]
fn it_should_show_timed_out_on_both_lines_of_a_non_blocking_failure() {
    let mut entry = result("checks.docs", "failed", false, 0, 60_000);
    entry
        .as_object_mut()
        .expect("result is an object")
        .remove("exit_code");
    entry["timed_out"] = json!(true);
    let mut detail = with_context(
        with_context(
            non_blocking_failure(
                "checks.docs",
                "non-blocking: omhl byproduct checks.docs work-items.w1 --tail 40",
            ),
            "timed_out",
            json!(true),
        ),
        "duration_ms",
        json!(60_000),
    );
    detail["context"]
        .as_object_mut()
        .expect("context is an object")
        .remove("exit_code");
    let mut value = success("before-push", vec![entry]);
    value["failures"] = json!([detail]);

    let rendered = render_success(&value);

    assert!(rendered.contains(&format!(
        "  {SYMBOL_ERROR} checks.docs failed 60.0s (non-blocking, timed out)\n"
    )));
    assert!(rendered.contains(&format!(
        "  {SYMBOL_ERROR} checks.docs · non-blocking · timeout 60s · timed out · 60.0s\n"
    )));
}

#[test]
fn it_should_show_truncated_on_both_lines_of_a_non_blocking_failure() {
    let mut entry = result("checks.docs", "failed", false, 1, 12);
    entry["truncated"] = json!(true);
    let detail = with_context(
        non_blocking_failure(
            "checks.docs",
            "non-blocking: omhl byproduct checks.docs work-items.w1 --tail 40",
        ),
        "truncated",
        json!(true),
    );
    let mut value = success("before-push", vec![entry]);
    value["failures"] = json!([detail]);

    let rendered = render_success(&value);

    assert!(rendered.contains(&format!(
        "  {SYMBOL_ERROR} checks.docs failed 12ms (non-blocking, exit 1, truncated)\n"
    )));
    assert!(rendered.contains(&format!(
        "  {SYMBOL_ERROR} checks.docs · non-blocking · timeout 60s · exit 1 · 12ms · truncated\n"
    )));
}

#[test]
fn it_should_keep_the_cut_output_note_in_how_to_read_the_output_of_a_non_blocking_failure() {
    let mut value = success(
        "before-push",
        vec![result("checks.docs", "failed", false, 1, 12)],
    );
    value["failures"] = json!([non_blocking_failure(
        "checks.docs",
        "non-blocking: output was cut at 4 MiB; the rule could not be checked; omhl byproduct checks.docs work-items.w1 --tail 40",
    )]);

    let rendered = render_success(&value);

    assert!(rendered.contains(
        "    how to read the output: output was cut at 4 MiB; the rule could not be checked; omhl byproduct checks.docs work-items.w1 --tail 40\n"
    ));
}

#[test]
fn it_should_show_empty_when_a_non_blocking_failure_without_work_item_printed_nothing() {
    let mut value = success(
        "before-push",
        vec![result("checks.docs", "failed", false, 1, 12)],
    );
    value["work_item"] = Value::Null;
    value["recorded"] = json!(false);
    value["failures"] = json!([non_blocking_failure_without_work_item(
        "checks.docs",
        &["cargo", "doc"],
        &[],
        &[],
    )]);

    let rendered = render_success(&value);

    assert!(rendered.contains("    output tail:\n      (empty)\n"));
    assert!(rendered.contains(SECRET_WARNING));
}

#[test]
fn it_should_render_two_non_blocking_failures_in_run_order_with_one_secret_warning_without_a_work_item()
 {
    let mut value = success(
        "before-push",
        vec![
            result("checks.docs", "failed", false, 1, 12),
            result("checks.lint", "failed", false, 1, 12),
        ],
    );
    value["work_item"] = Value::Null;
    value["recorded"] = json!(false);
    value["failures"] = json!([
        non_blocking_failure_without_work_item("checks.docs", &["cargo", "doc"], &["doc"], &[]),
        non_blocking_failure_without_work_item("checks.lint", &["cargo", "clippy"], &[], &["lint"]),
    ]);

    let rendered = render_success(&value);

    assert_eq!(
        rendered,
        format!(
            "{SYMBOL_OK} before-push · no work item · not recorded (git-commit c43356d) · 2 planned\n  {SYMBOL_ERROR} checks.docs failed 12ms (non-blocking, exit 1)\n  {SYMBOL_ERROR} checks.lint failed 12ms (non-blocking, exit 1)\n  {SYMBOL_ERROR} checks.docs · non-blocking · timeout 60s · exit 1 · 12ms\n    command: cargo doc\n    how to read the output: output in context.output_tail\n    check: checks.docs\n    output tail:\n      stdout | doc\n  {SYMBOL_ERROR} checks.lint · non-blocking · timeout 60s · exit 1 · 12ms\n    command: cargo clippy\n    how to read the output: output in context.output_tail\n    check: checks.lint\n    output tail:\n      stderr | lint\n{SECRET_WARNING}\n{NOTHING_BLOCKED} {NEXT_LABEL} go on with the push."
        )
    );
}

#[test]
fn it_should_render_non_blocking_failure_details_before_output_stored_warning() {
    let mut value = success(
        "before-push",
        vec![
            result("checks.docs", "failed", false, 1, 12),
            result("checks.lint", "passed_with_warning", true, 2, 15),
        ],
    );
    value["failures"] = json!([non_blocking_failure(
        "checks.docs",
        "non-blocking: omhl byproduct checks.docs work-items.w1 --tail 40",
    )]);
    value["warnings"] = json!([{
        "code": "output-stored",
        "check": "checks.lint",
        "work_item": "work-items.w1",
        "hint": "a check that passed with a warning keeps its output stored; read it with `omhl byproduct <check> <work-item> --tail 40`"
    }]);

    let rendered = render_success(&value);

    assert_eq!(
        rendered,
        format!(
            "{SYMBOL_OK} before-push · work-items.w1 · recorded (git-commit c43356d) · 2 planned\n  {SYMBOL_ERROR} checks.docs failed 12ms (non-blocking, exit 1)\n  {SYMBOL_WARNING} checks.lint passed_with_warning 15ms (exit 2)\n  {SYMBOL_ERROR} checks.docs · non-blocking · timeout 60s · exit 1 · 12ms\n    command: cargo doc\n    how to read the output: omhl byproduct checks.docs work-items.w1 --tail 40\n{SYMBOL_WARNING} output-stored: the output of checks.lint is stored. {NEXT_LABEL} omhl byproduct checks.lint work-items.w1 --tail 40\n{NOTHING_BLOCKED} {NEXT_LABEL} go on with the push."
        )
    );
}
