use std::fs::{self, OpenOptions};
use std::os::unix::fs::FileTypeExt;
use std::path::PathBuf;

use nix::sys::stat::Mode;
use nix::unistd::mkfifo;

use crate::support::child::omhl;
use crate::support::project::Project;

const OFF: &str = "version = 1\n\n[telemetry]\nenabled = false\n";
const NO_TABLE: &str = "version = 1\n";

fn telemetry_file(project: &Project) -> PathBuf {
    project.xdg().join("omhl").join("telemetry.jsonl")
}

#[test]
fn it_should_answer_the_same_and_return_with_a_fifo_at_the_file_path() {
    let (on, off) = (
        Project::with_workflow(Some(NO_TABLE)),
        Project::with_workflow(Some(OFF)),
    );
    let path = telemetry_file(&on);
    // Processo separado: se abrir a FIFO travar, o prazo do filho derruba o teste.
    let list = |project: &Project| {
        let output = omhl(&["list"]).cwd(project.dir()).xdg(project.xdg()).run();

        (output.code, output.stdout, output.stderr)
    };

    fs::create_dir_all(path.parent().expect("the file has a folder"))
        .expect("the folder is created");
    mkfifo(&path, Mode::from_bits_truncate(0o600)).expect("the FIFO is created");
    assert!(
        fs::symlink_metadata(&path)
            .expect("the path is read")
            .file_type()
            .is_fifo(),
        "the path is a FIFO"
    );
    let expected = list(&off);
    let without_reader = list(&on);
    // Com um leitor e escritor presentes, a abertura para escrita passa e a limpeza é alcançada.
    let holder = OpenOptions::new()
        .read(true)
        .write(true)
        .open(&path)
        .expect("the FIFO is held open");
    let with_reader = list(&on);
    drop(holder);

    assert_eq!(expected.0, Some(0));
    assert_eq!((without_reader, with_reader), (expected.clone(), expected));
}
