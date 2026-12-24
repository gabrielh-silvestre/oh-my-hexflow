use hexcore::{Lineage, SemanticId};
use hexlog::decision::{Cited, evidence_sources, is_bound, validate_decision};
use hexlog::fact::{LineDiffers, SourceFile, validate_fact};
use hexlog::review::{validate_author, validate_failed, validate_target};
use hexlog::source::parse_source;
use hexlog::{FACT_NAMESPACE, Reason};

use super::append::{Guard, NodeItem};
use crate::error::{OmhlError, RuleCode};
use crate::graphs::HEXLOG_TERMS;
use crate::ports::sources::ProjectFile;

const DECISION_TYPE: &str = "decision";
const FACT_TYPE: &str = "fact";

/// What an append has to say beyond its result.
#[derive(Debug, Default)]
pub(crate) struct AppendNotes {
    pub(crate) warnings: Vec<ExcerptWarning>,
    pub(crate) explanation: Option<Explanation>,
}

/// The text of a refusal that cannot be fixed, because it names what was read.
#[derive(Debug)]
pub(crate) struct Explanation {
    pub(crate) cause: String,
    pub(crate) next_step: String,
}

/// A fact whose cited line is not where its excerpt starts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ExcerptWarning {
    pub(crate) fact: SemanticId,
    pub(crate) source: String,
    pub(crate) lines: LineDiffers,
}

impl Guard<'_, '_> {
    pub(super) fn check_fact(&mut self, node: &NodeItem<'_>) -> Result<(), OmhlError> {
        let Some(source) = node.field("source") else {
            return Ok(());
        };
        let file = self
            .project_root
            .zip(parse_source(source))
            .and_then(|(root, cited)| {
                ProjectFile::find(root, cited.path).map(|file| (file, cited.path))
            });
        let unreachable = file
            .as_ref()
            .and_then(|(file, path)| file.unreachable_from(path));
        // Filled before the guard, so the content read and the commit recorded are the same.
        let commit = node.field("snapshot");
        let content = match (&file, unreachable) {
            (Some((file, _)), None) => Some(file.content(commit).map_err(|error| {
                self.explain(
                    node.error(RuleCode::ProbeFailed, "body/data/source"),
                    error.message,
                    "check that git can read the repository and append again".to_owned(),
                )
            })?),
            _ => None,
        };
        let state = match &content {
            Some(content) => content
                .text
                .as_deref()
                .map_or(SourceFile::Unreadable, SourceFile::Text),
            None if unreachable.is_some() => SourceFile::Unreachable,
            None => SourceFile::NotAFile,
        };

        match validate_fact(node.data, state) {
            Ok(None) => Ok(()),
            Ok(Some(lines)) => {
                self.notes.warnings.push(ExcerptWarning {
                    fact: node.id.clone(),
                    source: source.to_owned(),
                    lines,
                });
                Ok(())
            }
            Err(refusal) => match (refusal.reason, unreachable, &file) {
                (Reason::FileSourceRequired, Some(tree), _) => {
                    let tree = tree.display();
                    Err(self.explain(
                        node.error(RuleCode::FileSourceRequired, &refusal.pointer),
                        format!(
                            "the source of a file fact is a path relative to the project folder, without `..`, of a file of the same work tree; this file belongs to the work tree {tree}"
                        ),
                        format!(
                            "run omhl with --project-dir {tree} and cite the path relative to it"
                        ),
                    ))
                }
                (Reason::ExcerptNotFound, _, Some((file, _))) => {
                    let error = node.error(RuleCode::ExcerptNotFound, &refusal.pointer);
                    let on_disk = content.as_ref().is_some_and(|content| content.on_disk);
                    Err(self.excerpt_not_found(error, source, file, commit, on_disk))
                }
                _ => Err(node.refused(&refusal)),
            },
        }
    }

    fn excerpt_not_found(
        &mut self,
        error: OmhlError,
        source: &str,
        file: &ProjectFile,
        commit: Option<&str>,
        on_disk: bool,
    ) -> OmhlError {
        let head = commit.unwrap_or("none");
        let path = file.path.display();
        let copy = match on_disk {
            true => "copy the text as the file is on disk",
            false => {
                "commit the file first when the text is only on disk; copy the text as the file is at HEAD"
            }
        };

        self.explain(
            error,
            format!(
                "the excerpt is not in {source}: read {path}, HEAD of the project folder {head}"
            ),
            format!(
                "{copy}, without line numbers; if you read it in a worktree, run omhl with --project-dir on that worktree; when what you saw is no longer in the file, or is an absence, record a measurement without excerpt whose source is the command that shows it, such as `git show <commit>:<path>` or a search"
            ),
        )
    }

    pub(super) fn check_decision(&mut self, node: &NodeItem<'_>) -> Result<(), OmhlError> {
        let current = match node.base {
            Some(_) => self.hexcore.get(self.tenant, node.id)?,
            None => None,
        };
        if !is_bound(current.as_ref().map(|view| &view.data)) {
            return Ok(());
        }
        let mut cited = Vec::new();
        for source in evidence_sources(node.data) {
            cited.push(match source {
                Some(source) => self.cited(source)?,
                None => Cited::Other,
            });
        }

        validate_decision(node.data, &cited).map_err(|refusal| node.refused(&refusal))
    }

    fn cited(&mut self, source: &str) -> Result<Cited, OmhlError> {
        let is_file = self
            .project_root
            .zip(parse_source(source))
            .is_some_and(|(root, cited)| ProjectFile::find(root, cited.path).is_some());
        if is_file {
            return Ok(Cited::File);
        }
        let names_fact = source
            .strip_prefix(FACT_NAMESPACE)
            .is_some_and(|rest| rest.starts_with('.'));
        if !names_fact {
            return Ok(Cited::Other);
        }
        // Anything beside the id would leave the fact unchecked, so it names no fact.
        let exists = match SemanticId::parse(source) {
            Ok(id) => {
                !self.retired.contains(&id)
                    && self
                        .endpoint_of(&id)?
                        .is_some_and(|endpoint| endpoint.type_name == FACT_TYPE)
            }
            Err(_) => false,
        };

        Ok(match exists {
            true => Cited::Other,
            false => Cited::MissingFact,
        })
    }

    pub(super) fn check_review(&mut self, node: &NodeItem<'_>) -> Result<(), OmhlError> {
        if node.base.is_some() {
            return Err(node.error(RuleCode::ReviewImmutable, "base"));
        }
        let Some(raw) = node.field("decision") else {
            return Ok(());
        };
        let id = SemanticId::parse(raw).ok();
        let target = match &id {
            Some(id) => self
                .hexcore
                .get(self.tenant, id)?
                .filter(|view| view.type_name.as_str() == DECISION_TYPE),
            None => None,
        };
        let data = target.as_ref().map(|view| &view.data);
        if let Err(refusal) = validate_target(data, &HEXLOG_TERMS) {
            let error = node.refused(&refusal);
            if refusal.reason != Reason::ReviewTargetWithoutContext {
                return Err(error);
            }
            return Err(self.explain(
                error,
                "the decision has no work_item, so it cannot be reviewed".to_owned(),
                "revise the decision with its work_item first, then record the review".to_owned(),
            ));
        }
        let (Some(id), Some(target)) = (id, target) else {
            return Ok(());
        };
        let revisions = self
            .hexcore
            .lineage_records(self.tenant, &Lineage::Node(id.clone()))?;
        let mut authors: Vec<&str> = revisions
            .iter()
            .map(|revision| revision.author.agent.as_str())
            .collect();
        let author = self.author;
        if self.decisions_in_request.contains(&id) {
            authors.push(&author.agent);
        }
        validate_author(&author.agent, &authors).map_err(|refusal| node.refused(&refusal))?;

        let Err(refusal) = validate_failed(node.data, &target.data) else {
            return Ok(());
        };
        let sources: Vec<&str> = evidence_sources(&target.data)
            .into_iter()
            .flatten()
            .collect();
        Err(self.explain(
            node.refused(&refusal),
            format!(
                "failed lists evidence sources of the decision, empty when supported and at least one when unsupported; its sources are: {}",
                sources.join(" | ")
            ),
            "copy the failing sources from the list, or change the verdict, and append again"
                .to_owned(),
        ))
    }
}
