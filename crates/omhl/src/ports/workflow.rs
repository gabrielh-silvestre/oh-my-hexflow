use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use crate::ports::files::read_regular_utf8;
use crate::ports::git::{GitProbe, WorkflowSource, workflow_text};
use crate::ports::paths::resolve_physical;
use crate::probe::{NativeRefusal, NativeResolver};
use crate::project::ProjectError;
use crate::project::layout::{EXT_FILE_MAX_BYTES, OMHL_DIR, WORKFLOW_FILE};
use crate::workflow::branch_policy::BranchConfig;
use crate::workflow::config::{
    INVALID_WORKFLOW_CONFIG, NativeConfig, TestRule, TestsConfig, WorkflowConfig,
    has_git_component, parse_workflow,
};

pub fn read_workflow(root: &Path) -> Result<WorkflowConfig, ProjectError> {
    let path = root.join(OMHL_DIR).join(WORKFLOW_FILE);
    if let Err(error) = fs::symlink_metadata(&path)
        && error.kind() == ErrorKind::NotFound
    {
        return Ok(WorkflowConfig::default());
    }
    let text = read_regular_utf8(&path, EXT_FILE_MAX_BYTES).map_err(|reason| ProjectError {
        code: INVALID_WORKFLOW_CONFIG,
        message: format!("{}: {reason}", path.display()),
    })?;

    let config = parse_workflow(&path, text.as_bytes())?;
    check_test_rule_files(root, &path, &config.tests)?;

    Ok(config)
}

/// O caminho é resolvido contra a raiz recebida, nunca contra o diretório atual.
pub fn check_test_rule_files(
    root: &Path,
    workflow_path: &Path,
    tests: &TestsConfig,
) -> Result<(), ProjectError> {
    for (key, rule) in tests.rules() {
        if let TestRule::Project(file) = rule
            && contained_rule_path(root, file).is_none()
        {
            return Err(ProjectError {
                code: INVALID_WORKFLOW_CONFIG,
                message: format!(
                    "{}: tests.{key}: the file {file} does not exist or is not a regular file inside the repository",
                    workflow_path.display()
                ),
            });
        }
    }

    Ok(())
}

/// Um diretório pai que é link pode levar o caminho para fora do repositório: só vale o caminho físico sob a raiz física.
pub(crate) fn contained_rule_path(root: &Path, file: &str) -> Option<PathBuf> {
    if !root.is_absolute() {
        return None;
    }
    let joined = root.join(file);
    if !fs::symlink_metadata(&joined).ok()?.is_file() {
        return None;
    }
    let physical = resolve_physical(&joined).ok()?;
    let physical_root = resolve_physical(root).ok()?;

    // O último componente já é arquivo regular e não link: o caminho físico é o mesmo arquivo.
    physical
        .strip_prefix(&physical_root)
        .is_ok_and(|below| !has_git_component(below))
        .then_some(physical)
}

/// Leitor estável: o blob `HEAD` do `workflow.toml` na sonda com raiz no diretório principal; qualquer falha fica no padrão.
pub fn stable_workflow(main_probe: &GitProbe) -> WorkflowConfig {
    workflow_text(main_probe, WorkflowSource::Rev("HEAD"))
        .ok()
        .and_then(|text| parse_workflow(Path::new(WORKFLOW_FILE), text.as_bytes()).ok())
        .unwrap_or_default()
}

pub fn stable_branch_policy(main_probe: &GitProbe) -> BranchConfig {
    stable_workflow(main_probe).branch
}

pub fn policy_dir(root: &Path) -> PathBuf {
    GitProbe::new(root)
        .main_dir()
        .unwrap_or_else(|_| root.to_path_buf())
}

pub fn read_policy(root: &Path) -> Result<WorkflowConfig, ProjectError> {
    read_workflow(&policy_dir(root))
}

impl NativeResolver for GitProbe {
    fn resolve(&self) -> Result<NativeConfig, NativeRefusal> {
        let main_dir = self.main_dir().map_err(|_| NativeRefusal::MainDirUnknown)?;

        read_workflow(&main_dir)
            .map(|config| NativeConfig {
                checks: config.native.checks,
                run: config.native.run,
                invalid_run: Default::default(),
                prefixes: config.prefixes,
                branch: config.branch,
            })
            .map_err(NativeRefusal::InvalidWorkflow)
    }

    fn stable_branch(&self) -> BranchConfig {
        self.main_dir()
            .map(|main_dir| stable_branch_policy(&self.rooted_at(&main_dir)))
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests;
