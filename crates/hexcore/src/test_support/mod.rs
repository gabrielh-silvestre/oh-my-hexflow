//! Cópias dos helpers de `tests/integration/support/` e de `tests/integration/catalog.rs`: uma mudança aqui vale
//! também lá, e vice-versa.

pub mod catalog;

use std::sync::atomic::{AtomicU64, Ordering};

use uuid::Uuid;

use crate::IdGenerator;

const UUID_V7_BASE: u128 = 0x0192_a000_0000_7000_8000_0000_0000_0000;

pub struct SeqIds(AtomicU64);

impl SeqIds {
    pub fn new() -> SeqIds {
        SeqIds(AtomicU64::new(1))
    }
}

impl Default for SeqIds {
    fn default() -> SeqIds {
        SeqIds::new()
    }
}

impl IdGenerator for SeqIds {
    fn next(&self) -> Uuid {
        let n = self.0.fetch_add(1, Ordering::Relaxed);
        Uuid::from_u128(UUID_V7_BASE | u128::from(n))
    }
}
