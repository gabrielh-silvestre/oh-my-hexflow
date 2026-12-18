use std::collections::HashSet;
use std::ffi::OsString;
use std::path::PathBuf;

use hexlog::{
    AppendOutcome, AppendRequest, Author, Catalog, ChainHead, ChainReport, Clock, Config, Deps,
    FieldName, Hash, Hexlog, IdGenerator, Lineage, ListFilter, NodeView, Page, PageRequest,
    RelationQuery, RelationTypeName, RelationView, RevisionView, Scalar, ScannedRecord, SemanticId,
    SessionLabel, Snapshot, TenantId, TenantInfo, TypeName,
};
use serde_json::Value;

use crate::close_adjustments::{
    CloseAdjustmentError, CloseAdjustmentRefusal, ClosingTransposition,
    plan_delivered_close_transpositions,
};
use crate::delivery_gate::{
    AbandonDescendant, Abandonment, CloseRefusal, FailedDelivery, Forcing, GATE_NAME,
    GateSnapshots, PullRequestRecord, abandonment_request, anchor_questions, close_verdict,
    closing_request, delivery_gate_questions, delivery_verdict, failed_delivery_request,
    project_checks_filter, required_checks, requirement_questions, spec_digests,
};
use crate::error::{OmhlError, RuleCode};
use crate::gate::{
    self, GateQuestion, GateReport, GateSource, HexlogSource, QuestionReport, read_consistent,
};
use crate::graphs::WORK_ITEM_TYPES;
use crate::mechanical::plan::CheckNode;
use crate::native::{CI_GREEN_ID, NativeBase};
use crate::ports::meter;
use crate::probe::{SnapshotProbe, TreeSource};
use crate::projection::ProjectionState;
use crate::workflow::config::{NativeConfig, RequireAtom};
use crate::workflow::division::Nesting;
use crate::workflow::nesting::{OwnerAnswerFacts, OwnerRelease};
use crate::workflow::retro::FailedQuestion;
use crate::{graphs, guard};

static NATIVE: NativeBase = NativeBase;

const PROJECTED_NODE_TYPES: [&str; 7] = [
    "work-item",
    "pull-request",
    "premise",
    "decision",
    "gap",
    "divergence",
    "attestation",
];
const PROJECTED_RELATIONS: [&str; 3] = ["supports", "contradicts", "answers"];

/// Reservado: uma sessão real com este valor sumiria do `report sessions`.
pub const OUTSIDE_CLAUDE_CODE: &str = "outside-claude-code";

/// Resolva só ao gravar: um valor inválido de `CLAUDE_CODE_SESSION_ID` não pode derrubar uma leitura.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SessionSource {
    Absent,
    Raw(OsString),
}

impl From<Option<OsString>> for SessionSource {
    fn from(value: Option<OsString>) -> Self {
        value.map_or(SessionSource::Absent, SessionSource::Raw)
    }
}

impl SessionSource {
    /// O erro nunca carrega o valor: ele vem do ambiente e não é um campo do pedido.
    fn resolve(&self) -> Result<SessionLabel, OmhlError> {
        let invalid = || OmhlError::rule(RuleCode::InvalidSessionId, "");
        let text = match self {
            SessionSource::Absent => OUTSIDE_CLAUDE_CODE,
            SessionSource::Raw(raw) => match raw.to_str() {
                Some(text) if text != OUTSIDE_CLAUDE_CODE => text,
                _ => return Err(invalid()),
            },
        };

        SessionLabel::parse(text).map_err(|_| invalid())
    }
}

#[derive(Clone, Copy)]
pub struct OmhlDeps<'d> {
    pub clock: &'d dyn Clock,
    pub ids: &'d dyn IdGenerator,
    pub probe: &'d dyn SnapshotProbe,
    pub session: &'d SessionSource,
}

/// O que o tipo do work item exige, lido uma vez pelo Engine sob a cabeça `head`.
#[derive(Debug, Clone, PartialEq)]
pub struct WorkRequirements {
    pub head: Option<ChainHead>,
    pub atoms: Vec<(RequireAtom, bool)>,
    /// Declaração nativa do `HEAD`, lida antes de o gate abrir a leitura consistente.
    pub evaluated: NativeConfig,
    pub amendment_notices: Vec<GateQuestion>,
    pub nesting_blocks: Vec<GateQuestion>,
}

impl WorkRequirements {
    pub fn none() -> WorkRequirements {
        WorkRequirements {
            head: None,
            atoms: Vec::new(),
            evaluated: NativeConfig::default(),
            amendment_notices: Vec::new(),
            nesting_blocks: Vec::new(),
        }
    }
}

/// Work item fechado: o que foi gravado e o gate avaliado no fechamento.
pub struct ClosedWorkItem {
    pub outcome: AppendOutcome,
    pub report: GateReport,
    pub forcing: Option<Forcing>,
}

pub struct Closing<'a> {
    pub author: &'a Author,
    pub note: Option<&'a str>,
}

/// A recusa do gate nada grava.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CloseError {
    Omhl(OmhlError),
    Refused(CloseRefusal),
    Adjustment(CloseAdjustmentRefusal),
    /// O id do nó do PR já existe.
    RecordExists(SemanticId),
}

impl From<OmhlError> for CloseError {
    fn from(error: OmhlError) -> CloseError {
        CloseError::Omhl(error)
    }
}

/// A run reports the store time of every instance it opened, whatever path dropped it.
impl Drop for Omhl<'_> {
    fn drop(&mut self) {
        let timings = self.hexlog.timings();
        meter::store(timings.lock_wait, timings.commit);
    }
}

pub struct Omhl<'d> {
    hexlog: Hexlog<'d>,
    probe: &'d dyn SnapshotProbe,
    session: &'d SessionSource,
    page_size: u32,
    project_root: Option<PathBuf>,
}

impl<'d> Omhl<'d> {
    pub fn open(config: &Config, deps: OmhlDeps<'d>) -> Result<Omhl<'d>, OmhlError> {
        let hexlog_deps = Deps {
            clock: deps.clock,
            ids: deps.ids,
            catalog: graphs::catalog()?,
            native: &NATIVE,
        };

        Ok(Omhl {
            hexlog: Hexlog::open(config, hexlog_deps)?,
            probe: deps.probe,
            session: deps.session,
            page_size: config.limits.page_default,
            project_root: None,
        })
    }

    pub(crate) fn set_project_root(&mut self, root: impl Into<PathBuf>) {
        self.project_root = Some(root.into());
    }

    pub fn ensure_tenant(&mut self, tenant: &TenantId) -> Result<TenantInfo, OmhlError> {
        Ok(self.hexlog.ensure_tenant(tenant)?)
    }

    pub fn catalog(&self) -> &Catalog {
        self.hexlog.catalog()
    }

    pub fn append(&mut self, req: &AppendRequest) -> Result<AppendOutcome, OmhlError> {
        self.append_checked(req, guard::WriteOrigin::Default)
    }

    /// Passa pela recusa de afrouxar ou aposentar um check; as demais regras da guarda valem.
    pub fn append_owner_override(
        &mut self,
        req: &AppendRequest,
    ) -> Result<AppendOutcome, OmhlError> {
        self.append_checked(req, guard::WriteOrigin::OwnerOverride)
    }

    /// Escrita do merge: só ela troca o resultado do atestado do CI; as demais regras da guarda valem.
    pub fn append_merge_ci(&mut self, req: &AppendRequest) -> Result<AppendOutcome, OmhlError> {
        self.append_checked(req, guard::WriteOrigin::MergeCi)
    }

    fn append_checked(
        &mut self,
        req: &AppendRequest,
        origin: guard::WriteOrigin,
    ) -> Result<AppendOutcome, OmhlError> {
        let session = self.session.resolve()?;
        guard::check_append(&mut self.hexlog, self.probe, req, origin)?;

        Ok(self.hexlog.append_with_session(req, &session)?)
    }

    /// Segundo ponto de escrita: as recusas de encerramento já foram decididas antes daqui.
    fn append_closing(
        &mut self,
        request: &AppendRequest,
        session: &SessionLabel,
    ) -> Result<AppendOutcome, OmhlError> {
        Ok(self.hexlog.append_with_session(request, session)?)
    }

    pub fn get(
        &mut self,
        tenant: &TenantId,
        id: &SemanticId,
    ) -> Result<Option<NodeView>, OmhlError> {
        Ok(self.hexlog.get(tenant, id)?)
    }

    pub fn scan_records(
        &mut self,
        tenant: &TenantId,
        visit: impl FnMut(ScannedRecord),
    ) -> Result<(), OmhlError> {
        Ok(self.hexlog.scan_records(tenant, visit)?)
    }

    pub fn lineage_records(
        &mut self,
        tenant: &TenantId,
        lineage: &Lineage,
    ) -> Result<Vec<RevisionView>, OmhlError> {
        Ok(self.hexlog.lineage_records(tenant, lineage)?)
    }

    pub fn is_loader_guideline(
        &mut self,
        tenant: &TenantId,
        id: &SemanticId,
        data: &serde_json::Value,
    ) -> Result<bool, OmhlError> {
        crate::loader_guideline::is_loader_guideline(&mut self.hexlog, tenant, id, data)
    }

    pub fn list(
        &mut self,
        tenant: &TenantId,
        filter: &ListFilter,
        page: &PageRequest,
    ) -> Result<Page<NodeView>, OmhlError> {
        guard::check_where_eq(filter, "/filter")?;

        Ok(self.hexlog.list(tenant, filter, page)?)
    }

    pub fn relations(
        &mut self,
        tenant: &TenantId,
        query: &RelationQuery,
    ) -> Result<Vec<RelationView>, OmhlError> {
        Ok(self.hexlog.relations(tenant, query)?)
    }

    pub fn nesting(&mut self, tenant: &TenantId) -> Result<Nesting, OmhlError> {
        let mut source = HexlogSource::new(&mut self.hexlog, self.page_size);
        let filter = ListFilter {
            type_name: Some(TypeName::parse("work-item")?),
            id_prefix: None,
            snapshot: None,
            where_eq: Vec::new(),
        };
        let (head, nodes) =
            read_consistent(&mut source, tenant, |source| source.nodes(tenant, &filter))?;

        Ok(Nesting::from_nodes(head, nodes))
    }

    pub fn chain_head(&mut self, tenant: &TenantId) -> Result<ChainHead, OmhlError> {
        Ok(self.hexlog.chain_head(tenant)?)
    }

    pub fn verify_chain(
        &mut self,
        tenant: &TenantId,
        expected_chain_head: Option<&Hash>,
    ) -> Result<ChainReport, OmhlError> {
        Ok(self.hexlog.verify_chain(tenant, expected_chain_head)?)
    }

    pub fn evaluate(
        &mut self,
        tenant: &TenantId,
        gate: &str,
        questions: &[GateQuestion],
    ) -> Result<GateReport, OmhlError> {
        guard::check_question_filters(questions)?;
        let mut source = HexlogSource::new(&mut self.hexlog, self.page_size);
        let (head, reports) = read_consistent(&mut source, tenant, |source| {
            gate::evaluate(source, tenant, questions)
        })?;

        Ok(GateReport::assemble(gate, head, reports))
    }

    #[allow(clippy::too_many_arguments)]
    pub fn evaluate_delivery_gate(
        &mut self,
        tenant: &TenantId,
        work_item: &SemanticId,
        snapshots: &GateSnapshots,
        enabled: &NativeConfig,
        requirements: &WorkRequirements,
        review_required: bool,
        ci_attest_pending: bool,
    ) -> Result<GateReport, OmhlError> {
        self.find_work_item(tenant, work_item)?;
        let report = self.gate_report(
            tenant,
            work_item,
            snapshots,
            enabled,
            requirements,
            review_required,
        )?;
        if !ci_attest_pending {
            return Ok(report);
        }
        // O `omhl merge` só grava a attestation do CI depois do gate: a decisão pendente responde por ela.
        let questions = report
            .questions
            .into_iter()
            .map(|question| match question.label == CI_GREEN_ID {
                true => QuestionReport {
                    passed: true,
                    matched: 1,
                    failing: Vec::new(),
                    next_step: None,
                    ..question
                },
                false => question,
            })
            .collect();

        Ok(GateReport::assemble(
            &report.gate,
            report.chain_head,
            questions,
        ))
    }

    pub fn read_projection_state(
        &mut self,
        tenant: &TenantId,
    ) -> Result<ProjectionState, OmhlError> {
        let mut source = HexlogSource::new(&mut self.hexlog, self.page_size);
        let (_, state) = read_consistent(&mut source, tenant, |source| {
            let mut nodes = Vec::new();
            for type_name in PROJECTED_NODE_TYPES {
                let filter = ListFilter {
                    type_name: Some(TypeName::parse(type_name)?),
                    id_prefix: None,
                    snapshot: None,
                    where_eq: Vec::new(),
                };
                nodes.extend(source.nodes(tenant, &filter)?);
            }
            let mut relations = Vec::new();
            for name in PROJECTED_RELATIONS {
                relations.extend(source.relations(tenant, &RelationTypeName::parse(name)?)?);
            }

            Ok(ProjectionState { nodes, relations })
        })?;

        Ok(state)
    }

    pub fn check_nodes(&mut self, tenant: &TenantId) -> Result<Vec<CheckNode>, OmhlError> {
        let mut source = HexlogSource::new(&mut self.hexlog, self.page_size);
        let views = source.nodes(tenant, &project_checks_filter())?;

        Ok(views
            .into_iter()
            .map(|view| CheckNode {
                id: view.id,
                data: view.data,
                shadowed: view.shadowed,
            })
            .collect())
    }

    pub fn check_after_relations(
        &mut self,
        tenant: &TenantId,
    ) -> Result<Vec<(SemanticId, SemanticId)>, OmhlError> {
        let mut source = HexlogSource::new(&mut self.hexlog, self.page_size);
        let relations =
            source.relations(tenant, &RelationTypeName::parse(graphs::AFTER_RELATION)?)?;

        Ok(relations
            .into_iter()
            .map(|relation| (relation.from, relation.to))
            .collect())
    }

    fn gate_report(
        &mut self,
        tenant: &TenantId,
        work_item: &SemanticId,
        snapshots: &GateSnapshots,
        enabled: &NativeConfig,
        requirements: &WorkRequirements,
        review_required: bool,
    ) -> Result<GateReport, OmhlError> {
        let evaluated = &requirements.evaluated;
        let mut source = HexlogSource::new(&mut self.hexlog, self.page_size);
        let (head, reports) = read_consistent(&mut source, tenant, |source| {
            let checks = source.nodes(tenant, &project_checks_filter())?;
            let required = required_checks(
                NATIVE.checks(),
                enabled,
                evaluated,
                &checks,
                review_required,
            );
            let digests = spec_digests(&checks);
            let mut questions = delivery_gate_questions(&required, work_item, snapshots, &digests);
            questions.extend(anchor_questions(work_item));
            questions.extend(requirement_questions(&requirements.atoms));
            questions.extend(requirements.amendment_notices.iter().cloned());
            questions.extend(requirements.nesting_blocks.iter().cloned());

            gate::evaluate(source, tenant, &questions)
        })?;
        // As premissas lidas pelo Engine têm de ser da mesma cabeça que o gate leu.
        if requirements.head.as_ref().is_some_and(|read| *read != head) {
            return Err(OmhlError::rule(RuleCode::GateInconsistent, ""));
        }

        Ok(GateReport::assemble(GATE_NAME, head, reports))
    }

    /// Checa a transição antes do tipo: um item fechado pode já não ter tipo válido na tabela.
    pub fn ensure_open(
        &mut self,
        tenant: &TenantId,
        work_item: &SemanticId,
    ) -> Result<NodeView, OmhlError> {
        let current = self.find_work_item(tenant, work_item)?;
        if current.data["status"] == "closed" {
            return Err(OmhlError::rule(RuleCode::InvalidTransition, "/work_item"));
        }

        Ok(current)
    }

    /// Os snapshots têm de ser o `HEAD` e a árvore dele, de uma árvore limpa, conferidos na sonda antes do gate.
    #[allow(clippy::too_many_arguments)]
    pub fn close_work_item(
        &mut self,
        tenant: &TenantId,
        work_item: &SemanticId,
        snapshots: &GateSnapshots,
        enabled: &NativeConfig,
        requirements: &WorkRequirements,
        review_required: bool,
        closing: &Closing<'_>,
    ) -> Result<ClosedWorkItem, CloseError> {
        let project_root = self.project_root.clone();
        let reachable = crate::close_adjustments::lazy_commit_reachable_from_head(
            project_root.as_deref(),
            snapshots.head_commit.id(),
        );
        self.close_work_item_checked(
            tenant,
            work_item,
            snapshots,
            enabled,
            requirements,
            review_required,
            closing,
            &reachable,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn close_work_item_checked(
        &mut self,
        tenant: &TenantId,
        work_item: &SemanticId,
        snapshots: &GateSnapshots,
        enabled: &NativeConfig,
        requirements: &WorkRequirements,
        review_required: bool,
        closing: &Closing<'_>,
        commit_reachable: &impl Fn(&str) -> Result<bool, OmhlError>,
    ) -> Result<ClosedWorkItem, CloseError> {
        self.close_work_item_with_checked(
            tenant,
            work_item,
            snapshots,
            enabled,
            requirements,
            review_required,
            closing,
            None,
            commit_reachable,
        )
    }

    /// O mesmo fechamento, com o nó do PR do `omhl merge` na mesma gravação.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn close_work_item_with_checked(
        &mut self,
        tenant: &TenantId,
        work_item: &SemanticId,
        snapshots: &GateSnapshots,
        enabled: &NativeConfig,
        requirements: &WorkRequirements,
        review_required: bool,
        closing: &Closing<'_>,
        pull_request: Option<&PullRequestRecord>,
        commit_reachable: &impl Fn(&str) -> Result<bool, OmhlError>,
    ) -> Result<ClosedWorkItem, CloseError> {
        let session = self.session.resolve()?;
        let (current, report, transpositions) = self.evaluate_delivered_closing(
            tenant,
            work_item,
            snapshots,
            enabled,
            requirements,
            review_required,
            commit_reachable,
        )?;
        if let Some(record) = pull_request {
            // Lido sob a mesma cabeça que o gate leu: a gravação direta nunca sobrescreve um nó.
            let exists = self.get(tenant, &record.id)?.is_some();
            if self.chain_head(tenant)? != report.chain_head {
                return Err(OmhlError::rule(RuleCode::GateInconsistent, "").into());
            }
            if exists {
                return Err(CloseError::RecordExists(record.id.clone()));
            }
        }
        // A recusa é decidida antes de gravar: quem recusa não deixa nenhum registro.
        let forcing = close_verdict(&report, closing.note).map_err(CloseError::Refused)?;
        let request = closing_request(
            tenant,
            closing.author,
            current,
            &report,
            &snapshots.head_commit,
            forcing.as_ref(),
            &transpositions,
            pull_request,
        );
        let outcome = self.append_closing(&request, &session)?;

        Ok(ClosedWorkItem {
            outcome,
            report,
            forcing,
        })
    }

    /// Fecha o item já mergeado cujo commit ainda reprova uma pergunta `refuse`; devolve as reprovadas.
    #[allow(clippy::too_many_arguments)]
    pub fn close_with_failed_delivery(
        &mut self,
        tenant: &TenantId,
        work_item: &SemanticId,
        snapshots: &GateSnapshots,
        enabled: &NativeConfig,
        requirements: &WorkRequirements,
        review_required: bool,
        delivery: &FailedDelivery<'_>,
    ) -> Result<(ClosedWorkItem, Vec<FailedQuestion>), CloseError> {
        let project_root = self.project_root.clone();
        let reachable = crate::close_adjustments::lazy_commit_reachable_from_head(
            project_root.as_deref(),
            snapshots.head_commit.id(),
        );
        self.close_with_failed_delivery_checked(
            tenant,
            work_item,
            snapshots,
            enabled,
            requirements,
            review_required,
            delivery,
            &reachable,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn close_with_failed_delivery_checked(
        &mut self,
        tenant: &TenantId,
        work_item: &SemanticId,
        snapshots: &GateSnapshots,
        enabled: &NativeConfig,
        requirements: &WorkRequirements,
        review_required: bool,
        delivery: &FailedDelivery<'_>,
        commit_reachable: &impl Fn(&str) -> Result<bool, OmhlError>,
    ) -> Result<(ClosedWorkItem, Vec<FailedQuestion>), CloseError> {
        let session = self.session.resolve()?;
        let (current, report, transpositions) = self.evaluate_delivered_closing(
            tenant,
            work_item,
            snapshots,
            enabled,
            requirements,
            review_required,
            commit_reachable,
        )?;
        let failed = delivery_verdict(&report).map_err(CloseError::Refused)?;
        let request = failed_delivery_request(
            tenant,
            current,
            &report,
            &snapshots.head_commit,
            &failed,
            delivery,
            &transpositions,
        );
        let outcome = self.append_closing(&request, &session)?;
        let closed = ClosedWorkItem {
            outcome,
            report,
            forcing: None,
        };

        Ok((closed, failed))
    }

    #[allow(clippy::too_many_arguments)]
    fn evaluate_delivered_closing(
        &mut self,
        tenant: &TenantId,
        work_item: &SemanticId,
        snapshots: &GateSnapshots,
        enabled: &NativeConfig,
        requirements: &WorkRequirements,
        review_required: bool,
        commit_reachable: &impl Fn(&str) -> Result<bool, OmhlError>,
    ) -> Result<(NodeView, GateReport, Vec<ClosingTransposition>), CloseError> {
        let current = self.ensure_open(tenant, work_item)?;
        let head_commit = guard::probe_refusal(&self.probe.probe(), &snapshots.head_commit);
        let head_tree = guard::probe_refusal(
            &self.probe.probe_tree(TreeSource::Head),
            &snapshots.head_tree,
        );
        if let Some(code) = head_commit.or(head_tree) {
            return Err(OmhlError::rule(code, "/snapshot").into());
        }
        let transpositions =
            plan_delivered_close_transpositions(self, tenant, work_item, commit_reachable)
                .map_err(|error| match error {
                    CloseAdjustmentError::Refusal(refusal) => CloseError::Adjustment(refusal),
                    CloseAdjustmentError::Omhl(error) => CloseError::Omhl(error),
                })?;
        let report = self.gate_report(
            tenant,
            work_item,
            snapshots,
            enabled,
            requirements,
            review_required,
        )?;

        Ok((current, report, transpositions))
    }

    /// Não avalia o gate: o `snapshot` é o `HEAD` lido pela sonda, sem conferir a árvore.
    #[allow(clippy::too_many_arguments)]
    pub fn abandon_work_item(
        &mut self,
        tenant: &TenantId,
        current: NodeView,
        descendants: Vec<AbandonDescendant>,
        chain_head_seq: u64,
        author: &Author,
        snapshot: &Snapshot,
        abandonment: &Abandonment<'_>,
    ) -> Result<AppendOutcome, OmhlError> {
        let session = self.session.resolve()?;
        let request = abandonment_request(
            tenant,
            author,
            current,
            descendants,
            chain_head_seq,
            snapshot,
            abandonment,
        );

        self.append_closing(&request, &session)
    }

    pub fn find_work_item(
        &mut self,
        tenant: &TenantId,
        work_item: &SemanticId,
    ) -> Result<NodeView, OmhlError> {
        match self.hexlog.get(tenant, work_item)? {
            Some(view) if WORK_ITEM_TYPES.contains(&view.type_name.as_str()) => Ok(view),
            _ => Err(OmhlError::rule(RuleCode::WorkItemNotFound, "/work_item")),
        }
    }

    pub fn owner_answer_facts(
        &mut self,
        tenant: &TenantId,
        work_item: &SemanticId,
    ) -> Result<OwnerAnswerFacts, OmhlError> {
        self.find_work_item(tenant, work_item)?;
        let work_item_eq = vec![(
            FieldName::parse("work_item")?,
            Scalar::Str(work_item.as_str().to_owned()),
        )];
        let answer_filter = ListFilter {
            type_name: Some(TypeName::parse("interview-answer")?),
            id_prefix: None,
            snapshot: None,
            where_eq: work_item_eq.clone(),
        };
        let release_filter = ListFilter {
            type_name: Some(TypeName::parse("answer-release")?),
            id_prefix: None,
            snapshot: None,
            where_eq: work_item_eq,
        };
        let mut source = HexlogSource::new(&mut self.hexlog, self.page_size);
        let (_, facts) = read_consistent(&mut source, tenant, |source| {
            let answers = source.nodes(tenant, &answer_filter)?;
            let mut pairs = HashSet::new();
            for view in &answers {
                if let (Some(question), Some(answer)) = (
                    view.data
                        .pointer("/confirmed_by/question")
                        .and_then(Value::as_str),
                    view.data
                        .pointer("/confirmed_by/answer")
                        .and_then(Value::as_str),
                ) {
                    pairs.insert((question.to_owned(), answer.to_owned()));
                }
            }
            let releases = source.nodes(tenant, &release_filter)?;
            let release = releases
                .into_iter()
                .max_by_key(|view| view.seq)
                .and_then(|view| parse_owner_release(&view));

            Ok(OwnerAnswerFacts {
                count: pairs.len(),
                release,
            })
        })?;

        Ok(facts)
    }
}

fn parse_owner_release(view: &NodeView) -> Option<OwnerRelease> {
    Some(OwnerRelease {
        id: view.id.as_str().to_owned(),
        by: view
            .data
            .pointer("/confirmed_by/by")
            .and_then(Value::as_str)?
            .to_owned(),
        phrase: view
            .data
            .pointer("/confirmed_by/answer")
            .and_then(Value::as_str)?
            .to_owned(),
        reason: view.data.get("reason").and_then(Value::as_str)?.to_owned(),
        answers: u32::try_from(view.data.get("answers").and_then(Value::as_u64)?).ok()?,
        min_owner_answers: u32::try_from(
            view.data.get("min_owner_answers").and_then(Value::as_u64)?,
        )
        .ok()?,
        ambiguity: u32::try_from(view.data.get("ambiguity").and_then(Value::as_u64)?).ok()?,
        ambiguity_limit: u32::try_from(view.data.get("ambiguity_limit").and_then(Value::as_u64)?)
            .ok()?,
    })
}
