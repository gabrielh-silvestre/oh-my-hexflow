use std::sync::atomic::{AtomicU64, Ordering};

use hexcore::{
    AppendItem, AppendRequest, Author, Catalog, Clock, Config, Deps, ErrorCode, Hexcore,
    HexcoreError, IdGenerator, ItemBody, NativeNode, NativeNodes, NodeHistory, Policy,
    RelationTypeName, SemanticId, TenantId, TypeDef, TypeName, Version,
};
use hexlog::CallerTerms;
use serde_json::{Value, json};
use tempfile::TempDir;
use uuid::Uuid;

pub const TICKET: CallerTerms = CallerTerms {
    context_field: "ticket",
    guideline_successors: &[],
};

pub const TICKET_WITH_SUCCESSOR: CallerTerms = CallerTerms {
    context_field: "ticket",
    guideline_successors: &["policy-note"],
};

struct FixedClock;

impl Clock for FixedClock {
    fn now(&self) -> String {
        "2026-11-07T12:00:00.000Z".to_owned()
    }
}

#[derive(Default)]
struct SeqIds(AtomicU64);

impl IdGenerator for SeqIds {
    fn next(&self) -> Uuid {
        let n = self.0.fetch_add(1, Ordering::Relaxed);

        Uuid::from_u128(0x0192_a000_0000_7000_8000_0000_0000_0000 | u128::from(n + 1))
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
        "v1"
    }
}

pub struct Harness {
    dir: TempDir,
    clock: FixedClock,
    ids: SeqIds,
    native: NoNative,
}

impl Harness {
    pub fn new() -> Harness {
        Harness {
            dir: TempDir::new().expect("temporary directory is created"),
            clock: FixedClock,
            ids: SeqIds::default(),
            native: NoNative,
        }
    }

    /// Hexcore com o catálogo do hexlog, mais os tipos próprios de quem chama, e o tenant `acme`.
    pub fn open(&self, terms: &CallerTerms, own_types: &[&str]) -> Hexcore<'_> {
        let (mut nodes, relations) = hexlog::histories(terms).expect("the histories build");
        nodes.extend(own_types.iter().map(|name| own_type(name)));
        let deps = Deps {
            clock: &self.clock,
            ids: &self.ids,
            catalog: Catalog::with_history(nodes, relations).expect("the catalog builds"),
            native: &self.native,
        };
        let mut hexcore = Hexcore::open(&Config::new(self.dir.path().join("hexcore.db")), deps)
            .expect("hexcore opens");
        hexcore
            .ensure_tenant(&tenant())
            .expect("the tenant is created");

        hexcore
    }
}

fn own_type(name: &str) -> NodeHistory {
    NodeHistory {
        policy: Policy::Grows,
        versions: vec![(
            Version { major: 1, minor: 0 },
            TypeDef {
                name: TypeName::parse(name).expect("valid type name"),
                schema: json!({"type": "object"}),
                requires_snapshot: false,
                equivalent: None,
            },
        )],
    }
}

pub fn tenant() -> TenantId {
    TenantId::parse("acme").expect("valid tenant")
}

pub fn sid(text: &str) -> SemanticId {
    SemanticId::parse(text).expect("valid semantic id")
}

pub fn node(id: &str, type_name: &str, data: Value) -> AppendItem {
    item(ItemBody::Node {
        id: sid(id),
        type_name: TypeName::parse(type_name).expect("valid type name"),
        data,
    })
}

pub fn relation(relation_type: &str, from: &str, to: &str) -> AppendItem {
    item(ItemBody::Relation {
        relation_type: RelationTypeName::parse(relation_type).expect("valid relation type name"),
        from: sid(from),
        to: sid(to),
    })
}

fn item(body: ItemBody) -> AppendItem {
    AppendItem {
        body,
        base: None,
        snapshot: None,
        external_id: None,
    }
}

pub fn append(hexcore: &mut Hexcore<'_>, items: Vec<AppendItem>) -> Result<(), HexcoreError> {
    let request = AppendRequest {
        tenant: tenant(),
        author: Author {
            agent: "tester".to_owned(),
            model: None,
            client: "cli".to_owned(),
        },
        key: None,
        items,
    };

    hexcore.append(&request).map(drop)
}

pub fn stored_data(hexcore: &mut Hexcore<'_>, id: &str) -> Value {
    hexcore
        .get(&tenant(), &sid(id))
        .expect("the node is read")
        .expect("the node exists")
        .data
}

pub fn assert_invalid_record(result: Result<(), HexcoreError>) {
    let error = result.expect_err("the record is refused");

    assert_eq!(error.code, ErrorCode::InvalidRecord, "{error:?}");
}
