//! A conferência da máquina e os passos que gravam, na ordem em que rodam.

use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};

use hexcore::TenantId;
use serde_json::{Value, json};

use super::super::action::Action;
use super::super::error::AppError;
use super::super::hooks::{install, refuse_conflict};
use super::super::runtime::{Runtime, user_hooks_dir};
use super::Setup;
use super::folder::{MAIN_BRANCH, PLANS_DIR, is_kept_file, request_path};
use super::refusal;
use super::request::Request;
use crate::ports::git::GitProbe;
use crate::ports::hooks::GitHooks;
use crate::ports::setup::{ScratchDir, write_whole};
use crate::probe::{GitVersion, ProbeError};
use crate::project::layout::{
    GITIGNORE_NAME, NOTES_DIR, NOTES_GITIGNORE_CONTENT, OMHL_DIR, WORKFLOW_FILE,
};
use crate::project::marker::MARKER_FILE;
use crate::project::paths::prepare_db_file;

const COMMIT_MESSAGE: &str = "chore: set up the project";
const WORKFLOW_CONTENT: &str =
    "version = 1\n\n[git]\nhooks = true\n\n[creation_gate]\nenabled = true\n";

fn probe_failed(error: &ProbeError) -> AppError {
    AppError::probe_failed(&error.message)
}

fn git_refused(error: &ProbeError) -> AppError {
    refusal::git_refused(&error.message)
}

/// Nenhum arquivo que já existe é regravado.
fn write_missing(path: &Path, content: &str) -> Result<(), AppError> {
    if fs::symlink_metadata(path).is_ok() {
        return Ok(());
    }
    replace(path, content.as_bytes())
}

fn replace(path: &Path, content: &[u8]) -> Result<(), AppError> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).map_err(|error| refusal::write_failed(dir, &error))?;
    }

    write_whole(path, content).map_err(|error| refusal::write_failed(path, &error))
}

impl Setup<'_> {
    /// Identidade e ganchos do git, lidos sem o repositório pai; devolve o `user.name`.
    pub(super) fn check_machine(&self) -> Result<String, AppError> {
        let exists = self.folder.is_dir();
        let base = match (exists, self.folder.parent()) {
            (false, Some(parent)) => parent,
            _ => &self.folder,
        };
        let git = GitProbe::new(base);
        if !matches!(git.version(), GitVersion::Reported(_)) {
            return Err(AppError::probe_failed("git cannot be run or read"));
        }
        let own = exists
            && git
                .has_own_repository()
                .map_err(|error| probe_failed(&error))?;
        let value = |key: &str| -> Result<Option<String>, AppError> {
            Ok(git
                .config_value(key, own)
                .map_err(|error| probe_failed(&error))?
                .filter(|value| !value.trim().is_empty()))
        };
        let (Some(name), Some(_)) = (value("user.name")?, value("user.email")?) else {
            return Err(refusal::identity_missing());
        };
        let hooks_dir = user_hooks_dir(self.env);
        let hooks_text = hooks_dir.as_deref().map(Path::to_string_lossy);
        if own {
            let hooks = GitHooks::new(&self.folder);
            let current = hooks
                .resolved_hooks_dir()
                .map_err(|reason| AppError::probe_failed(&reason))?;
            refuse_conflict(&hooks, &current, hooks_text.as_deref())?;
        } else {
            let configured = git
                .config_value("core.hooksPath", false)
                .map_err(|error| probe_failed(&error))?;
            if configured.is_some() && configured.as_deref() != hooks_text.as_deref() {
                return Err(AppError::hooks_path_conflict(""));
            }
        }

        Ok(name)
    }

    /// Os dois lotes num banco descartável: as recusas do `append` saem antes da primeira escrita.
    pub(super) fn validate_records(
        &self,
        tenant: &TenantId,
        request: &Request,
    ) -> Result<(), AppError> {
        let scratch =
            ScratchDir::create().map_err(|(path, error)| refusal::write_failed(&path, &error))?;
        let runtime = Runtime::at(
            scratch.path().to_path_buf(),
            tenant.clone(),
            scratch.db_path(),
            self.env,
        )?;
        let mut app = runtime.app()?;
        for batch in request.batches() {
            let action = Action::Append { request: batch };
            if let Err(error) = app.dispatch(self.caller, &action) {
                return Err(error.setup_request_refused(&action));
            }
        }

        Ok(())
    }

    fn project_runtime(&self, tenant: &TenantId) -> Result<Runtime, AppError> {
        prepare_db_file(&self.db_path)?;

        Runtime::at(
            self.folder.clone(),
            tenant.clone(),
            self.db_path.clone(),
            self.env,
        )
    }

    /// `received` só vem numa pasta nova: na retomada o pedido já está guardado.
    pub(super) fn apply(
        &self,
        tenant: &TenantId,
        request: &Request,
        received: Option<&[u8]>,
    ) -> Result<Value, AppError> {
        if !self.folder.is_dir() {
            fs::create_dir(&self.folder)
                .map_err(|error| refusal::write_failed(&self.folder, &error))?;
        }
        if let Some(bytes) = received {
            self.store_request(bytes)?;
        }
        let runtime = self.project_runtime(tenant)?;
        // Abrir cria o tenant, o que reserva o nome antes dos passos seguintes.
        drop(runtime.app()?);
        let plan = format!("{OMHL_DIR}/{PLANS_DIR}/{}.md", request.work_item.as_str());
        self.write_files(tenant, request, &plan)?;
        let git = GitProbe::new(&self.folder);
        self.prepare_repository(&git)?;
        self.commit_once(&git, &plan)?;
        let installed = install(
            &GitHooks::new(&self.folder),
            user_hooks_dir(self.env).as_deref(),
            false,
        )?;
        let mut app = runtime.app()?;
        for batch in request.batches() {
            app.dispatch(self.caller, &Action::Append { request: batch })?;
        }
        let untracked = git.untracked().map_err(|error| probe_failed(&error))?;
        let stored = request_path(&self.folder);
        fs::remove_file(&stored).map_err(|error| refusal::write_failed(&stored, &error))?;

        let mut done = json!({
            "state": "done",
            "resumed": received.is_none(),
            "folder": self.folder_text(),
            "tenant": tenant.as_str(),
            "work_item": request.work_item,
            "plan": plan,
            "guidelines": request.guideline_ids(),
            "premises": request.premise_ids(),
            "git_hooks": true,
            "creation_gate": true,
            "github": false,
            "untracked": untracked,
        });
        if let Some(warnings) = installed.get("warnings") {
            done["warnings"] = warnings.clone();
        }

        Ok(done)
    }

    /// O `.gitignore` das notas vem antes: o pedido nunca fica visível ao git.
    fn store_request(&self, bytes: &[u8]) -> Result<(), AppError> {
        let notes = self.folder.join(OMHL_DIR).join(NOTES_DIR);
        replace(
            &notes.join(GITIGNORE_NAME),
            NOTES_GITIGNORE_CONTENT.as_bytes(),
        )?;

        replace(&request_path(&self.folder), bytes)
    }

    fn write_files(
        &self,
        tenant: &TenantId,
        request: &Request,
        plan: &str,
    ) -> Result<(), AppError> {
        let marker = format!("version = 1\ntenant = \"{}\"\n", tenant.as_str());
        write_missing(&self.folder.join(MARKER_FILE), &marker)?;
        write_missing(
            &self.folder.join(OMHL_DIR).join(WORKFLOW_FILE),
            WORKFLOW_CONTENT,
        )?;
        if let Some(gitignore) = &request.gitignore {
            write_missing(&self.folder.join(GITIGNORE_NAME), gitignore)?;
        }

        write_missing(&self.folder.join(plan), &request.plan)
    }

    /// O `init` roda sempre antes de qualquer leitura: assim o git nunca responde pelo repositório pai.
    fn prepare_repository(&self, git: &GitProbe) -> Result<(), AppError> {
        git.init_repository().map_err(|error| git_refused(&error))?;
        if !git.head_exists().map_err(|error| probe_failed(&error))?
            && git
                .head_branch()
                .map_err(|error| probe_failed(&error))?
                .as_deref()
                != Some(MAIN_BRANCH)
        {
            git.point_head_at_main()
                .map_err(|error| git_refused(&error))?;
        }

        Ok(())
    }

    fn commit_once(&self, git: &GitProbe, plan: &str) -> Result<(), AppError> {
        let committed = match git.head_exists().map_err(|error| probe_failed(&error))? {
            true => git.head_entries().map_err(|error| probe_failed(&error))?,
            false => Vec::new(),
        };
        if committed.iter().any(|name| name == MARKER_FILE) {
            return Ok(());
        }
        self.check_machine()?;
        let mut paths = vec![
            OsString::from(MARKER_FILE),
            OsString::from(format!("{OMHL_DIR}/{WORKFLOW_FILE}")),
            OsString::from(plan),
        ];
        paths.extend(self.kept_files(&committed)?);

        git.commit_paths(&paths, COMMIT_MESSAGE)
            .map_err(|error| git_refused(&error))
    }

    fn kept_files(&self, committed: &[OsString]) -> Result<Vec<OsString>, AppError> {
        let unreadable = |error: std::io::Error| refusal::write_failed(&self.folder, &error);
        let mut kept: Vec<PathBuf> = Vec::new();
        for entry in fs::read_dir(&self.folder).map_err(unreadable)? {
            let entry = entry.map_err(unreadable)?;
            let name = entry.file_name();
            if is_kept_file(&name.to_string_lossy())
                && !entry.file_type().map_err(unreadable)?.is_dir()
                && !committed.contains(&name)
            {
                kept.push(name.into());
            }
        }
        kept.sort();

        Ok(kept.into_iter().map(PathBuf::into_os_string).collect())
    }
}
