use std::ffi::OsString;
use std::path::Path;

use ::omhl::facade::SessionSource;
use ::omhl::graphs;
use ::omhl::native::NativeBase;
use hexcore::{Config, DEFINITION_TYPE, Deps, Hexcore, Lineage};

use super::{FixedClock, SeqIds, tenant};

/// Um registro como o banco o guarda: a linhagem, se é retirada e a sessão que o gravou.
#[derive(Debug, PartialEq, Eq)]
pub struct Stamp {
    pub lineage: String,
    pub retired: bool,
    pub session: Option<String>,
}

impl Stamp {
    pub fn new(lineage: &str, retired: bool, session: &str) -> Stamp {
        Stamp {
            lineage: lineage.to_owned(),
            retired,
            session: Some(session.to_owned()),
        }
    }
}

fn with_hexcore<T>(db_path: &Path, read: impl FnOnce(&mut Hexcore<'_>) -> T) -> T {
    with_hexcore_at(db_path, &FixedClock::default(), &SeqIds::new(), read)
}

/// O `hexcore` cru do banco, sem a camada do `omhl`.
pub fn with_hexcore_at<T>(
    db_path: &Path,
    clock: &FixedClock,
    ids: &SeqIds,
    read: impl FnOnce(&mut Hexcore<'_>) -> T,
) -> T {
    let deps = Deps {
        clock,
        ids,
        catalog: graphs::catalog().expect("the embedded catalogs build"),
        native: &NativeBase,
    };
    let mut hexcore =
        Hexcore::open(&Config::new(db_path.to_path_buf()), deps).expect("hexcore opens");

    read(&mut hexcore)
}

/// Todo registro do tenant `acme` em ordem de `seq`; o `omhl` não imprime a sessão, só a varredura do `hexcore` a lê.
pub fn stamps(db_path: &Path) -> Vec<Stamp> {
    with_hexcore(db_path, |hexcore| {
        let mut found = Vec::new();
        hexcore
            .scan_records(&tenant("acme"), |record| {
                if record.type_name.as_str() == DEFINITION_TYPE {
                    return;
                }
                let lineage = match record.lineage {
                    Lineage::Node(id) => id.as_str().to_owned(),
                    Lineage::Relation { from, to, .. } => {
                        format!("{}>{}", from.as_str(), to.as_str())
                    }
                };
                found.push(Stamp {
                    lineage,
                    retired: record.retired,
                    session: record.session.map(|label| label.as_str().to_owned()),
                });
            })
            .expect("the scan runs");

        found
    })
}

pub fn raw_session(text: &str) -> SessionSource {
    SessionSource::Raw(OsString::from(text))
}

pub fn chain_head(db_path: &Path) -> (u64, String) {
    with_hexcore(db_path, |hexcore| {
        let head = hexcore
            .chain_head(&tenant("acme"))
            .expect("the head is read");

        (head.seq, head.hash.as_str().to_owned())
    })
}
