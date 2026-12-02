use std::time::Duration;

use super::{PUSH_WARNING_BUDGET, PUSH_WARNING_TIMEOUT};

#[test]
fn it_should_keep_the_gh_limit_of_the_push_warning_below_the_hook_timeout() {
    let hook_timeout = Duration::from_secs(10);

    let limit = PUSH_WARNING_TIMEOUT;

    assert_eq!(limit, Duration::from_secs(5));
    assert!(limit < hook_timeout);
}

#[test]
fn it_should_give_the_push_warnings_of_a_line_a_shared_budget_of_six_seconds() {
    let hook_timeout = Duration::from_secs(10);

    let budget = PUSH_WARNING_BUDGET;

    assert_eq!(budget, Duration::from_secs(6));
    assert!(budget < hook_timeout);
}

struct NeverRun;

impl crate::runner::CommandRunner for NeverRun {
    fn run(
        &self,
        _spec: &crate::runner::RunSpec,
    ) -> Result<crate::runner::RunReport, crate::runner::RunError> {
        panic!("gh must not run once the budget is spent")
    }
}

#[test]
fn it_should_return_the_unread_line_when_the_budget_is_already_spent_on_entry() {
    let gh = super::ProviderAccess {
        runner: &NeverRun,
        timeout: Duration::from_secs(5),
    };
    let spent = std::time::Instant::now() - Duration::from_secs(1);
    let targets = [crate::workflow::shell::git_command::PushTarget::Branch(
        "feat/x".to_owned(),
    )];

    let line = super::push_warning(std::path::Path::new("/"), &targets, &gh, spent);

    assert_eq!(
        line.as_deref(),
        Some(
            "protected-branch-push: the default branch could not be read, so this warning covers only main; main receives the delivery through a pull request, and only the installed git hooks block a direct push"
        )
    );
}
