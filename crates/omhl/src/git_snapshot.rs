//! As referências que o omhl aceita: só commit e árvore do git, sempre por hash.

use hexcore::{Detail, ErrorCode, HexcoreError, Snapshot};

const CODE: &str = "snapshot-format";
const MESSAGE: &str = "invalid snapshot";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SnapshotKind {
    GitCommit,
    GitTree,
}

impl SnapshotKind {
    pub fn as_str(self) -> &'static str {
        match self {
            SnapshotKind::GitCommit => "git-commit",
            SnapshotKind::GitTree => "git-tree",
        }
    }

    pub fn parse(text: &str) -> Option<SnapshotKind> {
        match text {
            "git-commit" => Some(SnapshotKind::GitCommit),
            "git-tree" => Some(SnapshotKind::GitTree),
            _ => None,
        }
    }

    /// Confere só o formato do hash, nunca a existência do objeto.
    pub fn snapshot(self, id: &str) -> Result<Snapshot, HexcoreError> {
        let is_hash = matches!(id.len(), 40 | 64)
            && id.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'));
        if is_hash {
            Snapshot::new(self.as_str(), id)
        } else {
            Err(refusal())
        }
    }
}

fn refusal() -> HexcoreError {
    HexcoreError {
        code: ErrorCode::InvalidRecord,
        message: MESSAGE.to_owned(),
        details: vec![Detail {
            path: String::new(),
            code: CODE.to_owned(),
            message: MESSAGE.to_owned(),
            current: None,
            retired: None,
        }],
    }
}
