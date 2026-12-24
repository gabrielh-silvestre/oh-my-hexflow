use super::ReadError;
use super::cursor::Cursor;

/// Terminador de um heredoc ainda sem corpo lido; `<<-` ignora tabs no começo da linha do terminador.
pub(super) struct Delimiter {
    pub(super) tag: String,
    pub(super) strip_tabs: bool,
    pub(super) quoted: bool,
}

/// O que os corpos sem aspas fazem o bash avaliar.
#[derive(Default, Clone, Copy)]
pub(super) struct Bodies {
    /// Tem `$(` ou crase, que o bash executa.
    pub(super) executes: bool,
    /// Tem `${...=...}`, que grava um valor que a aritmética depois avalia.
    pub(super) assigns: bool,
}

/// O corpo é dado, não comando.
pub(super) fn skip_bodies(
    cursor: &mut Cursor,
    pending: &mut Vec<Delimiter>,
) -> Result<Bodies, ReadError> {
    let mut bodies = Bodies::default();
    for delimiter in pending.drain(..) {
        loop {
            let line = read_body_line(cursor, delimiter.quoted)?;
            let closing = if delimiter.strip_tabs {
                line.trim_start_matches('\t')
            } else {
                &line
            };
            if closing == delimiter.tag {
                break;
            }
            if !delimiter.quoted {
                bodies.executes |= line.contains("$(") || line.contains('`');
                bodies.assigns |= line.contains("${") && line.contains('=');
            }
        }
    }

    Ok(bodies)
}

/// Sem aspas no terminador, o bash junta a linha que acaba em barra com a seguinte, e isso muda onde o corpo fecha.
fn read_body_line(cursor: &mut Cursor, quoted: bool) -> Result<String, ReadError> {
    let mut line = cursor.read_line().ok_or(ReadError::UnclosedHeredoc)?;
    while !quoted && line.chars().rev().take_while(|c| *c == '\\').count() % 2 == 1 {
        line.pop();
        let Some(next) = cursor.read_line() else {
            break;
        };
        line.push_str(&next);
    }

    Ok(line)
}
