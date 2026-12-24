//! In-process delivery and merge test helpers (`App` + `GitProbe` + `GhMock` + `MergeCase`), avoiding external binary spawns.

use std::path::Path;
use std::sync::mpsc;
use std::time::Duration;

use ::omhl::app::App;
use ::omhl::app::action::{Action, Caller};
use ::omhl::app::retry::RetryPolicy;
use ::omhl::facade::OmhlDeps;
use ::omhl::ports::blob::BlobStore;
use ::omhl::ports::git::GitProbe;
use ::omhl::ports::ids::V7Ids;
use ::omhl::ports::process::ProcessRunner;
use ::omhl::provider::Strategy;
use ::omhl::runner::{CommandRunner, RunSpec};
use hexcore::{AppendItem, AppendRequest, Author, Config, Deps, Hexcore, SemanticId};
use serde_json::{Value, json};
use tempfile::TempDir;

use super::forge::forge;
use super::gh_mock::GhMock;
use super::git::git_ok;
pub use super::merge::{ORIGIN, W1, W1_BRANCH};
use super::omhl::{acme, node_item};
use super::project::Project;
use super::{EmptyNative, FixedClock, NO_SESSION, agent_author};

/// Appends forged records to a project that already has a hexcore database.
pub fn forge_more(project: &Project, author: Author, items: Vec<AppendItem>) {
    let db_path = project.db_path();
    let clock = FixedClock::default();
    let ids = V7Ids;
    let deps = Deps {
        clock: &clock,
        ids: &ids,
        catalog: ::omhl::graphs::catalog().expect("the embedded catalogs build"),
        native: &EmptyNative,
    };
    let mut hexcore = Hexcore::open(&Config::new(db_path), deps).expect("the database opens");
    hexcore.ensure_tenant(&acme()).expect("the tenant exists");
    hexcore
        .append(&AppendRequest {
            tenant: acme(),
            author,
            key: None,
            items,
        })
        .expect("the forged append is accepted");
}

/// Writes `.omhl/workflow.toml` and commits it to the project repository.
pub fn commit_workflow(project: &Project, text: &str) {
    project.write_workflow(text);
    git_ok(project.dir(), &["add", ".omhl/workflow.toml"]);
    git_ok(project.dir(), &["commit", "-q", "-m", "workflow"]);
}

/// Initializes a git-backed project with `origin` set to `origin`.
pub fn project_with_origin(workflow: Option<&str>, origin: &str) -> Project {
    let project = Project::with_workflow(workflow);
    git_ok(project.dir(), &["remote", "add", "origin", origin]);

    project
}

/// Builds an open `chore` work-item data payload.
pub fn chore_work_item_data(title: &str) -> Value {
    json!({ "title": title, "status": "open", "type": "chore" })
}

/// Os dados do work item aberto de `MergeCase`, do tipo dado.
fn chore_work_item_data_of(work_type: &str) -> Value {
    json!({ "title": "t", "status": "open", "type": work_type })
}

/// Opens `App` with `GitProbe` at `root` (and optional `CommandRunner`) and dispatches `action` as CLI.
pub fn dispatch_with_git(
    project: &Project,
    root: &Path,
    action: &Action,
    runner: Option<(&dyn CommandRunner, Duration)>,
) -> Result<Value, Value> {
    let clock = FixedClock::default();
    let ids = V7Ids;
    let probe = GitProbe::new(root);
    let exec = ProcessRunner::new();
    let byproducts = BlobStore::new(&project.db_path(), &acme());
    let deps = OmhlDeps {
        clock: &clock,
        ids: &ids,
        probe: &probe,
        session: &NO_SESSION,
    };
    let mut app = App::open(&project.db_path(), &acme(), deps, &RetryPolicy::default())
        .expect("app opens")
        .with_project_root(root.to_path_buf())
        .with_native_resolver(&probe)
        .with_exec(&exec, &byproducts);
    if let Some((gh, timeout)) = runner {
        app = app.with_provider_runner(gh, timeout);
    }

    app.dispatch(&Caller::cli(), action)
        .map_err(|error| error.to_json())
}

/// Shared in-process `omhl merge` fixture with `origin`, `GhMock`, and `work-items.w1` on a topic branch.
pub struct MergeCase {
    pub project: Project,
    pub gh: GhMock,
    pub received: mpsc::Receiver<RunSpec>,
    pub head: String,
    pub scratch: TempDir,
}

impl MergeCase {
    pub fn new(workflow: Option<&str>) -> MergeCase {
        MergeCase::with_origin(workflow, ORIGIN, "chore")
    }

    pub fn with_origin(workflow: Option<&str>, origin: &str, work_type: &str) -> MergeCase {
        MergeCase::build(
            workflow,
            origin,
            chore_work_item_data_of(work_type),
            Vec::new(),
        )
    }

    pub fn with_items(workflow: Option<&str>, extra: Vec<AppendItem>) -> MergeCase {
        MergeCase::build(workflow, ORIGIN, chore_work_item_data_of("chore"), extra)
    }

    /// `new` com os dados dados no work item `W1`.
    pub fn with_work_item_data(workflow: Option<&str>, data: Value) -> MergeCase {
        MergeCase::build(workflow, ORIGIN, data, Vec::new())
    }

    fn build(
        workflow: Option<&str>,
        origin: &str,
        data: Value,
        extra: Vec<AppendItem>,
    ) -> MergeCase {
        let project = project_with_origin(workflow, origin);
        let scratch = TempDir::new().expect("scratch dir is created");
        git_ok(project.dir(), &["switch", "-q", "-c", W1_BRANCH]);
        git_ok(
            project.dir(),
            &["commit", "-q", "--allow-empty", "-m", "work"],
        );
        let head = git_ok(project.dir(), &["rev-parse", "HEAD"])
            .trim()
            .to_owned();
        let mut items = vec![node_item(W1, "work-item", data)];
        items.extend(extra);
        forge(&project, agent_author(), items);
        let (gh, received) = GhMock::new(&head);

        MergeCase {
            project,
            gh,
            received,
            head,
            scratch,
        }
    }

    pub fn calls(&self) -> Vec<RunSpec> {
        self.received.try_iter().collect()
    }

    pub fn app_dispatch(&self, action: &Action) -> Result<Value, Value> {
        dispatch_with_git(
            &self.project,
            self.project.dir(),
            action,
            Some((&self.gh, Duration::from_secs(5))),
        )
    }

    pub fn merge(
        &self,
        work_item: &str,
        strategy: Strategy,
        force_note: Option<&str>,
    ) -> Result<Value, Value> {
        self.merge_at(self.project.dir(), work_item, strategy, force_note)
    }

    pub fn merge_at(
        &self,
        root: &Path,
        work_item: &str,
        strategy: Strategy,
        force_note: Option<&str>,
    ) -> Result<Value, Value> {
        let id = SemanticId::parse(work_item).expect("valid semantic id");
        dispatch_with_git(
            &self.project,
            root,
            &Action::Merge {
                work_item: id,
                strategy,
                force_note: force_note.map(str::to_owned),
                base: None,
            },
            Some((&self.gh, Duration::from_secs(5))),
        )
    }

    pub fn list(&self, type_name: &str) -> Value {
        self.app_dispatch(&Action::List {
            type_name: Some(type_name.to_owned()),
            id_prefix: None,
            where_eq: Vec::new(),
            limit: None,
            after_seq: None,
        })
        .expect("list succeeds")
    }

    pub fn get(&self, id: &str) -> Value {
        self.app_dispatch(&Action::Get { id: id.to_owned() })
            .expect("get succeeds")["node"]
            .clone()
    }
}
