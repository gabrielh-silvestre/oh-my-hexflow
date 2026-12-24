# omhl setup

## Who uses it, at which stage and with which filter

| Role | Stage | Command |
|---|---|---|
| session | guided setup, before the interview | `omhl setup <folder> --check <tenant>` |
| session | guided setup, after the one approval | `omhl setup <folder>` |

## When to use

To set up a **new** project. `--check` answers what the folder, the machine and the name allow, and writes no file, folder or tenant. Without `--check` the command executes an approved request read from stdin: folder, files, git repository on `main`, initial commit, git hooks and records. It needs no project marker, installs no tool, records no check and rewrites no file of the owner.

A setup that stops halfway is finished by running `omhl setup <folder>` with no input.

## Inputs

- `<folder>`: the project folder. It may be missing when its parent exists; only the last folder is created. A relative path starts at `--project-dir` or at the current folder.
- `--check <tenant>`: read only; stdin is not read.
- `--db <path>`: global option; the path of the database, outside the project folder. Without it, the database of the user. `--check` never creates it.
- `--project-dir <dir>`: global option; only the base of a relative `<folder>`. It must exist.
- `--format <agent|human|json>`: global option, valid before or after the subcommand. The default is `agent`; `human` shows the same facts in aligned lines; `json` is one line for machines.
- stdin, without `--check`: the request, a JSON object of at most 1 MiB.

### The request

| Field | Type | Rule |
|---|---|---|
| `tenant` | string | the project name: 1 to 63 characters of `a-z`, `0-9` and `-`, not starting with `-` |
| `confirmed_by` | object | `by`, `question` and `answer`, all strings; `by` is `person:<name>` |
| `guidelines` | list, may be empty | each item `id` (`guidelines.<name>`), `kind` (`business` or `architecture`) and `text`, all strings |
| `premises` | list, at least one | each item `id` (`premises.<name>`), `kind` (`business` or `technical`) and `text`, all strings |
| `work_item` | object | `id` (`work-items.<name>`) and `title`, both strings |
| `plan` | string | the text of the plan of the first work item |
| `gitignore` | string | required when the folder has no `.gitignore`; ignored when it has one |

An unknown field, a missing field or a wrong type is refused. The ids and the other values follow the rules of [append.md](../../directives-flow/references/append.md), which is applied to the whole request before the first write.

### What the command fixes

- Marker `.omhl.toml`: `version = 1` and `tenant = "<tenant>"`.
- `.omhl/workflow.toml`, exactly:

```toml
version = 1

[git]
hooks = true

[creation_gate]
enabled = true
```

- Plan: `.omhl/plans/<work item id>.md`.
- First work item: `type` `chore`, `status` `open`, no `flow`.
- Each premise: `status` `confirmed`, `work_item` the first work item. Each guideline and premise carries `confirmed_by`.
- Records in two batches, with the keys `project-setup-work-item` (work item and guidelines) and `project-setup-premises` (premises).
- Initial commit `chore: set up the project`, on `main`: the marker, `workflow.toml`, the plan and the `README*`, `LICENSE*`, `.gitignore` and `.gitattributes` of the folder that are not yet committed. Anything else that was staged stays staged.
- Stored request while the setup runs: `.omhl/notes/setup-request.json`, the input as received, ignored by git and removed at the end.

## Folder states

Decided in this order:

1. **resume**: the folder holds the stored request. Neither the name nor the folder content is checked.
2. **configured**: the folder itself has a `.omhl.toml` (a marker in a parent folder does not count). Nothing changes, exit 0, and the input is ignored.
3. **new**: the folder is missing or holds only `README*` and `LICENSE*` files, `.gitignore`, `.gitattributes`, hidden entries, and a `.git` with no commit or on `main`. A `.omhl/` is accepted only when it holds nothing but what a setup stopped while creating the notes folder leaves (`notes/` with its `.gitignore` and temporary files).

In `new` and `resume`, git must know `user.name` and `user.email`, and no git hook or `core.hooksPath` of another origin may exist. While the folder has no repository of its own, both are read from the global and system git configuration only, never from a parent repository; they are read again inside the repository before the initial commit.

## Steps of the execution

The request is checked whole, then: folder; stored request and tenant; marker; `workflow.toml`; `.gitignore` when there is none; plan; git repository on `main`; initial commit; git hooks; records; removal of the stored request.

The commit keeps the signing configuration and the hooks of the person and never skips them. Signing reaches git through `SSH_AUTH_SOCK`, `GNUPGHOME` and `GPG_TTY`.

With a stored request, no input is needed; an input with the same JSON value is accepted and a different one is refused. An input of only spaces and line breaks counts as no input.

## Output

Exit 0. With `--format json`, one line with the keys below.

### `--check`, and the configured folder

| `state` | Keys |
|---|---|
| `new` | `state`, `folder` (absolute path), `tenant`, `user_name` (git `user.name`), `gitignore` (boolean: the folder has one), `hidden` (list of the hidden entries of the folder, without `.git`, `.gitignore`, `.gitattributes` and `.omhl`) |
| `resume` | `state`, `folder` |
| `configured` | `state`, `folder`, `message` (`this project is already set up; its records live on the machine that ran the setup`); also the answer without `--check` |

```text
✔ setup · new
  folder: <folder>
  tenant: my-project
  git user.name: Ana
  .gitignore: missing
  hidden entries: none
```

```text
✔ setup · resume
  folder: <folder>
Next: run omhl setup on this folder with no input.
```

```text
✔ setup · configured
  folder: <folder>
  note: this project is already set up; its records live on the machine that ran the setup
```

### Success of the execution

| Key | Type | Meaning |
|---|---|---|
| `state` | string | `done` |
| `resumed` | boolean | the run used the stored request |
| `folder` | string | absolute path |
| `tenant` | string | project name |
| `work_item` | string | id of the first work item |
| `plan` | string | path of the plan, relative to the folder |
| `guidelines` | list of strings | ids of the active guidelines |
| `premises` | list of strings | ids of the active premises |
| `git_hooks` | boolean | `true` |
| `creation_gate` | boolean | `true` |
| `github` | boolean | `false` |
| `untracked` | list of strings | what `git status` still shows as untracked |
| `warnings` | list | only when there is one: `code`, `path`, `hint` |

```text
✔ setup · done
  folder: <folder>
  tenant: my-project
  work item: work-items.first-item
  plan: .omhl/plans/work-items.first-item.md
  guidelines active: guidelines.no-secrets
  premises active: premises.product, premises.stack
  git hooks: on
  creation gate: on
  GitHub: off
  untracked: none
```

A resumed run ends the first line with `· resumed`. With a warning the symbol is `⚠`, each warning is one `- warning · <code> · <path>` line and `Next:` carries its hint:

- `binary-in-build-dir`: the hooks point to an `omhl` inside a cargo build folder. Install a binary outside it and run `omhl hooks install`.
- `binary-in-worktree`: the hooks point to an `omhl` inside a linked worktree, which disappears with it. Same remedy.

## Errors

An error goes to stderr, with exit 1, as text (`✘ code · message`, the pointer and a `Next:`); with `--format json`, as a JSON line `{"error":{"code","message","details":[{"code","message","path",...}]}}`. In each refusal of the execution after the first write, the stored request stays. The errors common to all commands are in [errors.md](../../directives-flow/references/errors.md).

| Code | Message | `path` | Way out |
|---|---|---|---|
| `setup-parent-missing` | the parent folder does not exist; the setup creates only the last folder | `/folder` | create the parent or choose another folder |
| `setup-folder-not-new` | this folder is not a new project | `/folder` | `details[0].context.found` lists what was found: entry names, or the reason (not a folder, cannot be read, too many entries, commits on a branch other than `main`, detached HEAD). A path that is a link, is not a folder or points git elsewhere is also named in the message: `.omhl`, `.omhl/notes` or `.omhl/plans` that is not a real folder, and, unless the folder is configured, a `.git` that is not a real folder (a `gitdir:` file too), a link directly inside it or `.git/commondir` |
| `setup-tenant-taken` | this name is already used by another project on this machine | `/tenant` | choose another name |
| `setup-tenant-invalid` | a project name has 1 to 63 characters of a-z, 0-9 and -, and does not start with - | `/tenant` | choose another name |
| `setup-identity-missing` | git does not know who you are; set user.name and user.email | `/git` | set both; an identity set only by `includeIf` is not seen, set a global one |
| `setup-request-missing` | this folder is new and no request came on stdin | empty | send the request |
| `setup-request-invalid` | the request is invalid: … | the field | fix it; see below |
| `setup-request-differs` | a setup of this folder is half done; run it with no input to finish it | empty | run with no input |
| `setup-git-refused` | git refused a step of the setup: … (with the message of git) | `/git` | remove the cause (ignored file, signing, hook, `index.lock` left behind) and run with no input |
| `setup-write-failed` | cannot write `<path>`: … | `/folder` | `details[0].context.path` names the path; remove the cause and run again |

`setup-request-invalid` has two forms. For the shape of the request, `details[0].path` is the field (`/plan`, `/premises/0/kind`). For a refusal of the record rules, `details` carries what `append` refused, with its code and `path`, and `error.context` has `refused` (that code) and `id` (the item it names). Nothing is created in either case.

With a stored request, an unreadable or invalid `.omhl/notes/setup-request.json` gives `setup-request-invalid`: the message names that file and the reason, and nothing is written. Fix the file and run with no input.

Other codes of this command:

- `input-too-large`, `input-not-utf8`, `input-too-deep`, `input-invalid-json`, `input-unreadable` (exit 1): the request cannot be read.
- `probe-failed` (exit 1): git cannot be run or read. Fix git and run again.
- `hooks-existing` (exit 1): the repository has hooks of its own. The command has no `--force`: remove or move them yourself and run again.
- `hooks-path-conflict` (exit 1): `core.hooksPath`, local or global, points to another folder. Unset it and run again.
- `hooks-path-unreachable`, `hooks-dir-unwritable`, `binary-path-unreadable` (exit 1): the hooks install failed, as in `omhl hooks install`.
- `BUSY`, `STORE_ERROR` (exit 1): the database is in use or cannot be read; run again. A name that cannot be read never counts as free.
- `IDEMPOTENCY_CONFLICT` and the other refusals of `append` (exit 1): the records step failed; see [append.md](../../directives-flow/references/append.md). An `omhl` updated between the stop and the resume may refuse the records by key.

## Examples

```text
omhl setup ~/projects/my-project --check my-project
omhl setup ~/projects/my-project < request.json
```

`request.json`:

```json
{"tenant":"my-project",
 "confirmed_by":{"by":"person:ana","question":"Approve this summary?","answer":"Yes."},
 "guidelines":[{"id":"guidelines.no-secrets","kind":"architecture","text":"No secret is versioned."}],
 "premises":[{"id":"premises.product","kind":"business","text":"A tool for one person."}],
 "work_item":{"id":"work-items.first-item","title":"Set up the tooling"},
 "plan":"# Plan\n\n- add the formatter\n",
 "gitignore":"target/\n.env\n.omc/\n"}
```
