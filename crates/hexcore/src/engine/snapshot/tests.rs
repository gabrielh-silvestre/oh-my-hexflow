use crate::{ErrorCode, Snapshot, SnapshotKind};

#[test]
fn it_should_validate_snapshot_ids_per_the_contract_table() {
    type Outcome = Result<(SnapshotKind, String), (ErrorCode, usize, String, String)>;
    struct Row {
        case: &'static str,
        kind: SnapshotKind,
        id: String,
        expected: Outcome,
    }
    let refused = Err((
        ErrorCode::InvalidRecord,
        1usize,
        "snapshot-format".to_owned(),
        String::new(),
    ));
    let mut rows = vec![
        Row {
            case: "accept_a_lowercase_hex_snapshot_of_40_or_64_characters/64_hex",
            kind: SnapshotKind::GitCommit,
            id: "0123456789abcdef".repeat(4),
            expected: Ok((SnapshotKind::GitCommit, "0123456789abcdef".repeat(4))),
        },
        Row {
            case: "accept_a_lowercase_hex_snapshot_of_40_or_64_characters/40_hex",
            kind: SnapshotKind::GitCommit,
            id: "c".repeat(40),
            expected: Ok((SnapshotKind::GitCommit, "c".repeat(40))),
        },
    ];
    for id in [
        "a".repeat(7),
        "a".repeat(39),
        "a".repeat(41),
        "A".repeat(40),
        format!("{}g", "a".repeat(39)),
        "A".repeat(64),
    ] {
        rows.push(Row {
            case: "reject_a_snapshot_with_7_39_or_41_characters_uppercase_or_non_hex",
            kind: SnapshotKind::GitCommit,
            id,
            expected: refused.clone(),
        });
    }
    for id in [String::new(), "a".repeat(63), "a".repeat(65)] {
        rows.push(Row {
            case: "refuse_a_snapshot_id_that_is_not_40_or_64_lowercase_hex",
            kind: SnapshotKind::GitCommit,
            id,
            expected: refused.clone(),
        });
    }
    for id in [
        "a".repeat(7),
        "a".repeat(39),
        "a".repeat(41),
        "A".repeat(40),
        format!("{}g", "a".repeat(39)),
        "A".repeat(64),
        String::new(),
        "a".repeat(63),
        "a".repeat(65),
    ] {
        rows.push(Row {
            case: "refuse_a_snapshot_id_that_is_not_40_or_64_lowercase_hex",
            kind: SnapshotKind::GitTree,
            id,
            expected: refused.clone(),
        });
    }

    for row in rows {
        let actual: Outcome = Snapshot::new(row.kind, &row.id)
            .map(|snapshot| (snapshot.kind(), snapshot.id().to_owned()))
            .map_err(|error| {
                (
                    error.code,
                    error.details.len(),
                    error.details[0].code.clone(),
                    error.details[0].path.clone(),
                )
            });

        assert_eq!(actual, row.expected, "case {} ({:?})", row.case, row.id);
    }
}
