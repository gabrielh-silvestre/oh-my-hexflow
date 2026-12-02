use crate::workflow::shell::git_command::{BranchName, GitCommand, PushTarget, recognize};

fn created(name: &str) -> Vec<GitCommand> {
    vec![GitCommand::CreateBranch(BranchName::Literal(
        name.to_owned(),
    ))]
}

fn unknown_name() -> Vec<GitCommand> {
    vec![GitCommand::CreateBranch(BranchName::Unknown)]
}

fn pushed(targets: Vec<PushTarget>) -> Vec<GitCommand> {
    vec![GitCommand::Push(targets)]
}

fn branch(name: &str) -> PushTarget {
    PushTarget::Branch(name.to_owned())
}

fn deleted(name: &str) -> PushTarget {
    PushTarget::Delete(name.to_owned())
}

fn hits_main(command: &str) -> bool {
    recognize(command)
        .iter()
        .any(|recognized| match recognized {
            GitCommand::Push(targets) => targets.iter().any(|target| target.hits("main")),
            _ => false,
        })
}

// CA-008: criação de branch

#[test]
fn it_should_return_the_name_of_a_branch_created_by_switch_c() {
    assert_eq!(recognize("git switch -c x"), created("x"));
}

#[test]
fn it_should_return_the_name_of_a_branch_created_by_switch_capital_c() {
    assert_eq!(recognize("git switch -C x"), created("x"));
}

#[test]
fn it_should_return_the_name_of_a_branch_created_by_switch_create() {
    assert_eq!(recognize("git switch --create x"), created("x"));
}

#[test]
fn it_should_return_the_name_of_a_branch_created_by_switch_force_create() {
    assert_eq!(recognize("git switch --force-create x"), created("x"));
}

#[test]
fn it_should_return_the_name_of_a_branch_created_by_checkout_b() {
    assert_eq!(recognize("git checkout -b x"), created("x"));
}

#[test]
fn it_should_return_the_name_of_a_branch_created_by_checkout_capital_b() {
    assert_eq!(recognize("git checkout -B x"), created("x"));
}

#[test]
fn it_should_return_the_name_of_a_branch_created_by_git_branch() {
    assert_eq!(recognize("git branch x"), created("x"));
}

#[test]
fn it_should_return_the_name_of_a_branch_created_by_git_branch_with_a_start_point() {
    assert_eq!(recognize("git branch x origin/develop"), created("x"));
}

#[test]
fn it_should_return_the_name_of_a_branch_created_by_worktree_add_b() {
    assert_eq!(recognize("git worktree add -b x ../x"), created("x"));
}

#[test]
fn it_should_return_the_name_of_a_branch_created_by_worktree_add_capital_b_with_a_start_point() {
    assert_eq!(
        recognize("git worktree add -B x ../x develop"),
        created("x")
    );
}

#[test]
fn it_should_not_recognize_a_branch_deletion_as_a_creation() {
    assert_eq!(recognize("git branch -d x"), vec![]);
}

#[test]
fn it_should_not_recognize_a_branch_rename_as_a_creation() {
    assert_eq!(recognize("git branch -m a b"), vec![]);
}

#[test]
fn it_should_not_recognize_a_branch_listing_as_a_creation() {
    assert_eq!(recognize("git branch --list"), vec![]);
}

#[test]
fn it_should_not_recognize_setting_the_upstream_as_a_creation() {
    assert_eq!(recognize("git branch -u origin/x"), vec![]);
}

#[test]
fn it_should_not_recognize_a_plain_checkout_as_a_creation() {
    assert_eq!(recognize("git checkout x"), vec![]);
}

#[test]
fn it_should_not_recognize_a_plain_switch_as_a_creation() {
    assert_eq!(recognize("git switch x"), vec![]);
}

#[test]
fn it_should_not_recognize_gh_pr_checkout_as_a_creation() {
    assert_eq!(recognize("gh pr checkout 3"), vec![]);
}

#[test]
fn it_should_not_recognize_the_checkout_of_a_remote_branch_as_a_creation() {
    assert_eq!(recognize("git checkout origin/x"), vec![]);
}

#[test]
fn it_should_not_recognize_worktree_add_without_b_as_a_creation() {
    assert_eq!(recognize("git worktree add ../x"), vec![]);
}

#[test]
fn it_should_give_an_unknown_name_for_a_quoted_variable() {
    assert_eq!(recognize("git switch -c \"$NAME\""), unknown_name());
}

#[test]
fn it_should_give_an_unknown_name_for_a_command_substitution() {
    assert_eq!(recognize("git switch -c $(date +%s)"), unknown_name());
}

#[test]
fn it_should_give_an_unknown_name_for_a_backtick_substitution() {
    assert_eq!(recognize("git switch -c `date +%s`"), unknown_name());
}

#[test]
fn it_should_recognize_a_creation_after_git_dash_capital_c() {
    assert_eq!(recognize("git -C /r switch -c x"), created("x"));
}

#[test]
fn it_should_recognize_a_creation_after_git_dash_c_with_a_config_pair() {
    assert_eq!(recognize("git -c a=b switch -c x"), created("x"));
}

#[test]
fn it_should_recognize_a_creation_under_rtk_proxy() {
    assert_eq!(recognize("rtk proxy git switch -c x"), created("x"));
}

#[test]
fn it_should_recognize_a_creation_under_env() {
    assert_eq!(recognize("env A=1 git switch -c x"), created("x"));
}

#[test]
fn it_should_recognize_a_creation_after_cd_in_a_compound_line() {
    assert_eq!(recognize("cd /r && git switch -c x"), created("x"));
}

#[test]
fn it_should_not_recognize_a_creation_inside_bash_c() {
    assert_eq!(recognize("bash -c \"git switch -c x\""), vec![]);
}

#[test]
fn it_should_not_recognize_a_creation_inside_eval() {
    assert_eq!(recognize("eval \"git switch -c x\""), vec![]);
}

#[test]
fn it_should_not_recognize_a_creation_after_an_unknown_git_global_option() {
    assert_eq!(recognize("git --frobnicate switch -c x"), vec![]);
}

#[test]
fn it_should_recognize_a_creation_after_git_no_pager() {
    assert_eq!(recognize("git --no-pager switch -c x"), created("x"));
}

#[test]
fn it_should_recognize_a_creation_after_git_dash_capital_p() {
    assert_eq!(recognize("git -P switch -c x"), created("x"));
}

#[test]
fn it_should_recognize_a_creation_after_git_paginate() {
    assert_eq!(recognize("git -p switch -c x"), created("x"));
}

#[test]
fn it_should_recognize_a_creation_after_git_git_dir_with_an_equals_sign() {
    assert_eq!(recognize("git --git-dir=/r/.git switch -c x"), created("x"));
}

#[test]
fn it_should_recognize_a_creation_after_git_work_tree_with_a_separate_value() {
    assert_eq!(recognize("git --work-tree /r switch -c x"), created("x"));
}

#[test]
fn it_should_recognize_a_creation_after_git_dash_capital_c_with_a_glued_path() {
    assert_eq!(recognize("git -C/r switch -c x"), created("x"));
}

#[test]
fn it_should_recognize_a_creation_after_git_bare() {
    assert_eq!(recognize("git --bare branch x"), created("x"));
}

#[test]
fn it_should_return_the_name_of_a_branch_created_by_switch_with_a_glued_c() {
    assert_eq!(recognize("git switch -cx"), created("x"));
}

#[test]
fn it_should_return_the_name_of_a_branch_created_by_checkout_with_a_glued_b() {
    assert_eq!(recognize("git checkout -bx"), created("x"));
}

#[test]
fn it_should_return_the_name_of_a_branch_created_by_checkout_with_a_glued_capital_b() {
    assert_eq!(recognize("git checkout -Bx"), created("x"));
}

#[test]
fn it_should_return_the_name_of_a_branch_created_by_switch_create_with_an_equals_sign() {
    assert_eq!(recognize("git switch --create=x"), created("x"));
}

#[test]
fn it_should_return_the_name_of_a_branch_created_by_switch_force_create_with_an_equals_sign() {
    assert_eq!(recognize("git switch --force-create=x"), created("x"));
}

#[test]
fn it_should_return_the_name_of_a_branch_created_by_worktree_add_with_a_glued_b() {
    assert_eq!(recognize("git worktree add -bx ../x"), created("x"));
}

#[test]
fn it_should_recognize_a_push_of_main_after_git_no_pager() {
    assert_eq!(
        recognize("git --no-pager push origin main"),
        pushed(vec![branch("main")])
    );
}

// CMP-020: formas de push

#[test]
fn it_should_recognize_a_push_of_main_with_a_push_option() {
    assert_eq!(
        recognize("git push -o ci.skip origin main"),
        pushed(vec![branch("main")])
    );
}

#[test]
fn it_should_recognize_a_push_of_main_with_receive_pack_as_a_separate_value() {
    assert_eq!(
        recognize("git push --receive-pack git-receive-pack origin main"),
        pushed(vec![branch("main")])
    );
}

#[test]
fn it_should_recognize_a_push_of_main_with_receive_pack_with_an_equals_sign() {
    assert_eq!(
        recognize("git push --receive-pack=git-receive-pack origin main"),
        pushed(vec![branch("main")])
    );
}

#[test]
fn it_should_recognize_a_push_of_main_that_sets_the_upstream() {
    assert_eq!(
        recognize("git push -u origin main"),
        pushed(vec![branch("main")])
    );
}

#[test]
fn it_should_recognize_a_push_of_main_with_tags() {
    assert_eq!(
        recognize("git push --tags origin main"),
        pushed(vec![branch("main")])
    );
}

#[test]
fn it_should_recognize_every_destination_of_a_push_with_several_refspecs() {
    assert_eq!(
        recognize("git push origin feat main"),
        pushed(vec![branch("feat"), branch("main")])
    );
}

#[test]
fn it_should_recognize_a_push_of_main_to_a_remote_given_by_url() {
    assert_eq!(
        recognize("git push https://example.com/o/r.git HEAD:main"),
        pushed(vec![branch("main")])
    );
}

#[test]
fn it_should_recognize_a_push_of_main_with_force_with_lease() {
    assert_eq!(
        recognize("git push --force-with-lease origin main"),
        pushed(vec![branch("main")])
    );
}

#[test]
fn it_should_recognize_a_push_of_main_with_force_with_lease_with_an_equals_sign() {
    assert_eq!(
        recognize("git push --force-with-lease=main:abc origin main"),
        pushed(vec![branch("main")])
    );
}

// CA-009: push

#[test]
fn it_should_recognize_a_push_of_main_to_origin() {
    assert_eq!(
        recognize("git push origin main"),
        pushed(vec![branch("main")])
    );
}

#[test]
fn it_should_recognize_a_push_of_head_to_main() {
    assert_eq!(
        recognize("git push origin HEAD:main"),
        pushed(vec![branch("main")])
    );
}

#[test]
fn it_should_recognize_a_push_of_a_branch_to_main() {
    assert_eq!(
        recognize("git push origin feat:main"),
        pushed(vec![branch("main")])
    );
}

#[test]
fn it_should_normalize_refs_heads_in_the_destination_of_a_push() {
    assert_eq!(
        recognize("git push origin feat:refs/heads/main"),
        pushed(vec![branch("main")])
    );
}

#[test]
fn it_should_recognize_a_forced_push_of_a_branch_to_main() {
    assert_eq!(
        recognize("git push -f origin +feat:main"),
        pushed(vec![branch("main")])
    );
}

#[test]
fn it_should_recognize_the_deletion_of_main_by_an_empty_source() {
    assert_eq!(
        recognize("git push origin :main"),
        pushed(vec![deleted("main")])
    );
}

#[test]
fn it_should_recognize_the_deletion_of_main_by_the_delete_option() {
    assert_eq!(
        recognize("git push origin --delete main"),
        pushed(vec![deleted("main")])
    );
}

#[test]
fn it_should_recognize_a_push_of_all_branches() {
    assert_eq!(recognize("git push --all"), pushed(vec![PushTarget::All]));
}

#[test]
fn it_should_recognize_a_mirror_push() {
    assert_eq!(
        recognize("git push --mirror"),
        pushed(vec![PushTarget::Mirror])
    );
}

#[test]
fn it_should_recognize_a_push_without_refspec_as_the_current_branch() {
    assert_eq!(recognize("git push"), pushed(vec![PushTarget::Current]));
}

#[test]
fn it_should_not_recognize_a_dry_run_push() {
    assert!(!hits_main("git push --dry-run origin main"));
}

#[test]
fn it_should_not_take_a_push_of_another_branch_as_a_push_of_main() {
    assert!(!hits_main("git push origin feat/x"));
}

#[test]
fn it_should_hit_any_branch_with_all_and_mirror() {
    assert!(PushTarget::All.hits("main") && PushTarget::Mirror.hits("trunk"));
}

#[test]
fn it_should_never_hit_a_branch_with_the_current_target() {
    assert!(!PushTarget::Current.hits("main"));
}

// CA-009: merge pelo provedor

#[test]
fn it_should_recognize_gh_pr_merge_with_a_number() {
    assert_eq!(recognize("gh pr merge 3"), vec![GitCommand::ProviderMerge]);
}

#[test]
fn it_should_recognize_gh_pr_merge_with_a_strategy() {
    assert_eq!(
        recognize("gh pr merge --squash"),
        vec![GitCommand::ProviderMerge]
    );
}

#[test]
fn it_should_recognize_gh_pr_merge_under_rtk_proxy() {
    assert_eq!(
        recognize("rtk proxy gh pr merge 3"),
        vec![GitCommand::ProviderMerge]
    );
}

#[test]
fn it_should_recognize_gh_pr_merge_after_another_command() {
    assert_eq!(
        recognize("echo ok && gh pr merge"),
        vec![GitCommand::ProviderMerge]
    );
}

#[test]
fn it_should_not_recognize_gh_pr_view_as_a_merge() {
    assert_eq!(recognize("gh pr view 3"), vec![]);
}

#[test]
fn it_should_not_recognize_gh_pr_merge_queue_as_a_merge() {
    assert_eq!(recognize("gh pr merge-queue"), vec![]);
}

#[test]
fn it_should_recognize_gh_pr_merge_with_a_short_repo_option() {
    assert_eq!(
        recognize("gh pr -R o/r merge 3"),
        vec![GitCommand::ProviderMerge]
    );
}

#[test]
fn it_should_recognize_gh_pr_merge_with_a_long_repo_option() {
    assert_eq!(
        recognize("gh pr --repo o/r merge 3"),
        vec![GitCommand::ProviderMerge]
    );
}

#[test]
fn it_should_recognize_gh_pr_merge_with_a_long_repo_option_and_an_equals_sign() {
    assert_eq!(
        recognize("gh pr --repo=o/r merge 3"),
        vec![GitCommand::ProviderMerge]
    );
}

#[test]
fn it_should_not_recognize_gh_pr_list_with_a_repo_option_as_a_merge() {
    assert_eq!(recognize("gh pr -R o/r list"), vec![]);
}

// Opções globais do `gh` antes de `pr`

#[test]
fn it_should_recognize_gh_pr_merge_with_a_short_repo_option_before_pr() {
    assert_eq!(
        recognize("gh -R o/r pr merge 3"),
        vec![GitCommand::ProviderMerge]
    );
}

#[test]
fn it_should_recognize_gh_pr_merge_with_a_long_repo_option_before_pr() {
    assert_eq!(
        recognize("gh --repo o/r pr merge 3"),
        vec![GitCommand::ProviderMerge]
    );
}

#[test]
fn it_should_recognize_gh_pr_merge_with_a_joined_long_repo_option_before_pr() {
    assert_eq!(
        recognize("gh --repo=o/r pr merge 3"),
        vec![GitCommand::ProviderMerge]
    );
}

#[test]
fn it_should_not_recognize_gh_pr_list_with_a_repo_option_before_pr_as_a_merge() {
    assert!(!recognize("gh -R o/r pr list").contains(&GitCommand::ProviderMerge));
}

// Grupos de opções curtas

#[test]
fn it_should_return_the_name_of_a_branch_created_by_checkout_with_a_quiet_b_group() {
    assert_eq!(recognize("git checkout -qb x"), created("x"));
}

#[test]
fn it_should_return_the_name_of_a_branch_created_by_switch_with_a_quiet_c_group() {
    assert_eq!(recognize("git switch -qc x"), created("x"));
}

#[test]
fn it_should_return_the_name_of_a_branch_created_by_worktree_add_with_a_force_b_group() {
    assert_eq!(recognize("git worktree add -fb x ../tree"), created("x"));
}

#[test]
fn it_should_return_the_name_glued_to_a_quiet_b_group_of_checkout() {
    assert_eq!(recognize("git checkout -qbx"), created("x"));
}
