use std::path::Path;
use std::time::Duration;

use futures_executor::block_on;
use hexlog::{Config, Deps, ErrorCode, Hexlog, IdGenerator};
use serde_json::json;
use sqlx::sqlite::{SqliteConnectOptions, SqliteConnection};
use sqlx::{Connection, Row};
use uuid::Uuid;

use crate::support;
use support::catalog::reference_catalog;
use support::{Harness, assert_refusal, node, request, revise, tenant};

const INSERT_RECORD: &str = "INSERT INTO records \
    (tenant, seq, id, prev_hash, hash, body, at, type, lineage_kind, lineage_key, retired, revises, def_hash) \
    VALUES (?, ?, ?, ?, ?, '{}', '2026-11-07T12:00:00.000Z', 'note', 'node', ?, 0, ?, ?)";

struct Raw {
    conn: SqliteConnection,
}

impl Raw {
    fn open(path: &Path) -> Raw {
        let options = SqliteConnectOptions::new()
            .filename(path)
            .foreign_keys(true);
        Raw {
            conn: block_on(SqliteConnection::connect_with(&options)).expect("raw connection opens"),
        }
    }

    fn create(path: &Path) -> Raw {
        let options = SqliteConnectOptions::new()
            .filename(path)
            .create_if_missing(true);
        Raw {
            conn: block_on(SqliteConnection::connect_with(&options))
                .expect("raw connection creates"),
        }
    }

    fn close(self) {
        block_on(self.conn.close()).expect("raw connection closes");
    }

    fn run(&mut self, sql: &'static str) -> Result<(), sqlx::Error> {
        block_on(sqlx::raw_sql(sql).execute(&mut self.conn)).map(|_| ())
    }

    fn journal_mode(&mut self) -> String {
        block_on(sqlx::query_scalar::<_, String>("PRAGMA journal_mode").fetch_one(&mut self.conn))
            .expect("journal_mode reads")
    }

    fn record_row(&mut self, tenant: &str, seq: i64) -> (String, String) {
        let row = block_on(
            sqlx::query("SELECT hash, def_hash FROM records WHERE tenant = ? AND seq = ?")
                .bind(tenant)
                .bind(seq)
                .fetch_one(&mut self.conn),
        )
        .expect("record row exists");
        (
            row.try_get::<String, _>(0).expect("hash"),
            row.try_get::<String, _>(1).expect("def_hash"),
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn insert_record(
        &mut self,
        tenant: &str,
        seq: i64,
        id: &str,
        prev_hash: &str,
        hash: &str,
        lineage_key: &str,
        revises: Option<&str>,
        def_hash: &str,
    ) -> Result<(), sqlx::Error> {
        block_on(
            sqlx::query(INSERT_RECORD)
                .bind(tenant)
                .bind(seq)
                .bind(id)
                .bind(prev_hash)
                .bind(hash)
                .bind(lineage_key)
                .bind(revises)
                .bind(def_hash)
                .execute(&mut self.conn),
        )
        .map(|_| ())
    }
}

fn db_failure<T>(result: Result<T, sqlx::Error>) -> sqlx::Error {
    match result {
        Err(error) => error,
        Ok(_) => panic!("expected a database error"),
    }
}

fn db_code(error: &sqlx::Error) -> String {
    error
        .as_database_error()
        .and_then(|database| database.code())
        .map(|code| code.into_owned())
        .expect("a database error with a code")
}

struct FixedIds;

impl IdGenerator for FixedIds {
    fn next(&self) -> Uuid {
        Uuid::from_u128(0x0192_a000_0000_7000_8000_0000_0000_0001)
    }
}

#[test]
fn it_should_refuse_updates_and_deletes() {
    let harness = Harness::new();
    let mut hexlog = harness.open_acme();
    hexlog
        .append(&request(
            "acme",
            Some("k1"),
            vec![node("a.one", "note", json!({}))],
        ))
        .unwrap();
    drop(hexlog);
    let mut raw = Raw::open(&harness.db_path());
    let statements = [
        "UPDATE tenants SET created_at = 'x'",
        "DELETE FROM tenants",
        "UPDATE records SET at = 'x'",
        "DELETE FROM records",
        "UPDATE batches SET fingerprint = 'x'",
        "DELETE FROM batches",
    ];

    let codes: Vec<String> = statements
        .into_iter()
        .map(|sql| db_code(&db_failure(raw.run(sql))))
        .collect();

    assert_eq!(codes, ["1811"; 6]);
}

#[test]
fn it_should_refuse_out_of_order_seq_and_a_wrong_prev_hash() {
    let harness = Harness::new();
    let mut hexlog = harness.open_acme();
    hexlog
        .append(&request(
            "acme",
            None,
            vec![node("a.one", "note", json!({}))],
        ))
        .unwrap();
    drop(hexlog);
    let mut raw = Raw::open(&harness.db_path());
    let (hash_one, def_hash) = raw.record_row("acme", 1);

    let out_of_order = db_failure(raw.insert_record(
        "acme",
        3,
        "acme:0192a000-0000-7000-8000-000000000099",
        &hash_one,
        &"a".repeat(64),
        "a.two",
        None,
        &def_hash,
    ));
    let wrong_prev_hash = db_failure(raw.insert_record(
        "acme",
        2,
        "acme:0192a000-0000-7000-8000-000000000098",
        &"0".repeat(64),
        &"b".repeat(64),
        "a.two",
        None,
        &def_hash,
    ));

    assert_eq!(db_code(&out_of_order), "1811");
    assert_eq!(db_code(&wrong_prev_hash), "1811");
}

#[test]
fn it_should_refuse_a_second_root_for_the_same_lineage_at_the_index_level() {
    let harness = Harness::new();
    let mut hexlog = harness.open_acme();
    hexlog
        .append(&request(
            "acme",
            None,
            vec![node("a.one", "note", json!({}))],
        ))
        .unwrap();
    drop(hexlog);
    let mut raw = Raw::open(&harness.db_path());
    let (hash_one, def_hash) = raw.record_row("acme", 1);

    let error = db_failure(raw.insert_record(
        "acme",
        2,
        "acme:0192a000-0000-7000-8000-000000000099",
        &hash_one,
        &"a".repeat(64),
        "a.one",
        None,
        &def_hash,
    ));

    assert_eq!(db_code(&error), "2067");
}

#[test]
fn it_should_refuse_a_second_successor_of_the_same_record_at_the_index_level() {
    let harness = Harness::new();
    let mut hexlog = harness.open_acme();
    let first = hexlog
        .append(&request(
            "acme",
            None,
            vec![node("a.one", "note", json!({}))],
        ))
        .unwrap();
    let root_id = first.records[0].id.clone();
    hexlog
        .append(&request(
            "acme",
            None,
            vec![revise(node("a.one", "note", json!({})), &root_id)],
        ))
        .unwrap();
    drop(hexlog);
    let mut raw = Raw::open(&harness.db_path());
    let (hash_two, def_hash) = raw.record_row("acme", 2);

    let error = db_failure(raw.insert_record(
        "acme",
        3,
        "acme:0192a000-0000-7000-8000-000000000099",
        &hash_two,
        &"a".repeat(64),
        "a.one",
        Some(root_id.as_str()),
        &def_hash,
    ));

    assert_eq!(db_code(&error), "2067");
}

#[test]
fn it_should_refuse_a_database_with_a_newer_user_version() {
    let harness = Harness::new();
    drop(harness.open());
    let mut raw = Raw::open(&harness.db_path());
    raw.run("PRAGMA user_version = 2").unwrap();
    raw.close();

    let error = harness
        .try_open_with(&harness.config(), reference_catalog())
        .err()
        .unwrap();

    assert_refusal(
        &error,
        ErrorCode::StoreError,
        "unsupported-schema-version",
        "",
    );
}

#[test]
fn it_should_refuse_a_non_empty_database_with_user_version_zero() {
    let harness = Harness::new();
    let mut raw = Raw::create(&harness.db_path());
    raw.run("CREATE TABLE stray (id INTEGER)").unwrap();
    raw.close();

    let error = harness
        .try_open_with(&harness.config(), reference_catalog())
        .err()
        .unwrap();

    assert_refusal(
        &error,
        ErrorCode::StoreError,
        "unsupported-schema-version",
        "",
    );
}

#[test]
fn it_should_keep_all_data_after_reopening_the_database() {
    let harness = Harness::new();
    let before = {
        let mut hexlog = harness.open_acme();
        hexlog
            .append(&request(
                "acme",
                None,
                vec![
                    node("a.one", "note", json!({})),
                    node("a.two", "note", json!({})),
                ],
            ))
            .unwrap();
        hexlog.chain_head(&tenant("acme")).unwrap()
    };

    let mut reopened = harness.open();
    let after = reopened.chain_head(&tenant("acme")).unwrap();

    assert_eq!(after, before);
    assert_eq!(after.seq, 2);
}

#[test]
fn it_should_refuse_a_repeated_record_id_with_store_error_2067() {
    let harness = Harness::new();
    let deps = Deps {
        clock: &harness.clock,
        ids: &FixedIds,
        catalog: reference_catalog(),
        native: &harness.native,
    };
    let mut hexlog = Hexlog::open(&harness.config(), deps).unwrap();
    hexlog.ensure_tenant(&tenant("acme")).unwrap();
    hexlog
        .append(&request(
            "acme",
            None,
            vec![node("a.one", "note", json!({}))],
        ))
        .unwrap();

    let id_error = hexlog
        .append(&request(
            "acme",
            None,
            vec![node("a.two", "note", json!({}))],
        ))
        .unwrap_err();

    assert_refusal(&id_error, ErrorCode::StoreError, "2067", "");
}

#[test]
fn it_should_open_in_wal_mode_and_enforce_foreign_keys() {
    let harness = Harness::new();
    drop(harness.open_acme());
    let mut raw = Raw::open(&harness.db_path());
    let mode = raw.journal_mode();
    // The public API cannot write an orphan batch, so a trigger removes the record under it.
    raw.run(
        "DROP TRIGGER records_no_delete; \
         CREATE TRIGGER drop_inserted_record AFTER INSERT ON records \
         BEGIN \
           DELETE FROM records WHERE tenant = NEW.tenant AND seq = NEW.seq; \
         END;",
    )
    .unwrap();
    raw.close();
    let mut hexlog = harness.open();

    let error = hexlog
        .append(&request(
            "acme",
            Some("k1"),
            vec![node("a.one", "note", json!({}))],
        ))
        .unwrap_err();

    assert_eq!(mode, "wal");
    assert_refusal(&error, ErrorCode::StoreError, "787", "");
}

#[test]
fn it_should_open_an_initialized_database_while_another_connection_holds_the_write_lock() {
    let harness = Harness::new();
    drop(harness.open());
    let mut holder = Raw::open(&harness.db_path());
    holder.run("BEGIN IMMEDIATE").unwrap();
    let config = Config {
        busy_timeout: Duration::from_millis(50),
        ..harness.config()
    };

    let reopened = harness
        .try_open_with(&config, reference_catalog())
        .map(|_| ());

    assert_eq!(reopened, Ok(()));
    holder.run("ROLLBACK").unwrap();
}

#[test]
fn it_should_refuse_a_database_with_user_version_1_and_no_tables() {
    let harness = Harness::new();
    let mut raw = Raw::create(&harness.db_path());
    raw.run("PRAGMA user_version = 1").unwrap();
    raw.close();

    let error = harness
        .try_open_with(&harness.config(), reference_catalog())
        .err()
        .unwrap();

    assert_refusal(&error, ErrorCode::StoreError, "schema-missing", "");
}
