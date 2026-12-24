//! `omhl setup`: confere a pasta e a máquina e executa os passos, cada um detectado pelo resultado.

mod folder;
mod refusal;
mod request;
mod steps;

use std::path::{Path, PathBuf};

use hexcore::TenantId;
use serde_json::{Value, json};

use self::folder::{Found, State};
use self::request::Request;
use super::action::Caller;
use super::error::AppError;
use super::input::parse_json_text;
use super::runtime::{Runtime, is_inside, user_hooks_dir};
use crate::ports::files::read_regular_utf8;
use crate::project::paths::default_db_path;
use crate::project::{Env, ProjectError};

const CONFIGURED_MESSAGE: &str =
    "this project is already set up; its records live on the machine that ran the setup";

pub(super) struct Setup<'a> {
    folder: PathBuf,
    db_path: PathBuf,
    env: &'a Env<'a>,
    caller: &'a Caller,
}

pub(super) fn run(
    start: &Path,
    db: Option<&Path>,
    env: &Env<'_>,
    caller: &Caller,
    folder: &Path,
    check: Option<&str>,
    input: &[u8],
) -> Result<Value, AppError> {
    let folder = folder::resolve(start, folder)?;
    let db_path = match db {
        Some(path) => path.to_path_buf(),
        None => default_db_path(env)?,
    };
    if is_inside(&db_path, &folder)? {
        return Err(AppError::db_inside_project());
    }
    let setup = Setup {
        folder,
        db_path,
        env,
        caller,
    };
    folder::refuse_linked_records(&setup.folder)?;
    let state = folder::state(&setup.folder)?;
    // Um projeto já configurado nada grava, e uma worktree dele tem `.git` como arquivo.
    if !matches!(state, State::Configured) {
        folder::refuse_linked_repository(&setup.folder)?;
    }
    match (state, check) {
        (State::Configured, _) => Ok(setup.configured()),
        (State::Resume, Some(_)) => {
            setup.check_machine()?;
            Ok(json!({ "state": "resume", "folder": setup.folder_text() }))
        }
        (State::New(found), Some(tenant)) => setup.check_new(tenant, &found),
        (State::Resume, None) => setup.resume(input),
        (State::New(found), None) => setup.start(input, &found),
    }
}

impl Setup<'_> {
    fn folder_text(&self) -> String {
        self.folder.to_string_lossy().into_owned()
    }

    fn configured(&self) -> Value {
        json!({
            "state": "configured",
            "folder": self.folder_text(),
            "message": CONFIGURED_MESSAGE,
        })
    }

    fn check_new(&self, tenant: &str, found: &Found) -> Result<Value, AppError> {
        self.free_tenant(tenant)?;
        let user_name = self.check_machine()?;

        Ok(json!({
            "state": "new",
            "folder": self.folder_text(),
            "tenant": tenant,
            "user_name": user_name,
            "gitignore": found.gitignore,
            "hidden": found.hidden,
        }))
    }

    /// Sem o arquivo do banco todo nome está livre, e a conferência não cria o banco nem o tenant.
    fn free_tenant(&self, tenant: &str) -> Result<TenantId, AppError> {
        let tenant = TenantId::parse(tenant).map_err(|_| refusal::tenant_invalid())?;
        let exists = self.db_path.try_exists().map_err(|error| ProjectError {
            code: "database-file",
            message: format!("{}: {error}", self.db_path.display()),
        })?;
        if exists
            && Runtime::at(
                self.folder.clone(),
                tenant.clone(),
                self.db_path.clone(),
                self.env,
            )?
            .tenant_exists()?
        {
            return Err(refusal::tenant_taken());
        }

        Ok(tenant)
    }

    fn start(&self, input: &[u8], found: &Found) -> Result<Value, AppError> {
        if input.trim_ascii().is_empty() {
            return Err(refusal::request_missing());
        }
        let request = Request::parse(&parse_json_text(input)?)?;
        let tenant = self.free_tenant(&request.tenant)?;
        self.check_machine()?;
        if !found.gitignore && request.gitignore.is_none() {
            return Err(refusal::request_invalid(
                "/gitignore",
                "missing field, required because the folder has no .gitignore",
            ));
        }
        self.validate_records(&tenant, &request)?;

        self.apply(&tenant, &request, Some(input))
    }

    fn resume(&self, input: &[u8]) -> Result<Value, AppError> {
        let path = folder::request_path(&self.folder);
        let invalid = |refused: AppError| refusal::stored_request_invalid(&path, refused);
        let stored =
            read_regular_utf8(&path, super::input::INPUT_MAX_BYTES as u64).map_err(|reason| {
                let reason = format!("cannot be read: {reason}");
                invalid(refusal::request_invalid("", &reason))
            })?;
        let stored = parse_json_text(stored.as_bytes()).map_err(invalid)?;
        if !input.trim_ascii().is_empty() && parse_json_text(input)? != stored {
            return Err(refusal::request_differs());
        }
        let request = Request::parse(&stored).map_err(invalid)?;
        let tenant =
            TenantId::parse(&request.tenant).map_err(|_| invalid(refusal::tenant_invalid()))?;
        self.check_machine()?;
        // O arquivo veio da pasta: passa pela mesma validação antes da primeira escrita.
        self.validate_records(&tenant, &request)
            .map_err(|refused| match refused.code() == "setup-request-invalid" {
                true => invalid(refused),
                false => refused,
            })?;

        self.apply(&tenant, &request, None)
    }

    fn hooks_dir(&self) -> Option<PathBuf> {
        user_hooks_dir(self.env)
    }
}
