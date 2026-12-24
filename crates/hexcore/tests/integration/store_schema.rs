use std::time::Duration;

use hexcore::{Config, Deps, ErrorCode, Hexcore, IdGenerator};
use serde_json::json;
use uuid::Uuid;

use crate::support;
use support::catalog::reference_catalog;
use support::{
    DEFINITIONS, Harness, Raw, append_one, assert_refusal, node, request, revise, sid, tenant,
};

const REOPEN_ROUNDS: u64 = 100;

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

const FIRST_SEQ: i64 = DEFINITIONS as i64 + 1;

struct FixedIds(Uuid);

impl IdGenerator for FixedIds {
    fn next(&self) -> Uuid {
        self.0
    }
}

#[test]
fn it_should_refuse_updates_and_deletes() {
    let harness = Harness::new();
    let mut hexcore = harness.open_acme();
    hexcore
        .append(&request(
            "acme",
            Some("k1"),
            vec![node("a.one", "note", json!({}))],
        ))
        .unwrap();
    drop(hexcore);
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
    let mut hexcore = harness.open_acme();
    hexcore
        .append(&request(
            "acme",
            None,
            vec![node("a.one", "note", json!({}))],
        ))
        .unwrap();
    drop(hexcore);
    let mut raw = Raw::open(&harness.db_path());
    let (hash_one, def_hash) = raw.record_row("acme", FIRST_SEQ);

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
    let mut hexcore = harness.open_acme();
    hexcore
        .append(&request(
            "acme",
            None,
            vec![node("a.one", "note", json!({}))],
        ))
        .unwrap();
    drop(hexcore);
    let mut raw = Raw::open(&harness.db_path());
    let (hash_one, def_hash) = raw.record_row("acme", FIRST_SEQ);

    let error = db_failure(raw.insert_record(
        "acme",
        FIRST_SEQ + 1,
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
    let mut hexcore = harness.open_acme();
    let first = hexcore
        .append(&request(
            "acme",
            None,
            vec![node("a.one", "note", json!({}))],
        ))
        .unwrap();
    let root_id = first.records[0].id.clone();
    hexcore
        .append(&request(
            "acme",
            None,
            vec![revise(node("a.one", "note", json!({})), &root_id)],
        ))
        .unwrap();
    drop(hexcore);
    let mut raw = Raw::open(&harness.db_path());
    let (hash_two, def_hash) = raw.record_row("acme", FIRST_SEQ + 1);

    let error = db_failure(raw.insert_record(
        "acme",
        FIRST_SEQ + 2,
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
        let mut hexcore = harness.open_acme();
        hexcore
            .append(&request(
                "acme",
                None,
                vec![
                    node("a.one", "note", json!({})),
                    node("a.two", "note", json!({})),
                ],
            ))
            .unwrap();
        hexcore.chain_head(&tenant("acme")).unwrap()
    };

    let mut reopened = harness.open();
    let after = reopened.chain_head(&tenant("acme")).unwrap();

    assert_eq!(after, before);
    assert_eq!(after.seq, DEFINITIONS + 2);
}

#[test]
fn it_should_refuse_a_repeated_record_id_with_store_error_2067() {
    let harness = Harness::new();
    let mut hexcore = harness.open_acme();
    let first = append_one(&mut hexcore, node("a.one", "note", json!({})));
    drop(hexcore);
    let repeated = first
        .as_str()
        .rsplit(':')
        .next()
        .expect("record id has a uuid");
    let ids = FixedIds(Uuid::parse_str(repeated).expect("valid uuid"));
    let deps = Deps {
        clock: &harness.clock,
        ids: &ids,
        catalog: reference_catalog(),
        native: &harness.native,
    };
    let mut hexcore = Hexcore::open(&harness.config(), deps).unwrap();

    let id_error = hexcore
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
    let mut seeded = harness.open_acme();
    append_one(&mut seeded, node("a.seed", "note", json!({})));
    drop(seeded);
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
    let mut hexcore = harness.open();

    let error = hexcore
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

#[test]
fn it_should_report_busy_when_another_connection_holds_the_write_lock() {
    let harness = Harness::new();
    let config = Config {
        busy_timeout: Duration::from_millis(50),
        ..harness.config()
    };
    let mut hexcore = harness.open_acme_with(&config, reference_catalog());
    append_one(&mut hexcore, node("a.one", "note", json!({})));
    let mut holder = Raw::open(&harness.db_path());
    holder.run("BEGIN IMMEDIATE").unwrap();

    let error = hexcore
        .append(&request(
            "acme",
            None,
            vec![node("a.two", "note", json!({}))],
        ))
        .unwrap_err();
    holder.run("ROLLBACK").unwrap();

    assert_refusal(&error, ErrorCode::Busy, "busy", "");
    assert_eq!(
        hexcore.chain_head(&tenant("acme")).unwrap().seq,
        DEFINITIONS + 1
    );
}

#[test]
fn it_should_accept_a_new_write_after_a_non_constraint_error() {
    let harness = Harness::new();
    let mut hexcore = harness.open_acme();
    append_one(&mut hexcore, node("a.one", "note", json!({})));
    let mut raw = Raw::open(&harness.db_path());
    raw.run("ALTER TABLE batches RENAME TO batches_gone")
        .unwrap();

    let error = hexcore
        .append(&request(
            "acme",
            Some("k1"),
            vec![node("a.two", "note", json!({}))],
        ))
        .unwrap_err();
    raw.run("ALTER TABLE batches_gone RENAME TO batches")
        .unwrap();
    let outcome = hexcore
        .append(&request(
            "acme",
            Some("k1"),
            vec![node("a.two", "note", json!({}))],
        ))
        .unwrap();

    assert_refusal(&error, ErrorCode::StoreError, "1", "");
    assert_eq!(outcome.chain_head.seq, DEFINITIONS + 2);
    assert_eq!(
        hexcore.chain_head(&tenant("acme")).unwrap().seq,
        DEFINITIONS + 2
    );
}

#[test]
fn it_should_refuse_a_typed_read_when_a_stored_row_has_a_corrupt_value() {
    let harness = Harness::new();
    let mut hexcore = harness.open_acme();
    append_one(&mut hexcore, node("a.one", "note", json!({})));
    drop(hexcore);
    let mut raw = Raw::open(&harness.db_path());
    let (hash_one, def_hash) = raw.record_row("acme", FIRST_SEQ);
    raw.insert_record(
        "acme",
        FIRST_SEQ + 1,
        "acme:0192a000-0000-7000-8000-000000000099",
        &hash_one,
        "ZZ",
        "a.corrupt",
        None,
        &def_hash,
    )
    .unwrap();
    raw.close();
    let mut reopened = harness.open();

    let error = reopened
        .get(&tenant("acme"), &sid("a.corrupt"))
        .unwrap_err();

    assert_refusal(&error, ErrorCode::StoreError, "corrupt-row", "");
}

#[test]
fn it_should_reopen_the_same_database_repeatedly_without_a_lock_error() {
    let harness = Harness::new();
    let config = Config {
        busy_timeout: Duration::from_millis(50),
        ..harness.config()
    };
    drop(harness.open_acme_with(&config, reference_catalog()));

    for round in 0..REOPEN_ROUNDS {
        let mut hexcore = harness.open_with(&config, reference_catalog());
        append_one(
            &mut hexcore,
            node(&format!("item.n{round}"), "note", json!({})),
        );
    }

    let mut last = harness.open_with(&config, reference_catalog());
    let head_seq = last.chain_head(&tenant("acme")).unwrap().seq;

    assert_eq!(head_seq, DEFINITIONS + REOPEN_ROUNDS);
}
