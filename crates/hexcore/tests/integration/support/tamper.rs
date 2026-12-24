use std::path::Path;

use futures_executor::block_on;
use sqlx::sqlite::{SqliteConnectOptions, SqliteConnection};
use sqlx::{AssertSqlSafe, Connection, Row};

/// Conexão crua ao arquivo do banco, sem triggers, sem chaves estrangeiras e sem restrições
/// de domínio, para adulterar o que o store grava. Uso só em teste.
pub struct Tamper {
    conn: SqliteConnection,
}

impl Tamper {
    /// Não cria o arquivo: o store já o criou.
    pub fn open(path: &Path) -> Tamper {
        let options = SqliteConnectOptions::new()
            .filename(path)
            .foreign_keys(false)
            .pragma("ignore_check_constraints", "ON");
        let mut conn =
            block_on(SqliteConnection::connect_with(&options)).expect("tamper connection opens");
        drop_triggers(&mut conn);
        Tamper { conn }
    }

    /// Roda `sql` com `binds` ligados como texto e devolve as linhas alteradas.
    /// Texto ligado a coluna `INTEGER` de tabela `STRICT` é coagido pelo SQLite.
    pub fn execute(&mut self, sql: &str, binds: &[&str]) -> u64 {
        let mut query = sqlx::query(AssertSqlSafe(sql));
        for bind in binds {
            query = query.bind(*bind);
        }
        block_on(query.execute(&mut self.conn))
            .expect("tamper statement runs")
            .rows_affected()
    }

    /// Primeira coluna de cada linha; o `sql` faz `CAST(.. AS TEXT)` do que não for texto.
    pub fn read_text(&mut self, sql: &str, binds: &[&str]) -> Vec<String> {
        let mut query = sqlx::query(AssertSqlSafe(sql));
        for bind in binds {
            query = query.bind(*bind);
        }
        block_on(query.fetch_all(&mut self.conn))
            .expect("tamper query runs")
            .iter()
            .map(|row| row.try_get::<String, _>(0).expect("first column is text"))
            .collect()
    }

    pub fn read_body(&mut self, tenant: &str, seq: u64) -> String {
        let seq = seq.to_string();
        self.read_text(
            "SELECT CAST(body AS TEXT) FROM records WHERE tenant = ? AND seq = ?",
            &[tenant, &seq],
        )
        .into_iter()
        .next()
        .expect("record exists")
    }
}

fn drop_triggers(conn: &mut SqliteConnection) {
    let names = block_on(
        sqlx::query_scalar::<_, String>("SELECT name FROM sqlite_master WHERE type = 'trigger'")
            .fetch_all(&mut *conn),
    )
    .expect("triggers are listed");
    for name in names {
        let drop = format!("DROP TRIGGER {name}");
        block_on(sqlx::raw_sql(AssertSqlSafe(drop)).execute(&mut *conn))
            .expect("the trigger is dropped");
    }
}

/// Conexão crua somente leitura ao arquivo do banco. Ao contrário do `Tamper`, não remove os
/// triggers: serve para conferir o esquema que o store deixou. Uso só em teste.
pub struct Inspect {
    conn: SqliteConnection,
}

impl Inspect {
    /// Não cria o arquivo: o store já o criou.
    pub fn open(path: &Path) -> Inspect {
        let options = SqliteConnectOptions::new().filename(path).read_only(true);
        let conn =
            block_on(SqliteConnection::connect_with(&options)).expect("inspect connection opens");
        Inspect { conn }
    }

    /// Primeira coluna de cada linha; o `sql` faz `CAST(.. AS TEXT)` do que não for texto.
    pub fn read_text(&mut self, sql: &str, binds: &[&str]) -> Vec<String> {
        let mut query = sqlx::query(AssertSqlSafe(sql));
        for bind in binds {
            query = query.bind(*bind);
        }
        block_on(query.fetch_all(&mut self.conn))
            .expect("inspect query runs")
            .iter()
            .map(|row| row.try_get::<String, _>(0).expect("first column is text"))
            .collect()
    }
}

const INSERT_RECORD: &str = "INSERT INTO records \
    (tenant, seq, id, prev_hash, hash, body, at, type, lineage_kind, lineage_key, retired, revises, def_hash) \
    VALUES (?, ?, ?, ?, ?, '{}', '2026-11-07T12:00:00.000Z', 'note', 'node', ?, 0, ?, ?)";

pub struct InsertRow<'a> {
    pub type_name: &'a str,
    pub lineage_kind: &'a str,
    pub lineage_key: &'a str,
    pub retired: i64,
    pub revises: Option<&'a str>,
    pub def_hash: &'a str,
}

/// Conexão crua de leitura e escrita que mantém triggers e chaves estrangeiras intactos.
pub struct Raw {
    conn: SqliteConnection,
}

impl Raw {
    pub fn open(path: &Path) -> Raw {
        let options = SqliteConnectOptions::new()
            .filename(path)
            .foreign_keys(true);
        Raw {
            conn: block_on(SqliteConnection::connect_with(&options)).expect("raw connection opens"),
        }
    }

    pub fn create(path: &Path) -> Raw {
        let options = SqliteConnectOptions::new()
            .filename(path)
            .create_if_missing(true);
        Raw {
            conn: block_on(SqliteConnection::connect_with(&options))
                .expect("raw connection creates"),
        }
    }

    pub fn close(self) {
        block_on(self.conn.close()).expect("raw connection closes");
    }

    pub fn run(&mut self, sql: &'static str) -> Result<(), sqlx::Error> {
        block_on(sqlx::raw_sql(sql).execute(&mut self.conn)).map(|_| ())
    }

    pub fn journal_mode(&mut self) -> String {
        block_on(sqlx::query_scalar::<_, String>("PRAGMA journal_mode").fetch_one(&mut self.conn))
            .expect("journal_mode reads")
    }

    /// Insere, depois do último record do tenant, uma linha com o `def_hash` dado, mantendo os
    /// triggers. `lineage_key` é o id do node, ou `tipo|from|to` da relation.
    pub fn append_row(&mut self, tenant: &str, row: &InsertRow<'_>) -> Result<(), sqlx::Error> {
        let head = block_on(
            sqlx::query("SELECT seq, hash FROM records WHERE tenant = ? ORDER BY seq DESC LIMIT 1")
                .bind(tenant)
                .fetch_one(&mut self.conn),
        )?;
        let seq = head.try_get::<i64, _>(0)? + 1;
        block_on(
            sqlx::query(
                "INSERT INTO records (tenant, seq, id, prev_hash, hash, body, at, type, \
                 lineage_kind, lineage_key, retired, revises, def_hash) \
                 VALUES (?, ?, ?, ?, ?, '{}', '2026-11-07T12:00:00.000Z', ?, ?, ?, ?, ?, ?)",
            )
            .bind(tenant)
            .bind(seq)
            .bind(format!(
                "{tenant}:0192a000-0000-7000-8000-{:012x}",
                0xf000 + seq
            ))
            .bind(head.try_get::<String, _>(1)?)
            .bind(format!("{seq:064x}"))
            .bind(row.type_name)
            .bind(row.lineage_kind)
            .bind(row.lineage_key)
            .bind(row.retired)
            .bind(row.revises)
            .bind(row.def_hash)
            .execute(&mut self.conn),
        )
        .map(|_| ())
    }

    /// Nomes dos triggers do banco, em ordem.
    pub fn trigger_names(&mut self) -> Vec<String> {
        block_on(
            sqlx::query_scalar::<_, String>(
                "SELECT name FROM sqlite_master WHERE type = 'trigger' ORDER BY name",
            )
            .fetch_all(&mut self.conn),
        )
        .expect("triggers are listed")
    }

    pub fn record_row(&mut self, tenant: &str, seq: i64) -> (String, String) {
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
    pub fn insert_record(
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
