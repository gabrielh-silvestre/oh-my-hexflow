use crate::support;

use std::fs;
use std::path::Path;
use std::sync::mpsc::Receiver;
use std::time::Duration;

use omhl::app::error::AppError;
use omhl::app::{
    BashEvent, GuardOutcome, MergeToolEvent, ProviderAccess, WriteToolEvent, command_guard,
    merge_tool_guard, write_tool_warning,
};
use omhl::project::Env;
use omhl::runner::{RunError, RunReport, RunSpec};
use support::git::git_ok;
use support::runner::FakeRunner;
use tempfile::TempDir;

const SMALL_TIMEOUT: Duration = Duration::from_millis(50);
const PROVIDER_ON: &str = "version = 1\n\n[provider]\nname = \"github\"\n";
const PUSH_WARNING: &str = "protected-branch-push";
const UNREAD: &str = "default branch could not be read";

// CA-017 e CA-018: a leitura da branch padrão pelo `gh`, com o runner falso

fn repo(workflow: Option<&str>) -> TempDir {
    let dir = TempDir::new().expect("repo directory is created");
    fs::write(
        dir.path().join(".omhl.toml"),
        "version = 1\ntenant = \"acme\"\n",
    )
    .expect("marker is written");
    if let Some(text) = workflow {
        fs::create_dir_all(dir.path().join(".omhl")).expect("the .omhl folder is created");
        fs::write(dir.path().join(".omhl/workflow.toml"), text).expect("workflow is written");
    }
    for args in [
        &["init", "-q", "-b", "main"][..],
        &["config", "user.name", "Test Author"],
        &["config", "user.email", "author@example.com"],
        &[
            "remote",
            "add",
            "origin",
            "https://github.com/acme/widgets.git",
        ],
        &["add", "-A"],
        &["commit", "-q", "-m", "base"],
    ] {
        git_ok(dir.path(), args);
    }

    dir
}

fn view_argv() -> Vec<String> {
    [
        "gh",
        "repo",
        "view",
        "github.com/acme/widgets",
        "--json",
        "defaultBranchRef",
    ]
    .map(str::to_owned)
    .to_vec()
}

fn report(exit: i32, stdout: &str, timed_out: bool) -> Result<RunReport, RunError> {
    Ok(RunReport {
        exit_code: Some(exit),
        stdout: stdout.as_bytes().to_vec(),
        stderr: Vec::new(),
        timed_out,
        truncated: false,
        duration: Duration::ZERO,
    })
}

fn trunk() -> Result<RunReport, RunError> {
    report(0, "{\"defaultBranchRef\":{\"name\":\"trunk\"}}\n", false)
}

fn gh_answering(response: Result<RunReport, RunError>) -> (FakeRunner, Receiver<RunSpec>) {
    FakeRunner::new(vec![(view_argv(), response)])
}

fn guard(cwd: &Path, command: &str, runner: &FakeRunner) -> GuardOutcome {
    let event = BashEvent {
        cwd: cwd.to_path_buf(),
        command: command.to_owned(),
    };
    let access = ProviderAccess {
        runner,
        timeout: SMALL_TIMEOUT,
    };

    let env = Env {
        xdg_data_home: None,
        home: None,
        git_index_file: None,
        parent_pid: 1,
        claude_code: false,
        role: None,
        plugin_root: None,
        claude: Default::default(),
        session: None,
        gh_repo: None,
    };

    command_guard(&event, &access, &env).expect("the guard answers")
}

fn write(cwd: &Path, owner: &str, branch: Option<&str>, runner: &FakeRunner) -> GuardOutcome {
    let event = WriteToolEvent {
        cwd: cwd.to_path_buf(),
        owner: Some(owner.to_owned()),
        repo: Some("widgets".to_owned()),
        branch: branch.map(str::to_owned),
    };
    let access = ProviderAccess {
        runner,
        timeout: SMALL_TIMEOUT,
    };

    write_tool_warning(&event, &access).expect("the warning answers")
}

fn warned(outcome: &GuardOutcome) -> bool {
    outcome
        .context
        .iter()
        .any(|line| line.contains(PUSH_WARNING))
}

fn context_text(outcome: &GuardOutcome) -> String {
    outcome.context.join("\n")
}

fn calls(received: &Receiver<RunSpec>) -> Vec<RunSpec> {
    received.try_iter().collect()
}

// CA-017: aviso de push com a integração ligada

#[test]
fn it_should_call_gh_repo_view_once_for_a_push_to_another_branch() {
    let dir = repo(Some(PROVIDER_ON));
    let (runner, received) = gh_answering(trunk());

    guard(dir.path(), "git push origin trunk", &runner);

    let argvs: Vec<Vec<String>> = calls(&received).into_iter().map(|spec| spec.argv).collect();
    assert_eq!(argvs, vec![view_argv()]);
}

#[test]
fn it_should_warn_citing_the_default_branch_when_gh_answers_trunk() {
    let dir = repo(Some(PROVIDER_ON));
    let (runner, _received) = gh_answering(trunk());

    let outcome = guard(dir.path(), "git push origin trunk", &runner);

    assert!(warned(&outcome), "{}", context_text(&outcome));
    assert!(context_text(&outcome).contains("trunk"));
    assert_eq!(outcome.deny, None);
}

#[test]
fn it_should_warn_for_a_push_of_main_without_calling_gh() {
    let dir = repo(Some(PROVIDER_ON));
    let (runner, received) = gh_answering(trunk());

    let outcome = guard(dir.path(), "git push origin main", &runner);

    assert!(warned(&outcome));
    assert!(calls(&received).is_empty(), "gh is not started");
    assert_eq!(outcome.deny, None);
}

#[test]
fn it_should_warn_covering_main_when_gh_exits_one() {
    let dir = repo(Some(PROVIDER_ON));
    let (runner, _received) = gh_answering(report(1, "", false));

    let outcome = guard(dir.path(), "git push origin trunk", &runner);

    assert!(warned(&outcome));
    assert!(
        context_text(&outcome).contains(UNREAD),
        "{}",
        context_text(&outcome)
    );
    assert_eq!(outcome.deny, None);
}

#[test]
fn it_should_warn_covering_main_when_gh_runs_past_the_limit() {
    let dir = repo(Some(PROVIDER_ON));
    let (runner, _received) = gh_answering(report(0, "", true));

    let outcome = guard(dir.path(), "git push origin trunk", &runner);

    assert!(warned(&outcome));
    assert!(
        context_text(&outcome).contains(UNREAD),
        "{}",
        context_text(&outcome)
    );
    assert_eq!(outcome.deny, None);
}

#[test]
fn it_should_give_gh_the_time_limit_of_the_caller() {
    let dir = repo(Some(PROVIDER_ON));
    let (runner, received) = gh_answering(trunk());

    guard(dir.path(), "git push origin trunk", &runner);

    let timeouts: Vec<Duration> = calls(&received)
        .into_iter()
        .map(|spec| spec.timeout)
        .collect();
    assert_eq!(timeouts, vec![SMALL_TIMEOUT]);
}

#[test]
fn it_should_never_start_gh_and_not_warn_for_another_branch_with_the_integration_off() {
    let dir = repo(None);
    let (runner, received) = gh_answering(trunk());

    let outcome = guard(dir.path(), "git push origin trunk", &runner);

    assert!(calls(&received).is_empty(), "gh is not started");
    assert!(!warned(&outcome));
}

#[test]
fn it_should_remove_the_gh_variables_that_redirect_or_force_a_terminal() {
    let dir = repo(Some(PROVIDER_ON));
    let (runner, received) = gh_answering(trunk());

    guard(dir.path(), "git push origin trunk", &runner);

    let spec = calls(&received).remove(0);
    for name in ["GH_REPO", "GH_HOST", "GH_FORCE_TTY", "CLICOLOR_FORCE"] {
        assert!(
            spec.env_remove.iter().any(|removed| removed == name),
            "{name}"
        );
    }
}

#[test]
fn it_should_keep_gh_token_in_the_gh_environment() {
    let dir = repo(Some(PROVIDER_ON));
    let (runner, received) = gh_answering(trunk());

    guard(dir.path(), "git push origin trunk", &runner);

    let spec = calls(&received).remove(0);
    assert!(!spec.env_remove.iter().any(|removed| removed == "GH_TOKEN"));
}

#[test]
fn it_should_disable_the_gh_prompts() {
    let dir = repo(Some(PROVIDER_ON));
    let (runner, received) = gh_answering(trunk());

    guard(dir.path(), "git push origin trunk", &runner);

    let spec = calls(&received).remove(0);
    assert!(
        spec.env_set
            .contains(&("GH_PROMPT_DISABLED".to_owned(), "1".to_owned()))
    );
}

// CA-018: as três ferramentas do GitHub MCP que escrevem

#[test]
fn it_should_warn_without_decision_for_a_write_to_main_with_the_integration_on() {
    let dir = repo(Some(PROVIDER_ON));
    let (runner, _received) = gh_answering(trunk());

    let outcome = write(dir.path(), "acme", Some("main"), &runner);

    assert!(warned(&outcome));
    assert_eq!(outcome.deny, None);
}

#[test]
fn it_should_not_warn_for_a_write_to_main_without_the_integration() {
    let dir = repo(None);
    let (runner, _received) = gh_answering(trunk());

    let outcome = write(dir.path(), "acme", Some("main"), &runner);

    assert!(!warned(&outcome));
}

#[test]
fn it_should_not_warn_for_a_write_to_another_branch_with_the_integration_on() {
    let dir = repo(Some(PROVIDER_ON));
    let (runner, _received) = gh_answering(trunk());

    let outcome = write(dir.path(), "acme", Some("feat/x"), &runner);

    assert!(!warned(&outcome));
}

#[test]
fn it_should_warn_for_a_write_without_branch_as_a_possible_default_branch_target() {
    let dir = repo(Some(PROVIDER_ON));
    let (runner, _received) = gh_answering(trunk());

    let outcome = write(dir.path(), "acme", None, &runner);

    assert!(warned(&outcome));
    assert!(
        context_text(&outcome).contains("default branch"),
        "{}",
        context_text(&outcome)
    );
}

#[test]
fn it_should_warn_for_a_write_to_the_default_branch_of_the_origin_with_the_integration_on() {
    let dir = repo(Some(PROVIDER_ON));
    let (runner, _received) = gh_answering(trunk());

    let outcome = write(dir.path(), "acme", Some("trunk"), &runner);

    assert!(warned(&outcome));
    assert!(context_text(&outcome).contains("trunk"));
}

#[test]
fn it_should_not_start_gh_for_a_write_to_another_repository() {
    let dir = repo(Some(PROVIDER_ON));
    let (runner, received) = gh_answering(trunk());

    let outcome = write(dir.path(), "someone-else", Some("trunk"), &runner);

    assert!(!warned(&outcome));
    assert!(calls(&received).is_empty(), "gh is not started");
}

#[test]
fn it_should_still_warn_for_main_on_another_repository() {
    let dir = repo(Some(PROVIDER_ON));
    let (runner, _received) = gh_answering(trunk());

    let outcome = write(dir.path(), "someone-else", Some("main"), &runner);

    assert!(warned(&outcome));
}

// CA-039 e CA-040: a negação do merge direto (CMP-031, CMP-032)

const MERGE_POINTER: &str = "omhl merge <work-item> [--squash|--rebase]";
const MERGE_DENIAL: &str = "merge-through-omhl";
const BROKEN: &str = "version = 1\ncolour = true\n";
const PROVIDER_OFF: &str = "version = 1\n";

fn merge_guard(cwd: &Path) -> Result<GuardOutcome, AppError> {
    merge_guard_for(cwd, Some("acme"), Some("widgets"))
}

fn merge_guard_for(
    cwd: &Path,
    owner: Option<&str>,
    repo: Option<&str>,
) -> Result<GuardOutcome, AppError> {
    let event = MergeToolEvent {
        cwd: cwd.to_path_buf(),
        owner: owner.map(str::to_owned),
        repo: repo.map(str::to_owned),
    };

    merge_tool_guard(&event)
}

fn unmarked() -> TempDir {
    let dir = repo(None);
    fs::remove_file(dir.path().join(".omhl.toml")).expect("the marker is removed");

    dir
}

fn assert_merge_denied(outcome: &GuardOutcome) {
    let reason = outcome.deny.as_deref().unwrap_or_default();
    assert!(reason.starts_with(MERGE_DENIAL), "{reason}");
    assert!(reason.contains(MERGE_POINTER), "{reason}");
    assert!(reason.contains("GitHub"), "{reason}");
}

#[test]
fn it_should_deny_the_mcp_merge_pointing_to_omhl_merge_with_the_integration_on() {
    let dir = repo(Some(PROVIDER_ON));

    let outcome = merge_guard(dir.path()).expect("the guard answers");

    assert_merge_denied(&outcome);
}

#[test]
fn it_should_let_the_mcp_merge_pass_without_the_provider_table() {
    let dir = repo(Some(PROVIDER_OFF));

    let outcome = merge_guard(dir.path()).expect("the guard answers");

    assert_eq!(outcome, GuardOutcome::default());
}

#[test]
fn it_should_let_the_mcp_merge_pass_without_a_workflow_file() {
    let dir = repo(None);

    let outcome = merge_guard(dir.path()).expect("the guard answers");

    assert_eq!(outcome, GuardOutcome::default());
}

#[test]
fn it_should_let_the_mcp_merge_pass_without_the_marker() {
    let dir = unmarked();

    let outcome = merge_guard(dir.path()).expect("the guard answers");

    assert_eq!(outcome, GuardOutcome::default());
}

#[test]
fn it_should_fail_the_mcp_merge_guard_on_an_unreadable_workflow() {
    let dir = repo(Some(BROKEN));

    let outcome = merge_guard(dir.path());

    assert!(outcome.is_err(), "{outcome:?}");
}

#[test]
fn it_should_deny_each_recognized_gh_pr_merge_with_the_integration_on() {
    let dir = repo(Some(PROVIDER_ON));
    let (runner, _received) = gh_answering(trunk());
    let commands = [
        "gh pr merge 3",
        "gh pr merge --squash",
        "rtk proxy gh pr merge 3",
        "cd r && gh pr merge",
    ];

    let outcomes: Vec<GuardOutcome> = commands
        .iter()
        .map(|command| guard(dir.path(), command, &runner))
        .collect();

    outcomes.iter().for_each(assert_merge_denied);
}

#[test]
fn it_should_let_gh_pr_merge_pass_with_the_integration_off() {
    let dir = repo(Some(PROVIDER_OFF));
    let (runner, _received) = gh_answering(trunk());

    let outcome = guard(dir.path(), "gh pr merge 3", &runner);

    assert_eq!(outcome.deny, None);
}

#[test]
fn it_should_let_gh_pr_merge_pass_without_the_marker() {
    let dir = unmarked();
    let (runner, _received) = gh_answering(trunk());

    let outcome = guard(dir.path(), "gh pr merge 3", &runner);

    assert_eq!(outcome.deny, None);
}

#[test]
fn it_should_deny_gh_pr_merge_showing_the_error_of_an_unreadable_workflow() {
    let dir = repo(Some(BROKEN));
    let (runner, _received) = gh_answering(trunk());

    let outcome = guard(dir.path(), "gh pr merge 3", &runner);

    let reason = outcome.deny.unwrap_or_default();
    assert!(reason.contains("invalid-workflow-config"), "{reason}");
    assert!(reason.contains(MERGE_DENIAL), "{reason}");
    assert!(reason.contains(MERGE_POINTER), "{reason}");
}

#[test]
fn it_should_let_another_command_pass_with_an_unreadable_workflow() {
    let dir = repo(Some(BROKEN));
    let (runner, _received) = gh_answering(trunk());

    let outcome = guard(dir.path(), "git status", &runner);

    assert_eq!(outcome.deny, None);
}

#[test]
fn it_should_let_gh_pr_view_pass_with_the_integration_on() {
    let dir = repo(Some(PROVIDER_ON));
    let (runner, _received) = gh_answering(trunk());

    let outcome = guard(dir.path(), "gh pr view 3", &runner);

    assert_eq!(outcome.deny, None);
}

// EMD-040 e EMD-042: os leitores sem pedido não levam as credenciais do Enterprise

const GHE_ON: &str = "version = 1\n\n[provider]\nname = \"github\"\nhost = \"ghe.example.com\"\n";
const ENTERPRISE_TOKENS: [&str; 2] = ["GH_ENTERPRISE_TOKEN", "GITHUB_ENTERPRISE_TOKEN"];
const KEPT_TOKENS: [&str; 2] = ["GH_TOKEN", "GITHUB_TOKEN"];

fn ghe_repo() -> TempDir {
    let dir = repo(Some(GHE_ON));
    git_ok(
        dir.path(),
        &[
            "remote",
            "set-url",
            "origin",
            "https://ghe.example.com/acme/widgets.git",
        ],
    );

    dir
}

fn only_call(received: &Receiver<RunSpec>) -> RunSpec {
    let specs = calls(received);
    assert_eq!(specs.len(), 1, "one gh call");

    specs[0].clone()
}

fn removed(spec: &RunSpec, name: &str) -> bool {
    spec.env_remove.iter().any(|removed| removed == name)
}

#[test]
fn it_should_drop_the_enterprise_tokens_from_the_push_warning_on_another_host() {
    let dir = ghe_repo();
    let (runner, received) = gh_answering(trunk());

    guard(dir.path(), "git push origin trunk", &runner);

    let spec = only_call(&received);
    assert!(
        ENTERPRISE_TOKENS.iter().all(|name| removed(&spec, name)),
        "{:?}",
        spec.env_remove
    );
    assert!(
        !KEPT_TOKENS.iter().any(|name| removed(&spec, name)),
        "{:?}",
        spec.env_remove
    );
}

#[test]
fn it_should_drop_the_enterprise_tokens_from_the_mcp_write_warning_on_another_host() {
    let dir = ghe_repo();
    let (runner, received) = gh_answering(trunk());

    write(dir.path(), "acme", Some("trunk"), &runner);

    let spec = only_call(&received);
    assert!(
        ENTERPRISE_TOKENS.iter().all(|name| removed(&spec, name)),
        "{:?}",
        spec.env_remove
    );
    assert!(
        !KEPT_TOKENS.iter().any(|name| removed(&spec, name)),
        "{:?}",
        spec.env_remove
    );
}

#[test]
fn it_should_keep_the_push_warning_environment_of_today_on_github_com() {
    let dir = repo(Some(PROVIDER_ON));
    let (runner, received) = gh_answering(trunk());

    guard(dir.path(), "git push origin trunk", &runner);

    let spec = only_call(&received);
    assert!(
        !ENTERPRISE_TOKENS.iter().any(|name| removed(&spec, name)),
        "{:?}",
        spec.env_remove
    );
    assert!(
        !KEPT_TOKENS.iter().any(|name| removed(&spec, name)),
        "{:?}",
        spec.env_remove
    );
}

#[test]
fn it_should_keep_the_mcp_write_warning_environment_of_today_on_github_com() {
    let dir = repo(Some(PROVIDER_ON));
    let (runner, received) = gh_answering(trunk());

    write(dir.path(), "acme", Some("trunk"), &runner);

    let spec = only_call(&received);
    assert!(
        !ENTERPRISE_TOKENS.iter().any(|name| removed(&spec, name)),
        "{:?}",
        spec.env_remove
    );
}

// EMD-041 e EMD-042: uma branch padrão que o validador recusa não é lida

fn dashed() -> Result<RunReport, RunError> {
    report(
        0,
        "{\"defaultBranchRef\":{\"name\":\"--upload-pack=x\"}}\n",
        false,
    )
}

#[test]
fn it_should_warn_that_the_default_branch_could_not_be_read_for_a_dashed_name_on_push() {
    let dir = repo(Some(PROVIDER_ON));
    let (runner, _received) = gh_answering(dashed());

    let outcome = guard(dir.path(), "git push origin trunk", &runner);

    assert!(
        context_text(&outcome).contains(UNREAD),
        "{}",
        context_text(&outcome)
    );
}

#[test]
fn it_should_warn_that_the_default_branch_could_not_be_read_for_a_dashed_name_on_mcp_write() {
    let dir = repo(Some(PROVIDER_ON));
    let (runner, _received) = gh_answering(dashed());

    let outcome = write(dir.path(), "acme", Some("trunk"), &runner);

    assert!(
        context_text(&outcome).contains(UNREAD),
        "{}",
        context_text(&outcome)
    );
}

// CA-001 a CA-006 e CA-017 do merge-and-release-guards: o alvo do merge

const ACCEPTED_FLAG_FORM: &str = "-R/--repo [HOST/]OWNER/REPO";
const ACCEPTED_URL_FORM: &str = "https://HOST/OWNER/REPO/pull/N";

fn merge_deny(dir: &TempDir, command: &str) -> Option<String> {
    let (runner, _received) = gh_answering(trunk());

    guard(dir.path(), command, &runner).deny
}

fn without_origin() -> TempDir {
    let dir = repo(Some(PROVIDER_ON));
    git_ok(dir.path(), &["remote", "remove", "origin"]);

    dir
}

fn origin_on_another_host() -> TempDir {
    let dir = repo(Some(PROVIDER_ON));
    git_ok(
        dir.path(),
        &[
            "remote",
            "set-url",
            "origin",
            "https://ghe.example.com/acme/widgets.git",
        ],
    );

    dir
}

fn assert_each_denied(dir: &TempDir, commands: &[&str]) {
    for command in commands {
        let reason = merge_deny(dir, command).unwrap_or_else(|| panic!("expected deny: {command}"));
        assert!(reason.starts_with(MERGE_DENIAL), "{command}: {reason}");
        assert!(reason.contains(MERGE_POINTER), "{command}: {reason}");
        assert!(reason.contains("GitHub"), "{command}: {reason}");
    }
}

fn assert_each_let_through(dir: &TempDir, commands: &[&str]) {
    for command in commands {
        assert_eq!(merge_deny(dir, command), None, "{command}");
    }
}

#[test]
fn it_should_deny_gh_pr_merge_without_any_target() {
    let dir = repo(Some(PROVIDER_ON));
    let (runner, _received) = gh_answering(trunk());

    let outcome = guard(dir.path(), "gh pr merge 12", &runner);

    assert_merge_denied(&outcome);
}

#[test]
fn it_should_let_through_merges_of_another_repository_in_each_target_form() {
    let dir = repo(Some(PROVIDER_ON));
    let commands = [
        "gh pr merge 7 -R other/tools",
        "gh pr merge 7 --repo other/tools",
        "gh pr merge 7 --repo=other/tools",
        "gh pr merge 7 -Rother/tools",
        "gh pr merge 7 -R github.com/other/tools",
        "gh pr merge https://github.com/other/tools/pull/7",
        "GH_REPO=other/tools gh pr merge 7",
        "GH_REPO=acme/widgets gh pr merge 7 -R other/tools",
        "gh pr merge 7 -R ghe.example.com/acme/widgets",
    ];

    assert_each_let_through(&dir, &commands);
}

#[test]
fn it_should_deny_merges_of_this_repository_in_each_target_form() {
    let dir = repo(Some(PROVIDER_ON));
    let commands = [
        "gh pr merge 7 -R acme/widgets",
        "gh pr merge 7 --repo acme/widgets",
        "gh pr merge 7 --repo=acme/widgets",
        "gh pr merge 7 -Racme/widgets",
        "gh pr merge 7 -R github.com/acme/widgets",
        "gh pr merge https://github.com/acme/widgets/pull/7",
        "GH_REPO=acme/widgets gh pr merge 7",
        "GH_REPO=other/tools gh pr merge 7 -R acme/widgets",
    ];

    assert_each_denied(&dir, &commands);
}

#[test]
fn it_should_deny_this_repository_written_with_another_case_suffix_or_www_host() {
    let dir = repo(Some(PROVIDER_ON));
    let commands = [
        "gh pr merge 7 -R Acme/Widgets.git/",
        "gh pr merge 7 -R GitHub.com/acme/widgets",
        "gh pr merge 12 -R www.github.com/acme/widgets",
        "gh pr merge 12 -R WWW.GitHub.com/acme/widgets",
        "gh pr merge https://www.github.com/acme/widgets/pull/12",
        "GH_REPO=www.github.com/acme/widgets gh pr merge 12",
    ];

    assert_each_denied(&dir, &commands);
}

#[test]
fn it_should_deny_each_malformed_target() {
    let dir = repo(Some(PROVIDER_ON));
    let commands = [
        "gh pr merge 7 -R owner",
        "gh pr merge 7 -R a/b/c/d",
        "gh pr merge https://github.com/other/tools",
    ];

    assert_each_denied(&dir, &commands);
}

#[test]
fn it_should_deny_another_repository_when_origin_is_missing() {
    let dir = without_origin();

    let deny = merge_deny(&dir, "gh pr merge 7 -R other/tools");

    assert!(deny.is_some());
}

#[test]
fn it_should_deny_another_repository_when_origin_is_on_another_host() {
    let dir = origin_on_another_host();

    let deny = merge_deny(&dir, "gh pr merge 7 -R other/tools");

    assert!(deny.is_some());
}

#[test]
fn it_should_let_through_each_help_form_without_origin() {
    let dir = without_origin();
    let commands = [
        "gh pr merge --help",
        "gh pr merge -h",
        "gh pr merge --help=true",
    ];

    assert_each_let_through(&dir, &commands);
}

#[test]
fn it_should_let_through_gh_pr_merge_help_even_when_the_target_is_this_repository() {
    let dir = repo(Some(PROVIDER_ON));

    let deny = merge_deny(&dir, "gh pr merge -R acme/widgets --help");

    assert_eq!(deny, None);
}

#[test]
fn it_should_deny_merges_of_this_project_that_only_look_like_help_or_disable_auto() {
    let dir = repo(Some(PROVIDER_ON));
    let commands = [
        "gh pr merge 12 --help=false -R acme/widgets",
        "gh pr merge --disable-auto 12",
    ];

    assert_each_denied(&dir, &commands);
}

#[test]
fn it_should_list_the_accepted_target_forms_when_denying_a_malformed_target() {
    let dir = repo(Some(PROVIDER_ON));

    let reason = merge_deny(&dir, "gh pr merge 7 -R owner").unwrap_or_default();

    assert!(reason.contains(ACCEPTED_FLAG_FORM), "{reason}");
    assert!(reason.contains(ACCEPTED_URL_FORM), "{reason}");
}

#[test]
fn it_should_point_to_omhl_merge_when_denying_the_merge_of_this_project() {
    let dir = repo(Some(PROVIDER_ON));

    let reason = merge_deny(&dir, "gh pr merge 7 -R acme/widgets").unwrap_or_default();

    assert!(reason.contains("omhl merge"), "{reason}");
}

#[test]
fn it_should_deny_the_mcp_merge_of_this_project_with_case_differences() {
    let dir = repo(Some(PROVIDER_ON));

    let outcome =
        merge_guard_for(dir.path(), Some("ACME"), Some("Widgets")).expect("the guard answers");

    assert_merge_denied(&outcome);
}

#[test]
fn it_should_let_through_the_mcp_merge_of_another_repository() {
    let dir = repo(Some(PROVIDER_ON));

    let outcome =
        merge_guard_for(dir.path(), Some("other"), Some("tools")).expect("the guard answers");

    assert_eq!(outcome.deny, None);
}

#[test]
fn it_should_deny_the_mcp_merge_of_another_repository_when_origin_is_missing() {
    let dir = without_origin();

    let outcome =
        merge_guard_for(dir.path(), Some("other"), Some("tools")).expect("the guard answers");

    assert!(outcome.deny.is_some());
}

#[test]
fn it_should_deny_the_mcp_merge_of_another_repository_when_origin_is_on_another_host() {
    let dir = origin_on_another_host();

    let outcome =
        merge_guard_for(dir.path(), Some("other"), Some("tools")).expect("the guard answers");

    assert!(outcome.deny.is_some());
}

#[test]
fn it_should_deny_the_mcp_merge_listing_the_accepted_forms_when_the_call_names_no_repository() {
    let dir = repo(Some(PROVIDER_ON));

    let outcome = merge_guard_for(dir.path(), None, None).expect("the guard answers");

    let reason = outcome.deny.unwrap_or_default();
    assert!(reason.contains(ACCEPTED_FLAG_FORM), "{reason}");
    assert!(reason.contains(ACCEPTED_URL_FORM), "{reason}");
}

// CA-009 e CA-010: o aviso de escrita pelo MCP e o aviso de push

const NOT_THROUGH_HOOKS: &str = "does not go through the git hooks";
const BRANCH_PROTECTION: &str = "branch protection";
const HOOKS_BLOCK: &str = "only the installed git hooks block a direct push";

#[test]
fn it_should_say_only_the_github_branch_protection_blocks_an_mcp_write_to_a_protected_branch() {
    let dir = repo(Some(PROVIDER_ON));
    let (runner, _received) = gh_answering(trunk());

    let text = context_text(&write(dir.path(), "acme", Some("main"), &runner));

    assert!(text.starts_with(PUSH_WARNING), "{text}");
    assert!(text.contains(NOT_THROUGH_HOOKS), "{text}");
    assert!(text.contains(BRANCH_PROTECTION), "{text}");
    assert!(!text.contains(HOOKS_BLOCK), "{text}");
}

#[test]
fn it_should_say_only_the_github_branch_protection_blocks_an_mcp_write_without_branch() {
    let dir = repo(Some(PROVIDER_ON));
    let (runner, _received) = gh_answering(trunk());

    let text = context_text(&write(dir.path(), "acme", None, &runner));

    assert!(text.starts_with(PUSH_WARNING), "{text}");
    assert!(text.contains(NOT_THROUGH_HOOKS), "{text}");
    assert!(text.contains(BRANCH_PROTECTION), "{text}");
    assert!(!text.contains(HOOKS_BLOCK), "{text}");
}

#[test]
fn it_should_keep_saying_the_installed_git_hooks_block_a_direct_git_push() {
    let dir = repo(Some(PROVIDER_ON));
    let (runner, _received) = gh_answering(trunk());

    let outcome = guard(dir.path(), "git push origin main", &runner);

    assert!(
        context_text(&outcome).contains(HOOKS_BLOCK),
        "{}",
        context_text(&outcome)
    );
}
