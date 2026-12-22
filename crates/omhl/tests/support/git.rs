use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use super::child::private_data;
use tempfile::TempDir;

/// Roda o `git` real com o ambiente neutralizado: toda variável `GIT_*` herdada sai, o
/// `~/.gitconfig` e a configuração do sistema não entram, autor e committer são fixos.
pub fn git_in(dir: &Path, args: &[&str]) -> Output {
    git_in_program("git", dir, args)
}

/// Variáveis da sessão que o `git` dos testes recebe; qualquer outra (um token, por exemplo) não chega a ele.
const KEPT_ENV: [&str; 4] = ["PATH", "HOME", "XDG_CONFIG_HOME", "TMPDIR"];

/// O `Command` de um programa `git` com o ambiente vazio, só com as variáveis de `KEPT_ENV`.
fn restricted_git(program: impl AsRef<OsStr>) -> Command {
    let mut command = Command::new(program);
    command.env_clear();
    for key in KEPT_ENV {
        if let Some(value) = std::env::var_os(key) {
            command.env(key, value);
        }
    }
    command
}

/// `git_in` com outro programa no lugar do `git`; o teste do ambiente repassado usa um `git` falso.
pub fn git_in_program(program: impl AsRef<OsStr>, dir: &Path, args: &[&str]) -> Output {
    let data = private_data();
    let mut command = restricted_git(program);
    command
        .env("XDG_DATA_HOME", data.path())
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_AUTHOR_NAME", "Test Author")
        .env("GIT_AUTHOR_EMAIL", "author@example.com")
        .env("GIT_COMMITTER_NAME", "Test Committer")
        .env("GIT_COMMITTER_EMAIL", "committer@example.com")
        .env("LC_ALL", "C")
        .arg("-C")
        .arg(dir)
        .args(args)
        .stdin(Stdio::null())
        .output()
        .expect("the git executable must be on the PATH to run these tests")
}

/// Exige código de saída 0 de um `git` já rodado e devolve o stdout; o teste falha com o stderr.
pub fn expect_git_success(output: &Output, args: &[&str]) -> String {
    assert!(
        output.status.success(),
        "git {args:?} failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).into_owned()
}

/// `git_in` que exige código de saída 0 e devolve o stdout.
pub fn git_ok(dir: &Path, args: &[&str]) -> String {
    expect_git_success(&git_in(dir, args), args)
}

/// Aponta `refs/remotes/origin/main` para um commit com a árvore atual da pasta (o que está em
/// disco, rastreado ou não), sem remote real e sem mexer no HEAD nem no índice: o `retire` lê só
/// esse ref. Pasta fora de um repositório vira um repositório antes.
pub fn publish_origin_main(dir: &Path) {
    if !dir.join(".git").exists() {
        git_ok(dir, &["init", "-q", "-b", "main"]);
    }
    let scratch = TempDir::new().expect("the scratch index directory is created");
    let index = scratch.path().join("index");
    let with_index = |args: &[&str]| {
        let data = private_data();
        let mut command = restricted_git("git");
        let output = command
            .env("XDG_DATA_HOME", data.path())
            .env("GIT_INDEX_FILE", &index)
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_AUTHOR_NAME", "Test Author")
            .env("GIT_AUTHOR_EMAIL", "author@example.com")
            .env("GIT_COMMITTER_NAME", "Test Committer")
            .env("GIT_COMMITTER_EMAIL", "committer@example.com")
            .arg("-C")
            .arg(dir)
            .args(args)
            .stdin(Stdio::null())
            .output()
            .expect("the git executable must be on the PATH to run these tests");

        expect_git_success(&output, args).trim().to_owned()
    };
    with_index(&["add", "-A"]);
    let tree = with_index(&["write-tree"]);
    let commit = with_index(&["commit-tree", &tree, "-m", "publish origin/main"]);

    git_ok(dir, &["update-ref", "refs/remotes/origin/main", &commit]);
}

/// Transforma a pasta de um projeto de teste num repositório git limpo, com o marcador commitado
/// (o que o `close` exige).
pub fn commit_marker(dir: &Path) {
    let steps: [&[&str]; 5] = [
        &["init", "-b", "main"],
        &["config", "user.name", "Test Author"],
        &["config", "user.email", "author@example.com"],
        &["add", "-A"],
        &["commit", "-m", "add marker"],
    ];
    for args in steps {
        git_ok(dir, args);
    }
}

/// O `Command` do `git` com o ambiente dos hooks de teste: como `git_in` (toda `GIT_*` herdada sai,
/// config global e de sistema neutras, autor e committer fixos), mais `XDG_DATA_HOME` e `HOME`
/// explícitos, `-C dir`, stdin nulo, stdout e stderr em cano. Não roda: quem chama faz `spawn` ou
/// `output` (e pode pôr `process_group(0)` antes do `spawn`).
pub fn git_command_with_env(
    dir: &Path,
    xdg_data_home: &Path,
    home: &Path,
    args: &[&str],
) -> Command {
    let mut command = restricted_git("git");
    command
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_AUTHOR_NAME", "Test Author")
        .env("GIT_AUTHOR_EMAIL", "author@example.com")
        .env("GIT_COMMITTER_NAME", "Test Committer")
        .env("GIT_COMMITTER_EMAIL", "committer@example.com")
        .env("LC_ALL", "C")
        .env("XDG_DATA_HOME", xdg_data_home)
        .env("HOME", home)
        .arg("-C")
        .arg(dir)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    command
}

/// `git_command_with_env(..).output()`; não confere o código de saída.
pub fn git_with_env(dir: &Path, xdg_data_home: &Path, home: &Path, args: &[&str]) -> Output {
    git_command_with_env(dir, xdg_data_home, home, args)
        .output()
        .expect("the git executable must be on the PATH to run these tests")
}

pub struct GitRepo {
    dir: TempDir,
}

impl GitRepo {
    pub fn init() -> GitRepo {
        let repo = GitRepo {
            dir: TempDir::new().expect("temp dir"),
        };
        repo.git(&["init", "-b", "main"]);
        repo.git(&["config", "user.name", "Test Author"]);
        repo.git(&["config", "user.email", "author@example.com"]);
        repo
    }

    pub fn path(&self) -> &Path {
        self.dir.path()
    }

    pub fn write(&self, rel: &str, content: &str) {
        let target = self.dir.path().join(rel);
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).expect("create parent directories");
        }
        fs::write(target, content).expect("write file");
    }

    /// Commita tudo (`git add -A`) e devolve `git rev-parse HEAD`.
    pub fn commit_all(&self, message: &str) -> String {
        self.git(&["add", "-A"]);
        self.git(&["commit", "-m", message]);
        self.git(&["rev-parse", "HEAD"]).trim().to_owned()
    }

    /// Roda o `git` no repositório sem checar o código de saída (um merge com conflito sai com 1).
    pub fn git_unchecked(&self, args: &[&str]) -> Output {
        git_in(self.dir.path(), args)
    }

    /// Roda o `git` no repositório; o teste falha se o código de saída não for 0. Devolve o stdout.
    pub fn git(&self, args: &[&str]) -> String {
        expect_git_success(&self.git_unchecked(args), args)
    }
}

/// Grava `content` em `path` com modo 0755 sem abrir o arquivo para escrita neste processo: quem grava
/// é um `sh` filho, que já terminou quando a função volta. Gravar com `fs::write` nesta thread deixa
/// o descritor de escrita aberto enquanto outra thread do teste faz `fork`; o filho herda o
/// descritor até o seu `exec`, e executar o script nessa janela dá `ETXTBSY` ("Text file busy").
pub fn write_executable(path: &Path, content: &str) {
    let status = Command::new("sh")
        .args([
            "-c",
            r#"printf '%s' "$1" > "$2" && chmod 755 "$2""#,
            "sh",
            content,
        ])
        .arg(path)
        .status()
        .expect("run sh to write the executable");
    assert!(status.success(), "could not write {}", path.display());
}

/// Grava `#!/bin/sh\n<script_body>` em `dir/fake-git` com modo 0755 e devolve o caminho.
pub fn fake_program(dir: &Path, script_body: &str) -> PathBuf {
    let path = dir.join("fake-git");
    write_executable(&path, &format!("#!/bin/sh\n{script_body}\n"));
    path
}
