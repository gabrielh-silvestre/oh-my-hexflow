use std::borrow::Cow;
use std::fmt;

use sqlx::error::{DatabaseError, ErrorKind};

use crate::error::{ErrorCode, HexcoreError};

#[derive(Debug)]
struct FakeDbError {
    code: String,
    message: String,
}

impl fmt::Display for FakeDbError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for FakeDbError {}

impl DatabaseError for FakeDbError {
    fn message(&self) -> &str {
        &self.message
    }

    fn code(&self) -> Option<Cow<'_, str>> {
        Some(Cow::Borrowed(&self.code))
    }

    fn as_error(&self) -> &(dyn std::error::Error + Send + Sync + 'static) {
        self
    }

    fn as_error_mut(&mut self) -> &mut (dyn std::error::Error + Send + Sync + 'static) {
        self
    }

    fn into_error(self: Box<Self>) -> Box<dyn std::error::Error + Send + Sync + 'static> {
        self
    }

    fn kind(&self) -> ErrorKind {
        ErrorKind::Other
    }
}

#[test]
fn it_should_translate_each_unique_violation_per_the_contract_table() {
    struct Row {
        case: &'static str,
        code: &'static str,
        message: &'static str,
        expected: HexcoreError,
    }
    let rows = [
        Row {
            case: "second_root",
            code: "2067",
            message: "UNIQUE constraint failed: records.tenant, records.lineage_kind, records.lineage_key",
            expected: HexcoreError::refused(
                ErrorCode::ForkRejected,
                "fork-rejected",
                "lineage already has a record at this position",
            ),
        },
        Row {
            case: "second_successor",
            code: "2067",
            message: "UNIQUE constraint failed: records.tenant, records.revises",
            expected: HexcoreError::refused(
                ErrorCode::ForkRejected,
                "fork-rejected",
                "lineage already has a record at this position",
            ),
        },
        Row {
            case: "repeated_id",
            code: "2067",
            message: "UNIQUE constraint failed: records.id",
            expected: HexcoreError::refused(ErrorCode::StoreError, "2067", "database error"),
        },
        Row {
            case: "other_constraint",
            code: "1811",
            message: "seq out of order",
            expected: HexcoreError::refused(ErrorCode::StoreError, "1811", "database error"),
        },
    ];

    for row in rows {
        let db_error = sqlx::Error::Database(Box::new(FakeDbError {
            code: row.code.to_owned(),
            message: row.message.to_owned(),
        }));

        let actual = super::translate(&db_error);

        assert_eq!(actual, row.expected, "case {}", row.case);
    }
}
