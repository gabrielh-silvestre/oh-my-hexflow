---
name: project-setup
description: Guided setup of a new project with omhl - interview the owner, show one summary with the exact texts, ask one approval and hand it to `omhl setup`. Use when the owner asks to "set up a new project", to "start a new project with omhl" or otherwise to prepare a new, still codeless folder as an omhl project.
---

# Project setup

You talk, `omhl setup` executes. The command, its request, states and codes are in [setup.md](references/setup.md): read it first. Talk in the owner's language.

Until the approval you write nothing and run no command that records. After it you write no project file: the command does.

## 1. Folder and name

1. If the owner did not say where the project goes, ask: a new directory or an existing path.
2. Suggest a project name (tenant) from the folder name and run `omhl setup <folder> --check <tenant>`.
3. Act on the answer:
   - `new`: go on to the interview. The owner's name is the git `user.name` it reports, written `person:<name>`; if the name has fewer than 3 visible characters, ask for a longer one.
   - `resume`: run `omhl setup <folder> < /dev/null`, ask nothing again and give the [final message](#5-final-message).
   - `configured`: say what the command said and stop.
   - `setup-tenant-taken` or `setup-tenant-invalid`: ask for another name and check again.
   - any other refusal: show its message and stop.

## 2. Interview

In this order: what the product is, for whom, what stays out, the stack, and the rules that are never broken. One question per message, written in the text of that message, the first one included (announcing the interview asks nothing), each with a suggested answer that the owner accepts or replaces (take it from the folder's `README` when it helps). No score and no further rounds: tell the owner that what stays open is asked in the interview of each work item.

## 3. One summary, one approval

Show one single summary in the conversation:

- the target folder and the tenant name;
- each guideline and premise, with id, kind and exact text. The owner's rules become guidelines; product, audience and what stays out become business premises; the stack becomes a technical premise;
- the plugin suggestions: the examples in [examples/guidelines/](../../examples/guidelines/) of this plugin that fit the project. Read them now. Copy each as it is (the `.toml`, and the text of the sibling `.md` when it lives there), with the id `guidelines.<file name>`, and mark it "plugin suggestion". The owner removes the unwanted ones;
- the first work item (a `chore`, to build the development tooling), with its id and title;
- its plan: the tools to build for the stack, the check that enters with each tool and how each one is verified;
- what will be turned on (git hooks and creation gate) and what stays off (GitHub);
- the hidden entries the check reported;
- only when the check reports no `.gitignore`: the exact text of the one to be written, complete for the stack (build output, coverage, local databases, secrets, `.omc/`, `.claude/settings.local.json`), ignoring neither `.omhl.toml` nor `.omhl/`.

Then ask one approval question. The approval covers the exact texts shown: on a change request, show the whole updated summary and ask again.

## 4. Hand over

With the `Write` tool, write the request to a file in the scratchpad directory the session names, and send it on stdin. When the session names none, ask the owner which folder outside the project to use: Claude Code blocks reading from any other.

```bash
omhl setup <folder> < <request file>
```

Never put the request inside the Bash command (heredoc or `echo`): a hook that reads the command text can take an approved text that mentions a git commit for a real commit.

`confirmed_by.question` and `confirmed_by.answer` are the approval question and the owner's answer, literally. Send `gitignore` only when the check reported none.

If the command stops midway, show its message and say that running the setup again resumes. Take no other route around it: do not create, commit, install or record anything by hand.

## 5. Final message

In plain words:

- what is active and what stays off;
- the first work item and its plan file;
- how to start it when the owner wants: asking to start it creates its `chore/` branch. Do not start it yourself;
- what `git status` still shows as untracked;
- another clone or machine does not receive the records, and needs its own `omhl hooks install`;
- when this session is open in another folder: open a session in the new folder before starting the first work item, because the guards judge by the folder of the session.
