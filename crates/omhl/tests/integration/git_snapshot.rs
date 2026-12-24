use hexcore::ErrorCode;
use omhl::git_snapshot::SnapshotKind;

#[test]
fn it_should_validate_snapshot_ids_per_the_contract_table() {
    type Outcome = Result<(String, String), (ErrorCode, usize, String, String, String)>;
    struct Row {
        case: &'static str,
        kind: SnapshotKind,
        id: String,
        expected: Outcome,
    }
    let refused: Outcome = Err((
        ErrorCode::InvalidRecord,
        1usize,
        "snapshot-format".to_owned(),
        "invalid snapshot".to_owned(),
        String::new(),
    ));
    let mut rows = vec![
        Row {
            case: "accept_a_lowercase_hex_snapshot_of_40_or_64_characters/64_hex",
            kind: SnapshotKind::GitCommit,
            id: "0123456789abcdef".repeat(4),
            expected: Ok(("git-commit".to_owned(), "0123456789abcdef".repeat(4))),
        },
        Row {
            case: "accept_a_lowercase_hex_snapshot_of_40_or_64_characters/40_hex",
            kind: SnapshotKind::GitCommit,
            id: "c".repeat(40),
            expected: Ok(("git-commit".to_owned(), "c".repeat(40))),
        },
        Row {
            case: "accept_a_lowercase_hex_snapshot_of_40_or_64_characters/tree",
            kind: SnapshotKind::GitTree,
            id: "d".repeat(40),
            expected: Ok(("git-tree".to_owned(), "d".repeat(40))),
        },
    ];
    for kind in [SnapshotKind::GitCommit, SnapshotKind::GitTree] {
        for id in [
            String::new(),
            "a".repeat(7),
            "a".repeat(39),
            "a".repeat(41),
            "a".repeat(63),
            "a".repeat(65),
            "A".repeat(40),
            "A".repeat(64),
            format!("{}g", "a".repeat(39)),
        ] {
            rows.push(Row {
                case: "refuse_a_snapshot_id_that_is_not_40_or_64_lowercase_hex",
                kind,
                id,
                expected: refused.clone(),
            });
        }
    }

    for row in rows {
        let actual: Outcome = row
            .kind
            .snapshot(&row.id)
            .map(|snapshot| (snapshot.kind().to_owned(), snapshot.id().to_owned()))
            .map_err(|error| {
                (
                    error.code,
                    error.details.len(),
                    error.details[0].code.clone(),
                    error.details[0].message.clone(),
                    error.details[0].path.clone(),
                )
            });

        assert_eq!(actual, row.expected, "case {} ({:?})", row.case, row.id);
    }
}
