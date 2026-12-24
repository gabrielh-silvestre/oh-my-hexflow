//! Mede o tempo de um `append` de relation acíclica com o grafo em tamanhos crescentes.
//!
//! Rode no perfil dos testes: `cargo run -p hexcore --profile checks --locked --example append_acyclic_cost`.
//! O argumento opcional lista os tamanhos (pares vivos), separados por vírgula: `1000,10000,50000`.

use std::time::{Duration, Instant};

use hexcore::{
    AppendItem, AppendRequest, Author, Catalog, Clock, Config, Deps, Hexcore, IdGenerator,
    ItemBody, NativeNode, NativeNodes, RelationTypeDef, RelationTypeName, SemanticId, TenantId,
    TypeDef, TypeName,
};
use serde_json::json;
use uuid::Uuid;

const DEFAULT_SIZES: [usize; 4] = [1_000, 5_000, 20_000, 50_000];
const SAMPLES: usize = 15;
const BATCH: usize = 50;
const UUID_V7_BASE: u128 = 0x0192_a000_0000_7000_8000_0000_0000_0000;

struct BenchClock;

impl Clock for BenchClock {
    fn now(&self) -> String {
        "2026-12-18T12:00:00.000Z".to_owned()
    }
}

struct BenchIds(std::sync::atomic::AtomicU64);

impl IdGenerator for BenchIds {
    fn next(&self) -> Uuid {
        let n = self.0.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        Uuid::from_u128(UUID_V7_BASE | u128::from(n))
    }
}

struct NoNative;

impl NativeNodes for NoNative {
    fn lookup(&self, _id: &SemanticId) -> Option<NativeNode> {
        None
    }

    fn native_relations(&self, _relation_type: &RelationTypeName) -> Vec<(SemanticId, SemanticId)> {
        Vec::new()
    }

    fn catalog_version(&self) -> &str {
        "bench"
    }
}

fn catalog() -> Catalog {
    let note = TypeDef {
        name: TypeName::parse("note").expect("valid type name"),
        schema: json!({"type": "object"}),
        requires_snapshot: false,
        equivalent: None,
    };
    let after = RelationTypeDef {
        name: RelationTypeName::parse("after").expect("valid relation type name"),
        from: None,
        to: None,
        acyclic: true,
        equivalent: None,
    };

    Catalog::new(vec![note], vec![after]).expect("the bench catalog is accepted")
}

fn sid(n: usize) -> SemanticId {
    SemanticId::parse(&format!("n.{n}")).expect("valid semantic id")
}

fn request(items: Vec<AppendItem>) -> AppendRequest {
    AppendRequest {
        tenant: TenantId::parse("bench").expect("valid tenant"),
        author: Author {
            agent: "bench".to_owned(),
            model: None,
            client: "cli".to_owned(),
        },
        key: None,
        items,
    }
}

fn note(n: usize) -> AppendItem {
    AppendItem {
        body: ItemBody::Node {
            id: sid(n),
            type_name: TypeName::parse("note").expect("valid type name"),
            data: json!({}),
        },
        base: None,
        snapshot: None,
        external_id: None,
    }
}

fn after(from: usize, to: usize) -> AppendItem {
    AppendItem {
        body: ItemBody::Relation {
            relation_type: RelationTypeName::parse("after").expect("valid relation type name"),
            from: sid(from),
            to: sid(to),
        },
        base: None,
        snapshot: None,
        external_id: None,
    }
}

fn append_all(hexcore: &mut Hexcore<'_>, items: &[AppendItem]) {
    for batch in items.chunks(BATCH) {
        hexcore
            .append(&request(batch.to_vec()))
            .expect("the setup batch is appended");
    }
}

fn median(samples: &mut [Duration]) -> Duration {
    samples.sort();

    samples[samples.len() / 2]
}

fn measure(size: usize) {
    let dir = std::env::temp_dir().join(format!("hexcore-bench-{}-{size}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("the bench directory is created");
    let clock = BenchClock;
    let ids = BenchIds(std::sync::atomic::AtomicU64::new(1));
    let native = NoNative;
    let deps = Deps {
        clock: &clock,
        ids: &ids,
        catalog: catalog(),
        native: &native,
    };
    let mut hexcore =
        Hexcore::open(&Config::new(dir.join("bench.db")), deps).expect("hexcore opens");
    hexcore
        .ensure_tenant(&TenantId::parse("bench").expect("valid tenant"))
        .expect("the tenant is created");

    // cadeia n.0 <- n.1 <- ... : `size` pares vivos, mais SAMPLES nós soltos para as medidas
    let nodes = size + 1 + SAMPLES;
    append_all(&mut hexcore, &(0..nodes).map(note).collect::<Vec<_>>());
    append_all(
        &mut hexcore,
        &(1..=size).map(|n| after(n, n - 1)).collect::<Vec<_>>(),
    );

    let mut node_samples = Vec::new();
    let mut relation_samples = Vec::new();
    for sample in 0..SAMPLES {
        let loose = size + 1 + sample;
        let started = Instant::now();
        hexcore
            .append(&request(vec![after(loose, 0)]))
            .expect("the measured relation is appended");
        relation_samples.push(started.elapsed());

        let started = Instant::now();
        hexcore
            .append(&request(vec![note(nodes + sample)]))
            .expect("the baseline node is appended");
        node_samples.push(started.elapsed());
    }
    drop(hexcore);
    let _ = std::fs::remove_dir_all(&dir);

    println!(
        "pairs={size:>6}  relation append median={:>9.2?}  max={:>9.2?}  | node append median={:>9.2?}",
        median(&mut relation_samples),
        relation_samples.iter().max().copied().unwrap_or_default(),
        median(&mut node_samples),
    );
}

fn main() {
    let sizes: Vec<usize> = match std::env::args().nth(1) {
        Some(list) => list
            .split(',')
            .map(|size| size.trim().parse().expect("sizes are positive integers"))
            .collect(),
        None => DEFAULT_SIZES.to_vec(),
    };
    println!("append of an acyclic relation, {SAMPLES} samples per size (median and max)");
    for size in sizes {
        measure(size);
    }
}
