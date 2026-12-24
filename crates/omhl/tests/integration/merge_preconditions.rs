use std::fs;
use std::path::PathBuf;
use std::time::Duration;

use crate::support;
use hexcore::SemanticId;
use omhl::app::action::Action;
use omhl::provider::Strategy;
use omhl::runner::{RunError, RunErrorKind};
use serde_json::json;
use support::agent_author;
use support::forge::forge;
use support::gh::{API_HELP_WITHOUT_SLURP, HELP_WITHOUT_PIN};
use support::gh_mock::{GhMock, MERGE_COMMIT, err_report, ok_report, pr_json, state_json};
use support::git::git_ok;
use support::merge::{PROVIDER_ON, W2_BRANCH};
use support::merge_app::{
    MergeCase, ORIGIN, W1, W1_BRANCH, chore_work_item_data, dispatch_with_git, project_with_origin,
};
use support::nesting::{PARENT_BRANCH, commit_all, divided_parent, parent_premise};
use support::omhl::node_item;
use support::spec::write_valid_spec;

#[test]
fn it_should_refuse_blank_force_note_before_calling_gh() {
    let case = MergeCase::new(Some(PROVIDER_ON));

    let error = case
        .merge(W1, Strategy::Merge, Some("   "))
        .expect_err("blank note is refused");

    assert_eq!(
        error,
        json!({
            "error": {
                "code": "INVALID_INPUT",
                "message": "must have 1 to 500 characters and not only whitespace",
                "details": [{
                    "path": "/note",
                    "code": "INVALID_INPUT",
                    "message": "must have 1 to 500 characters and not only whitespace",
                }],
                "context": {
                    "steps": [{ "step": "lookup" }],
                    "next": "fix the cause and run omhl merge again",
                },
            }
        })
    );
    assert_eq!(case.calls().len(), 0);
}

#[test]
fn it_should_refuse_501_char_force_note_before_calling_gh() {
    let case = MergeCase::new(Some(PROVIDER_ON));
    let long_note = "a".repeat(501);

    let error = case
        .merge(W1, Strategy::Merge, Some(&long_note))
        .expect_err("501-char note is refused");

    assert_eq!(
        error,
        json!({
            "error": {
                "code": "INVALID_INPUT",
                "message": "must have 1 to 500 characters and not only whitespace",
                "details": [{
                    "path": "/note",
                    "code": "INVALID_INPUT",
                    "message": "must have 1 to 500 characters and not only whitespace",
                }],
                "context": {
                    "steps": [{ "step": "lookup" }],
                    "next": "fix the cause and run omhl merge again",
                },
            }
        })
    );
    assert_eq!(case.calls().len(), 0);
}

#[test]
fn it_should_refuse_with_integration_off_when_main_workflow_lacks_provider() {
    let case = MergeCase::new(Some("version = 1\n"));
    let wt: PathBuf = case.scratch.path().join("wt");
    git_ok(
        case.project.dir(),
        &[
            "worktree",
            "add",
            "-q",
            "-b",
            W2_BRANCH,
            &wt.to_string_lossy(),
        ],
    );
    fs::create_dir_all(wt.join(".omhl")).expect("wt .omhl dir created");
    fs::write(wt.join(".omhl/workflow.toml"), PROVIDER_ON).expect("wt workflow written");

    let error = case
        .merge_at(&wt, W1, Strategy::Merge, None)
        .expect_err("missing provider in main workflow is refused");

    assert_eq!(
        error,
        json!({
            "error": {
                "code": "integration-off",
                "message": "the main-directory workflow.toml declares no [provider], so omhl merge has no provider to merge through",
                "details": [{
                    "path": "/work_item",
                    "code": "integration-off",
                    "message": "the main-directory workflow.toml declares no [provider], so omhl merge has no provider to merge through",
                    "next_step": "merge the pull request on the provider, then close the work item with omhl close",
                }],
                "context": {
                    "steps": [{ "step": "lookup" }],
                    "next": "merge the pull request on the provider, then close the work item with omhl close",
                },
            }
        })
    );
    assert_eq!(case.calls().len(), 0);
}

#[test]
fn it_should_refuse_when_main_workflow_is_invalid() {
    let case = MergeCase::new(Some("version = 999\n"));
    let message = format!(
        "{}: unsupported version at line 1, column 11",
        case.project.dir().join(".omhl/workflow.toml").display()
    );

    let error = case
        .merge(W1, Strategy::Merge, None)
        .expect_err("invalid main workflow is refused");

    assert_eq!(
        error,
        json!({
            "error": {
                "code": "invalid-workflow-config",
                "message": message,
                "details": [{
                    "path": "/workflow",
                    "code": "invalid-workflow-config",
                    "message": message,
                    "next_step": "fix the workflow file named in the message; `omhl load --dry-run` details the problem",
                }],
                "context": {
                    "steps": [{ "step": "lookup" }],
                    "next": "fix the workflow file named in the message; `omhl load --dry-run` details the problem",
                },
            }
        })
    );
    assert_eq!(case.calls().len(), 0);
}

#[test]
fn it_should_refuse_when_work_item_is_already_closed() {
    let closed_project = project_with_origin(Some(PROVIDER_ON), ORIGIN);
    git_ok(closed_project.dir(), &["switch", "-q", "-c", W1_BRANCH]);
    let head = git_ok(closed_project.dir(), &["rev-parse", "HEAD"])
        .trim()
        .to_owned();
    let (gh, calls) = GhMock::new(&head);
    forge(
        &closed_project,
        agent_author(),
        vec![node_item(
            W1,
            "work-item",
            support::omhl::closed_with_gate(chore_work_item_data("Chore")),
        )],
    );
    let id = SemanticId::parse(W1).expect("valid semantic id");

    let error = dispatch_with_git(
        &closed_project,
        closed_project.dir(),
        &Action::Merge {
            work_item: id,
            strategy: Strategy::Merge,
            force_note: None,
            base: None,
        },
        Some((&gh, Duration::from_secs(5))),
    )
    .expect_err("closed work item is refused");

    assert_eq!(
        error,
        json!({
            "error": {
                "code": "invalid-transition",
                "message": "invalid-transition at /work_item",
                "details": [{
                    "path": "/work_item",
                    "code": "invalid-transition",
                    "message": "invalid-transition",
                }],
                "context": {
                    "steps": [{ "step": "lookup" }],
                    "next": "fix the cause and run omhl merge again",
                },
            }
        })
    );
    assert_eq!(calls.try_iter().count(), 0);
}

#[test]
fn it_should_refuse_when_work_item_is_not_found() {
    let case = MergeCase::new(Some(PROVIDER_ON));

    let error = case
        .merge("work-items.missing", Strategy::Merge, None)
        .expect_err("unknown work item is refused");

    assert_eq!(
        error,
        json!({
            "error": {
                "code": "work-item-not-found",
                "message": "work-item-not-found at /work_item",
                "details": [{
                    "path": "/work_item",
                    "code": "work-item-not-found",
                    "message": "work-item-not-found",
                }],
                "context": {
                    "steps": [{ "step": "lookup" }],
                    "next": "fix the cause and run omhl merge again",
                },
            }
        })
    );
    assert_eq!(case.calls().len(), 0);
}

#[test]
fn it_should_refuse_when_head_is_detached() {
    let case = MergeCase::new(Some(PROVIDER_ON));
    git_ok(case.project.dir(), &["checkout", "-q", "--detach"]);

    let error = case
        .merge(W1, Strategy::Merge, None)
        .expect_err("detached HEAD is refused");

    assert_eq!(
        error,
        json!({
            "error": {
                "code": "head-detached",
                "message": "HEAD is detached, so no branch names the work item",
                "details": [{
                    "path": "/work_item",
                    "code": "head-detached",
                    "message": "HEAD is detached, so no branch names the work item",
                    "next_step": "check out the branch of the work item and run omhl merge again",
                }],
                "context": {
                    "steps": [{ "step": "lookup" }],
                    "next": "check out the branch of the work item and run omhl merge again",
                },
            }
        })
    );
    assert_eq!(case.calls().len(), 0);
}

#[test]
fn it_should_refuse_when_checked_out_branch_belongs_to_another_work_item() {
    let case = MergeCase::new(Some(PROVIDER_ON));
    git_ok(case.project.dir(), &["switch", "-q", "-c", W2_BRANCH]);

    let error = case
        .merge(W1, Strategy::Merge, None)
        .expect_err("other work item branch is refused");

    assert_eq!(
        error,
        json!({
            "error": {
                "code": "branch-not-work-item",
                "message": format!("the branch {W2_BRANCH} is not a branch of this work item"),
                "details": [{
                    "path": "/work_item",
                    "code": "branch-not-work-item",
                    "message": format!("the branch {W2_BRANCH} is not a branch of this work item"),
                    "next_step": "check out the branch of the work item and run omhl merge again",
                }],
                "context": {
                    "steps": [{ "step": "lookup" }],
                    "next": "check out the branch of the work item and run omhl merge again",
                },
            }
        })
    );
    assert_eq!(case.calls().len(), 0);
}

#[test]
fn it_should_refuse_when_checked_out_branch_is_main() {
    let case = MergeCase::new(Some(PROVIDER_ON));
    git_ok(case.project.dir(), &["switch", "-q", "main"]);

    let error = case
        .merge(W1, Strategy::Merge, None)
        .expect_err("main branch is refused");

    assert_eq!(
        error,
        json!({
            "error": {
                "code": "branch-not-work-item",
                "message": "the branch main is not a branch of this work item",
                "details": [{
                    "path": "/work_item",
                    "code": "branch-not-work-item",
                    "message": "the branch main is not a branch of this work item",
                    "next_step": "check out the branch of the work item and run omhl merge again",
                }],
                "context": {
                    "steps": [{ "step": "lookup" }],
                    "next": "check out the branch of the work item and run omhl merge again",
                },
            }
        })
    );
    assert_eq!(case.calls().len(), 0);
}

#[test]
fn it_should_refuse_with_snapshot_dirty_when_tracked_file_is_modified() {
    let case = MergeCase::new(Some(PROVIDER_ON));
    fs::write(
        case.project.dir().join(".omhl.toml"),
        "version = 1\ntenant = \"acme\"\n# dirty\n",
    )
    .expect("tracked file modified");

    let error = case
        .merge(W1, Strategy::Merge, None)
        .expect_err("modified tracked file is refused");

    assert_eq!(
        error,
        json!({
            "error": {
                "code": "snapshot-dirty",
                "message": "snapshot-dirty at /snapshot",
                "details": [{
                    "path": "/snapshot",
                    "code": "snapshot-dirty",
                    "message": "snapshot-dirty",
                }],
                "context": {
                    "steps": [{ "step": "lookup" }],
                    "next": "fix the cause and run omhl merge again",
                },
            }
        })
    );
    assert_eq!(case.calls().len(), 0);
}

#[test]
fn it_should_refuse_with_snapshot_dirty_when_untracked_file_exists() {
    let case = MergeCase::new(Some(PROVIDER_ON));
    fs::write(case.project.dir().join("untracked.txt"), "hi\n").expect("untracked file written");

    let error = case
        .merge(W1, Strategy::Merge, None)
        .expect_err("untracked file is refused");

    assert_eq!(
        error,
        json!({
            "error": {
                "code": "snapshot-dirty",
                "message": "snapshot-dirty at /snapshot",
                "details": [{
                    "path": "/snapshot",
                    "code": "snapshot-dirty",
                    "message": "snapshot-dirty",
                }],
                "context": {
                    "steps": [{ "step": "lookup" }],
                    "next": "fix the cause and run omhl merge again",
                },
            }
        })
    );
    assert_eq!(case.calls().len(), 0);
}

#[test]
fn it_should_refuse_when_origin_remote_is_missing() {
    let case = MergeCase::new(Some(PROVIDER_ON));
    git_ok(case.project.dir(), &["remote", "remove", "origin"]);

    let error = case
        .merge(W1, Strategy::Merge, None)
        .expect_err("missing origin is refused");

    assert_eq!(
        error,
        json!({
            "error": {
                "code": "origin-missing",
                "message": "the repository has no origin remote, so the pull request cannot be found",
                "details": [{
                    "path": "/work_item",
                    "code": "origin-missing",
                    "message": "the repository has no origin remote, so the pull request cannot be found",
                    "next_step": "add the origin remote of the repository and run omhl merge again",
                }],
                "context": {
                    "steps": [{ "step": "lookup" }],
                    "next": "add the origin remote of the repository and run omhl merge again",
                },
            }
        })
    );
    assert_eq!(case.calls().len(), 0);
}

#[test]
fn it_should_refuse_when_origin_host_differs_from_provider_host() {
    let case = MergeCase::new(Some(PROVIDER_ON));
    git_ok(
        case.project.dir(),
        &[
            "remote",
            "set-url",
            "origin",
            "https://gitlab.com/acme/widgets.git",
        ],
    );

    let error = case
        .merge(W1, Strategy::Merge, None)
        .expect_err("host mismatch is refused");

    assert_eq!(
        error,
        json!({
            "error": {
                "code": "origin-host-mismatch",
                "message": "the origin remote is not a repository on github.com, the declared provider host",
                "details": [{
                    "path": "/work_item",
                    "code": "origin-host-mismatch",
                    "message": "the origin remote is not a repository on github.com, the declared provider host",
                    "next_step": "point origin to the repository on github.com, or fix provider.host, and run omhl merge again",
                }],
                "context": {
                    "steps": [{ "step": "lookup" }],
                    "next": "point origin to the repository on github.com, or fix provider.host, and run omhl merge again",
                },
            }
        })
    );
    assert_eq!(case.calls().len(), 0);
}

#[test]
fn it_should_refuse_with_provider_cli_missing_when_gh_is_not_found() {
    let mut case = MergeCase::new(Some(PROVIDER_ON));
    case.gh.set(
        "auth",
        Err(RunError {
            kind: RunErrorKind::NotFound,
            message: "No such file".to_owned(),
        }),
    );

    let error = case
        .merge(W1, Strategy::Merge, None)
        .expect_err("missing gh is refused");

    assert_eq!(
        error,
        json!({
            "error": {
                "code": "provider-cli-missing",
                "message": "the GitHub CLI gh is not on the PATH",
                "details": [{
                    "path": "/work_item",
                    "code": "provider-cli-missing",
                    "message": "the GitHub CLI gh is not on the PATH",
                    "next_step": "install the GitHub CLI (gh) and run omhl merge again",
                }],
                "context": {
                    "steps": [{ "step": "lookup" }],
                    "next": "install the GitHub CLI (gh) and run omhl merge again",
                },
            }
        })
    );
}

#[test]
fn it_should_refuse_with_provider_not_authenticated_when_auth_status_fails() {
    let mut case = MergeCase::new(Some(PROVIDER_ON));
    case.gh.set(
        "auth",
        err_report(1, "You are not logged into any GitHub hosts."),
    );

    let error = case
        .merge(W1, Strategy::Merge, None)
        .expect_err("unauthenticated gh is refused");

    assert_eq!(
        error,
        json!({
            "error": {
                "code": "provider-not-authenticated",
                "message": "gh is not logged in to github.com",
                "details": [{
                    "path": "/work_item",
                    "code": "provider-not-authenticated",
                    "message": "gh is not logged in to github.com",
                    "next_step": "run gh auth login --hostname github.com, then run omhl merge again",
                }],
                "context": {
                    "steps": [{ "step": "lookup" }],
                    "next": "run gh auth login --hostname github.com, then run omhl merge again",
                },
            }
        })
    );
}

#[test]
fn it_should_refuse_with_provider_cli_too_old_when_match_head_commit_is_absent() {
    let mut case = MergeCase::new(Some(PROVIDER_ON));
    case.gh.set("merge-help", ok_report(HELP_WITHOUT_PIN));

    let error = case
        .merge(W1, Strategy::Merge, None)
        .expect_err("old gh is refused");

    assert_eq!(
        error,
        json!({
            "error": {
                "code": "provider-cli-too-old",
                "message": "omhl merge needs --match-head-commit on gh pr merge and --slurp on gh api, and this gh lacks one of them; gh 2.48.0 or newer has both",
                "details": [{
                    "path": "/work_item",
                    "code": "provider-cli-too-old",
                    "message": "omhl merge needs --match-head-commit on gh pr merge and --slurp on gh api, and this gh lacks one of them; gh 2.48.0 or newer has both",
                    "next_step": "update the GitHub CLI (gh) to 2.48.0 or newer and run omhl merge again",
                }],
                "context": {
                    "steps": [{ "step": "lookup" }],
                    "next": "update the GitHub CLI (gh) to 2.48.0 or newer and run omhl merge again",
                },
            }
        })
    );
}

#[test]
fn it_should_refuse_with_provider_cli_too_old_when_slurp_is_absent() {
    let mut case = MergeCase::new(Some(PROVIDER_ON));
    case.gh.set("api-help", ok_report(API_HELP_WITHOUT_SLURP));

    let error = case
        .merge(W1, Strategy::Merge, None)
        .expect_err("old gh without slurp is refused");

    assert_eq!(
        error,
        json!({
            "error": {
                "code": "provider-cli-too-old",
                "message": "omhl merge needs --match-head-commit on gh pr merge and --slurp on gh api, and this gh lacks one of them; gh 2.48.0 or newer has both",
                "details": [{
                    "path": "/work_item",
                    "code": "provider-cli-too-old",
                    "message": "omhl merge needs --match-head-commit on gh pr merge and --slurp on gh api, and this gh lacks one of them; gh 2.48.0 or newer has both",
                    "next_step": "update the GitHub CLI (gh) to 2.48.0 or newer and run omhl merge again",
                }],
                "context": {
                    "steps": [{ "step": "lookup" }],
                    "next": "update the GitHub CLI (gh) to 2.48.0 or newer and run omhl merge again",
                },
            }
        })
    );
}

#[test]
fn it_should_isolate_every_gh_call_with_prompts_off_env_scrubbing_and_explicit_repo() {
    let mut case = MergeCase::new(Some(PROVIDER_ON));
    case.gh.set("list", ok_report("[]"));

    let error = case
        .merge(W1, Strategy::Merge, None)
        .expect_err("no PR is refused");
    let calls = case.calls();

    assert_eq!(error["error"]["code"], json!("pull-request-not-found"));
    assert_eq!(calls.len(), 5);
    let expected_env_set = vec![("GH_PROMPT_DISABLED".to_owned(), "1".to_owned())];
    let expected_env_remove = vec![
        "GH_REPO".to_owned(),
        "GH_HOST".to_owned(),
        "GH_FORCE_TTY".to_owned(),
        "CLICOLOR_FORCE".to_owned(),
    ];
    assert_eq!(
        (
            &calls[0].env_set,
            &calls[1].env_set,
            &calls[2].env_set,
            &calls[3].env_set,
            &calls[4].env_set,
        ),
        (
            &expected_env_set,
            &expected_env_set,
            &expected_env_set,
            &expected_env_set,
            &expected_env_set,
        )
    );
    assert_eq!(
        (
            &calls[0].env_remove,
            &calls[1].env_remove,
            &calls[2].env_remove,
            &calls[3].env_remove,
            &calls[4].env_remove,
        ),
        (
            &expected_env_remove,
            &expected_env_remove,
            &expected_env_remove,
            &expected_env_remove,
            &expected_env_remove,
        )
    );
    assert_eq!(
        calls[0].argv,
        vec!["gh", "auth", "status", "--hostname", "github.com"]
    );
    assert_eq!(calls[1].argv, vec!["gh", "pr", "merge", "--help"]);
    assert_eq!(calls[2].argv, vec!["gh", "api", "--help"]);
    assert_eq!(
        calls[3].argv,
        vec![
            "gh",
            "pr",
            "list",
            "--repo",
            "github.com/acme/widgets",
            "--head",
            W1_BRANCH,
            "--state",
            "all",
            "--json",
            "number,state,headRefOid,isCrossRepository,baseRefName,autoMergeRequest",
        ]
    );
    assert_eq!(
        calls[4].argv,
        vec![
            "gh",
            "repo",
            "view",
            "github.com/acme/widgets",
            "--json",
            "isFork,parent",
        ]
    );
}

#[test]
fn it_should_refuse_with_pull_request_not_found_when_no_pr_exists_and_origin_is_not_a_fork() {
    let mut case = MergeCase::new(Some(PROVIDER_ON));
    case.gh.set("list", ok_report("[]"));

    let error = case
        .merge(W1, Strategy::Merge, None)
        .expect_err("no PR is refused");

    assert_eq!(
        error,
        json!({
            "error": {
                "code": "pull-request-not-found",
                "message": "GitHub has no open pull request from this branch, and no merged one at HEAD",
                "details": [{
                    "path": "/work_item",
                    "code": "pull-request-not-found",
                    "message": "GitHub has no open pull request from this branch, and no merged one at HEAD",
                    "next_step": "open the pull request of this branch on GitHub and run omhl merge again",
                }],
                "context": {
                    "steps": [{ "step": "lookup" }],
                    "next": "open the pull request of this branch on GitHub and run omhl merge again",
                },
            }
        })
    );
}

#[test]
fn it_should_refuse_with_fork_unsupported_when_only_fork_prs_exist() {
    let mut case = MergeCase::new(Some(PROVIDER_ON));
    case.gh.set(
        "list",
        ok_report(
            &json!([{
                "number": 7,
                "state": "OPEN",
                "headRefOid": case.head,
                "isCrossRepository": true,
                "baseRefName": "main",
                "autoMergeRequest": null,
            }])
            .to_string(),
        ),
    );

    let error = case
        .merge(W1, Strategy::Merge, None)
        .expect_err("fork-only PRs are refused");

    assert_eq!(
        error,
        json!({
            "error": {
                "code": "fork-unsupported",
                "message": "GitHub lists only fork pull requests for this branch: #7; forks are not supported, and the merge stays on GitHub: omhl merge merges nothing here",
                "details": [{
                    "path": "/work_item",
                    "code": "fork-unsupported",
                    "message": "GitHub lists only fork pull requests for this branch: #7; forks are not supported, and the merge stays on GitHub: omhl merge merges nothing here",
                    "next_step": "merge the pull request on GitHub and close the work item with omhl close",
                }],
                "context": {
                    "fork_pull_requests": [7],
                    "steps": [{ "step": "lookup" }],
                    "next": "merge the pull request on GitHub and close the work item with omhl close",
                },
            }
        })
    );
}

#[test]
fn it_should_refuse_with_fork_unsupported_naming_parent_when_no_pr_exists_and_origin_is_a_fork() {
    let mut case = MergeCase::new(Some(PROVIDER_ON));
    case.gh.set("list", ok_report("[]"));
    case.gh.set(
        "fork",
        ok_report(
            &json!({ "isFork": true, "parent": { "owner": { "login": "upstream" }, "name": "widgets" } })
                .to_string(),
        ),
    );

    let error = case
        .merge(W1, Strategy::Merge, None)
        .expect_err("fork origin is refused");

    assert_eq!(
        error,
        json!({
            "error": {
                "code": "fork-unsupported",
                "message": "origin is a fork of upstream/widgets on GitHub; forks are not supported, and the merge stays on GitHub: omhl merge merges nothing here",
                "details": [{
                    "path": "/work_item",
                    "code": "fork-unsupported",
                    "message": "origin is a fork of upstream/widgets on GitHub; forks are not supported, and the merge stays on GitHub: omhl merge merges nothing here",
                    "next_step": "merge the pull request on GitHub and close the work item with omhl close",
                }],
                "context": {
                    "parent": "upstream/widgets",
                    "steps": [{ "step": "lookup" }],
                    "next": "merge the pull request on GitHub and close the work item with omhl close",
                },
            }
        })
    );
}

#[test]
fn it_should_refuse_with_pull_request_ambiguous_naming_all_candidates() {
    let mut case = MergeCase::new(Some(PROVIDER_ON));
    case.gh.set(
        "list",
        ok_report(
            &json!([
                pr_json(42, "OPEN", &case.head, "main", false),
                pr_json(43, "OPEN", &case.head, "main", false),
            ])
            .to_string(),
        ),
    );

    let error = case
        .merge(W1, Strategy::Merge, None)
        .expect_err("ambiguous PRs are refused");

    assert_eq!(
        error,
        json!({
            "error": {
                "code": "pull-request-ambiguous",
                "message": "GitHub lists more than one pull request for this branch: #42, #43",
                "details": [{
                    "path": "/work_item",
                    "code": "pull-request-ambiguous",
                    "message": "GitHub lists more than one pull request for this branch: #42, #43",
                    "next_step": "close the extra pull requests on GitHub and run omhl merge again",
                }],
                "context": {
                    "pull_requests": [42, 43],
                    "steps": [{ "step": "lookup" }],
                    "next": "close the extra pull requests on GitHub and run omhl merge again",
                },
            }
        })
    );
}

#[test]
fn it_should_refuse_with_head_not_pushed_before_base_and_ci_when_pr_head_differs() {
    let mut case = MergeCase::new(Some(PROVIDER_ON));
    let other_sha = "1".repeat(40);
    case.gh.set(
        "list",
        ok_report(&json!([pr_json(42, "OPEN", &other_sha, "main", false)]).to_string()),
    );

    let error = case
        .merge(W1, Strategy::Merge, None)
        .expect_err("stale PR head is refused");

    assert_eq!(
        error,
        json!({
            "error": {
                "code": "head-not-pushed",
                "message": "the local HEAD is not the head commit of the pull request, so an unpushed or rewritten commit would be merged without evaluation",
                "details": [{
                    "path": "/work_item",
                    "code": "head-not-pushed",
                    "message": "the local HEAD is not the head commit of the pull request, so an unpushed or rewritten commit would be merged without evaluation",
                    "next_step": "push the branch (or check out the pushed tip) and run omhl merge again",
                }],
                "context": {
                    "steps": [
                        { "step": "lookup", "result": "done" },
                        { "step": "head" },
                    ],
                    "next": "push the branch (or check out the pushed tip) and run omhl merge again",
                },
            }
        })
    );
    assert_eq!(case.calls().len(), 4);
}

#[test]
fn it_should_refuse_with_head_not_pushed_when_ci_rollup_head_differs() {
    let mut case = MergeCase::new(Some(PROVIDER_ON));
    let other_sha = "2".repeat(40);
    case.gh.set(
        "list",
        ok_report(&json!([pr_json(42, "OPEN", &case.head, "main", false)]).to_string()),
    );
    case.gh.set(
        "checks",
        ok_report(&json!({ "headRefOid": other_sha, "statusCheckRollup": [] }).to_string()),
    );

    let error = case
        .merge(W1, Strategy::Merge, None)
        .expect_err("stale CI rollup head is refused");

    assert_eq!(error["error"]["code"], json!("head-not-pushed"));
    assert_eq!(
        error["error"]["context"]["steps"],
        json!([
            { "step": "lookup", "result": "done" },
            { "step": "head", "result": "done" },
            { "step": "base", "result": "done", "expected": "main", "actual": "main" },
            { "step": "checks", "result": "done" },
            { "step": "ci" },
        ])
    );
}

#[test]
fn it_should_refuse_with_pull_request_base_mismatch_against_declared_integration() {
    let mut case = MergeCase::new(Some(&format!(
        "{PROVIDER_ON}\n[branch]\nintegration = \"develop\"\n"
    )));
    case.gh.set(
        "list",
        ok_report(&json!([pr_json(42, "OPEN", &case.head, "main", false)]).to_string()),
    );

    let error = case
        .merge(W1, Strategy::Merge, None)
        .expect_err("PR targeting wrong declared base is refused");

    assert_eq!(
        error,
        json!({
            "error": {
                "code": "pull-request-base-mismatch",
                "message": "the pull request targets main, but the target branch of the work item is develop",
                "details": [{
                    "path": "/work_item",
                    "code": "pull-request-base-mismatch",
                    "message": "the pull request targets main, but the target branch of the work item is develop",
                    "next_step": "change the base of the pull request to develop on GitHub and run omhl merge again",
                }],
                "context": {
                    "pr_base": "main",
                    "expected_base": "develop",
                    "steps": [
                        { "step": "lookup", "result": "done" },
                        { "step": "head", "result": "done" },
                        { "step": "base" },
                    ],
                    "next": "change the base of the pull request to develop on GitHub and run omhl merge again",
                },
            }
        })
    );
}

#[test]
fn it_should_refuse_with_pull_request_base_mismatch_against_provider_default_when_undeclared() {
    let mut case = MergeCase::new(Some(PROVIDER_ON));
    case.gh.set(
        "default",
        ok_report(&json!({ "defaultBranchRef": { "name": "trunk" } }).to_string()),
    );
    case.gh.set(
        "list",
        ok_report(&json!([pr_json(42, "OPEN", &case.head, "main", false)]).to_string()),
    );

    let error = case
        .merge(W1, Strategy::Merge, None)
        .expect_err("PR targeting wrong default base is refused");

    assert_eq!(
        error,
        json!({
            "error": {
                "code": "pull-request-base-mismatch",
                "message": "the pull request targets main, but the target branch of the work item is trunk",
                "details": [{
                    "path": "/work_item",
                    "code": "pull-request-base-mismatch",
                    "message": "the pull request targets main, but the target branch of the work item is trunk",
                    "next_step": "change the base of the pull request to trunk on GitHub and run omhl merge again",
                }],
                "context": {
                    "pr_base": "main",
                    "expected_base": "trunk",
                    "steps": [
                        { "step": "lookup", "result": "done" },
                        { "step": "head", "result": "done" },
                        { "step": "base" },
                    ],
                    "next": "change the base of the pull request to trunk on GitHub and run omhl merge again",
                },
            }
        })
    );
}

// A base do PR de um work item aninhado é a branch do pai

fn child_case() -> MergeCase {
    MergeCase::with_items(
        Some(PROVIDER_ON),
        vec![divided_parent(W1), parent_premise()],
    )
}

#[test]
fn it_should_merge_a_child_whose_pull_request_targets_the_parent_branch() {
    let mut case = child_case();
    write_valid_spec(&case.project, "wi-parent__epic");
    commit_all(&case.project, "add the parent spec");
    case.head = git_ok(case.project.dir(), &["rev-parse", "HEAD"])
        .trim()
        .to_owned();
    (case.gh, case.received) = GhMock::new(&case.head);
    git_ok(case.project.dir(), &["branch", PARENT_BRANCH, "main"]);
    case.gh.set(
        "list",
        ok_report(&json!([pr_json(42, "OPEN", &case.head, PARENT_BRANCH, false)]).to_string()),
    );
    case.gh.set(
        "state",
        ok_report(&state_json("MERGED", &case.head, PARENT_BRANCH, Some(MERGE_COMMIT)).to_string()),
    );

    let result = case
        .merge(W1, Strategy::Merge, None)
        .expect("a child merges into the parent branch");

    assert_eq!(
        result["steps"].as_array().expect("steps array")[..3],
        [
            json!({ "step": "lookup", "result": "done" }),
            json!({ "step": "head", "result": "done" }),
            json!({ "step": "base", "result": "done", "expected": PARENT_BRANCH, "actual": PARENT_BRANCH }),
        ]
    );
    assert_eq!(case.get(W1)["data"]["status"], json!("closed"));
}

#[test]
fn it_should_refuse_with_pull_request_base_mismatch_against_the_parent_branch_of_a_child() {
    let case = child_case();

    let error = case
        .merge(W1, Strategy::Merge, None)
        .expect_err("a child PR into another branch is refused");

    assert_eq!(
        error,
        json!({
            "error": {
                "code": "pull-request-base-mismatch",
                "message": format!("the pull request targets main, but the target branch of the work item is {PARENT_BRANCH}"),
                "details": [{
                    "path": "/work_item",
                    "code": "pull-request-base-mismatch",
                    "message": format!("the pull request targets main, but the target branch of the work item is {PARENT_BRANCH}"),
                    "next_step": format!("change the base of the pull request to {PARENT_BRANCH} on GitHub and run omhl merge again"),
                }],
                "context": {
                    "pr_base": "main",
                    "expected_base": PARENT_BRANCH,
                    "steps": [
                        { "step": "lookup", "result": "done" },
                        { "step": "head", "result": "done" },
                        { "step": "base" },
                    ],
                    "next": format!("change the base of the pull request to {PARENT_BRANCH} on GitHub and run omhl merge again"),
                },
            }
        })
    );
    assert_eq!(case.get(W1)["data"]["status"], json!("open"));
}

#[test]
fn it_should_stop_for_the_owner_when_a_child_is_already_merged_into_another_branch() {
    let mut case = child_case();
    case.gh.set(
        "list",
        ok_report(&json!([pr_json(42, "MERGED", &case.head, "main", false)]).to_string()),
    );

    let error = case
        .merge(W1, Strategy::Merge, None)
        .expect_err("a child already merged elsewhere is refused");

    let next = "stop and ask the owner: the pull request is already merged into main, and the work item stays open";
    assert_eq!(error["error"]["code"], json!("pull-request-base-mismatch"));
    assert_eq!(error["error"]["details"][0]["next_step"], json!(next));
    assert_eq!(error["error"]["context"]["next"], json!(next));
    assert_eq!(case.get(W1)["data"]["status"], json!("open"));
}
