use std::path::PathBuf;

use hexcore::{Catalog, Config, Deps, Hexcore, NativeNodes};
use tempfile::TempDir;

use super::{FixedClock, SeqIds};

/// Donos do que um `Hexcore` empresta: diretório temporário, relógio e ids.
pub struct RawHarness {
    pub dir: TempDir,
    pub clock: FixedClock,
    pub ids: SeqIds,
}

impl RawHarness {
    pub fn new() -> RawHarness {
        RawHarness {
            dir: TempDir::new().expect("temporary directory is created"),
            clock: FixedClock::default(),
            ids: SeqIds::new(),
        }
    }

    pub fn db_path(&self) -> PathBuf {
        self.dir.path().join("hexcore.db")
    }

    pub fn config(&self) -> Config {
        Config::new(self.db_path())
    }

    /// Abre o `hexcore` sem criar tenant: o teste chama `ensure_tenant`.
    pub fn hexcore<'a>(&'a self, catalog: Catalog, native: &'a dyn NativeNodes) -> Hexcore<'a> {
        let deps = Deps {
            clock: &self.clock,
            ids: &self.ids,
            catalog,
            native,
        };

        Hexcore::open(&self.config(), deps).expect("hexcore opens")
    }
}

impl Default for RawHarness {
    fn default() -> RawHarness {
        RawHarness::new()
    }
}
