//! As recusas do `omhl setup`.

use std::path::Path;

use serde_json::json;

use super::super::error::AppError;
use crate::guidance::Guidance;

pub(super) fn parent_missing() -> AppError {
    AppError::refusal(
        "setup-parent-missing",
        "/folder",
        Guidance {
            cause: "the parent folder does not exist; the setup creates only the last folder",
            next_step: "create the parent folder, or choose a folder inside an existing one",
        },
    )
}

pub(super) fn folder_not_new(found: &[String]) -> AppError {
    AppError::refusal(
        "setup-folder-not-new",
        "/folder",
        Guidance {
            cause: "this folder is not a new project",
            next_step: "choose an empty or missing folder",
        },
    )
    .with_context(json!({ "found": found }))
}

pub(super) fn linked_path(path: &Path, name: &Path) -> AppError {
    AppError::refusal_owned(
        "setup-folder-not-new",
        "/folder",
        format!(
            "this folder is not a new project: {} is a link, is not a folder or points git elsewhere",
            path.display()
        ),
        "remove it, or choose an empty or missing folder".to_owned(),
    )
    .with_context(json!({ "found": [name.to_string_lossy()] }))
}

pub(super) fn tenant_taken() -> AppError {
    AppError::refusal(
        "setup-tenant-taken",
        "/tenant",
        Guidance {
            cause: "this name is already used by another project on this machine",
            next_step: "choose another project name",
        },
    )
}

pub(super) fn tenant_invalid() -> AppError {
    AppError::refusal(
        "setup-tenant-invalid",
        "/tenant",
        Guidance {
            cause: "a project name has 1 to 63 characters of a-z, 0-9 and -, and does not start with -",
            next_step: "choose another project name",
        },
    )
}

pub(super) fn identity_missing() -> AppError {
    AppError::refusal(
        "setup-identity-missing",
        "/git",
        Guidance {
            cause: "git does not know who you are; set user.name and user.email",
            next_step: "run git config --global user.name and git config --global user.email",
        },
    )
}

pub(super) fn request_missing() -> AppError {
    AppError::refusal(
        "setup-request-missing",
        "",
        Guidance {
            cause: "this folder is new and no request came on stdin",
            next_step: "send the approved request as JSON on stdin",
        },
    )
}

/// `pointer` e `reason` nunca levam valor do pedido.
pub(super) fn request_invalid(pointer: &str, reason: &str) -> AppError {
    let shown = match pointer.is_empty() {
        true => "the request",
        false => pointer,
    };

    AppError::refusal_owned(
        "setup-request-invalid",
        pointer,
        format!("the request is invalid: {shown}: {reason}"),
        "fix the field in the request and send it again".to_owned(),
    )
}

/// Qualquer recusa do pedido guardado diz qual arquivo corrigir.
pub(super) fn stored_request_invalid(path: &Path, refused: AppError) -> AppError {
    refused.in_stored_setup_request(
        path,
        "fix that file and run omhl setup on the folder with no input",
    )
}

pub(super) fn request_differs() -> AppError {
    AppError::refusal(
        "setup-request-differs",
        "",
        Guidance {
            cause: "a setup of this folder is half done; run it with no input to finish it",
            next_step: "run omhl setup on the folder with no input",
        },
    )
}

pub(super) fn git_refused(message: &str) -> AppError {
    AppError::refusal_owned(
        "setup-git-refused",
        "/git",
        format!("git refused a step of the setup: {message}"),
        "remove the cause and run omhl setup on the folder with no input".to_owned(),
    )
}

pub(super) fn write_failed(path: &Path, error: &std::io::Error) -> AppError {
    AppError::refusal_owned(
        "setup-write-failed",
        "/folder",
        format!("cannot write {}: {error}", path.display()),
        "remove the cause and run omhl setup on the folder again".to_owned(),
    )
    .with_context(json!({ "path": path.to_string_lossy() }))
}
