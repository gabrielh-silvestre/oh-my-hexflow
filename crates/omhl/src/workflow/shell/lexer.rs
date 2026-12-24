use std::mem;

use super::cursor::Cursor;
use super::heredoc::{self, Delimiter};
use super::redirect::{self, NextWord};
use super::{MAX_COMMAND_BYTES, ReadError};

/// Os comandos simples na ordem de leitura (cada um é a lista das suas palavras, sem aspas) e se algum separador apareceu.
pub(super) struct Lexed {
    pub(super) commands: Vec<Vec<String>>,
    /// Quantos grupos ou substituições abertos cercam cada comando, na mesma ordem de `commands`.
    pub(super) levels: Vec<usize>,
    /// Algum redirecionamento de saída grava num arquivo (`/dev/null` e cópia de descritor não contam).
    pub(super) writes_file: bool,
    /// Há `${...=...}`, que grava um valor que a aritmética depois avalia.
    pub(super) assigns: bool,
    pub(super) executes_heredoc: bool,
}

pub(super) const MAX_DEPTH: usize = 64;

/// Cada `$((` olha o resto do texto, então sem
/// o limite um comando de `MAX_COMMAND_BYTES` com muitos `$((` custaria tempo quadrático.
pub(super) const MAX_SCAN: usize = 4 * MAX_COMMAND_BYTES;

pub(super) fn lex(source: &str) -> Result<Lexed, ReadError> {
    let mut lexer = Lexer {
        cursor: Cursor::new(source),
        commands: Vec::new(),
        levels: Vec::new(),
        current: Vec::new(),
        word: None,
        depth: 0,
        scanned: 0,
        next_word: NextWord::Argument,
        heredocs: Vec::new(),
        writes_file: false,
        assigns: false,
        executes_heredoc: false,
    };
    lexer.run(None)?;
    if !lexer.heredocs.is_empty() {
        return Err(ReadError::UnclosedHeredoc);
    }

    Ok(Lexed {
        commands: lexer.commands,
        levels: lexer.levels,
        writes_file: lexer.writes_file,
        assigns: lexer.assigns,
        executes_heredoc: lexer.executes_heredoc,
    })
}

#[derive(Default)]
struct WordBuilder {
    text: String,
    quoted: bool,
}

impl WordBuilder {
    fn is_descriptor(&self) -> bool {
        !self.quoted && !self.text.is_empty() && self.text.chars().all(|c| c.is_ascii_digit())
    }

    fn is_group_brace(&self) -> bool {
        !self.quoted && matches!(self.text.as_str(), "{" | "}")
    }
}

struct Lexer {
    cursor: Cursor,
    commands: Vec<Vec<String>>,
    levels: Vec<usize>,
    current: Vec<String>,
    word: Option<WordBuilder>,
    depth: usize,
    /// Caracteres lidos pelas varreduras de `opens_arithmetic` até aqui.
    scanned: usize,
    next_word: NextWord,
    heredocs: Vec<Delimiter>,
    writes_file: bool,
    assigns: bool,
    executes_heredoc: bool,
}

impl Lexer {
    /// Lê até o caractere `close` (fora de aspas) ou o fim do texto.
    fn run(&mut self, close: Option<char>) -> Result<(), ReadError> {
        while let Some(c) = self.cursor.bump() {
            if Some(c) == close {
                break;
            }
            self.step(c)?;
        }
        self.end_command();

        Ok(())
    }

    fn step(&mut self, c: char) -> Result<(), ReadError> {
        match c {
            ' ' | '\t' => self.end_word(),
            '\n' => self.line_break()?,
            '#' if self.word.is_none() => self.cursor.skip_to_newline(),
            '|' | ';' | ')' => self.separator(),
            '&' => self.ampersand()?,
            '(' => {
                self.separator();
                self.nested(')')?;
            }
            '<' | '>' => self.redirect(c)?,
            '\'' => self.single_quoted()?,
            '"' => self.double_quoted()?,
            '\\' => self.escape(),
            _ if self.substitution(c)? => {}
            _ => self.push(c, false),
        }

        Ok(())
    }

    fn push(&mut self, c: char, quoted: bool) {
        let word = self.word.get_or_insert_default();
        word.text.push(c);
        word.quoted |= quoted;
    }

    fn end_word(&mut self) {
        let Some(word) = self.word.take() else {
            return;
        };
        // Palavra sem texto e sem aspas não é argumento: o shell a descarta.
        if word.text.is_empty() && !word.quoted {
            return;
        }
        match mem::take(&mut self.next_word) {
            NextWord::Ignored => {}
            NextWord::Output => self.writes_file |= word.text != "/dev/null",
            NextWord::Duplicate => {
                let descriptor = word.text == "-" || word.text.chars().all(|c| c.is_ascii_digit());
                self.writes_file |= !descriptor && word.text != "/dev/null";
            }
            NextWord::Delimiter { strip_tabs } => self.heredocs.push(Delimiter {
                tag: word.text,
                strip_tabs,
                quoted: word.quoted,
            }),
            NextWord::Argument if self.current.is_empty() && word.is_group_brace() => {
                self.separator();
            }
            NextWord::Argument => {
                self.current.push(word.text);
            }
        }
    }

    /// Fecha a palavra pendente antes: o comando só termina depois da última palavra.
    fn end_command(&mut self) {
        self.end_word();
        if !self.current.is_empty() {
            self.commands.push(mem::take(&mut self.current));
            self.levels.push(self.depth);
        }
    }

    fn separator(&mut self) {
        self.end_command();
    }

    /// A quebra de linha termina o comando mas não conta como separador; depois dela vêm os corpos de heredoc.
    fn line_break(&mut self) -> Result<(), ReadError> {
        self.end_command();
        let bodies = heredoc::skip_bodies(&mut self.cursor, &mut self.heredocs)?;
        self.executes_heredoc |= bodies.executes;
        self.assigns |= bodies.assigns;

        Ok(())
    }

    fn ampersand(&mut self) -> Result<(), ReadError> {
        if self.cursor.eat('>') {
            return self.redirect('>');
        }
        self.separator();

        Ok(())
    }

    fn redirect(&mut self, operator: char) -> Result<(), ReadError> {
        if self.word.as_ref().is_some_and(WordBuilder::is_descriptor) {
            self.word = None;
        } else {
            self.end_word();
        }
        if self.cursor.eat('(') {
            self.separator();
            return self.nested(')');
        }
        self.next_word = redirect::after_operator(operator, &mut self.cursor);

        Ok(())
    }

    fn nested(&mut self, close: char) -> Result<(), ReadError> {
        let outer_word = self.word.take();
        let outer_command = mem::take(&mut self.current);
        let outer_next = mem::take(&mut self.next_word);
        // O limite protege a pilha de um comando aninhado de propósito.
        if self.depth == MAX_DEPTH {
            return Err(ReadError::TooDeep);
        }
        self.depth += 1;
        let result = self.run(Some(close));
        self.depth -= 1;
        result?;
        self.word = outer_word;
        self.current = outer_command;
        self.next_word = outer_next;

        Ok(())
    }

    /// `$(...)` e crase: além de ler por dentro, a palavra que os contém ganha um `$`. O leitor não sabe o que o
    /// shell vai expandir, então a palavra existe e diz que é expansão.
    fn substituted(&mut self, close: char) -> Result<(), ReadError> {
        self.nested(close)?;
        self.push('$', false);

        Ok(())
    }

    fn dollar(&mut self) -> Result<(), ReadError> {
        let start = self.cursor.at - 1;
        if self.cursor.eat('(') {
            let (opens_arithmetic, scanned) = self.cursor.opens_arithmetic();
            self.scanned += scanned;
            if self.scanned > MAX_SCAN {
                return Err(ReadError::TooLong);
            }
            if !opens_arithmetic {
                return self.substituted(')');
            }
            self.cursor.eat('(');
            return self.expansion(start, Self::arithmetic);
        }
        if self.cursor.eat('{') {
            return self.expansion(start, Self::parameter);
        }
        if self.cursor.eat('\'') {
            return self.ansi_c_quoted();
        }
        // `$"..."` é só aspas: o `$` não entra na palavra.
        if self.cursor.peek() == Some('"') {
            self.word.get_or_insert_default();
        } else {
            self.push('$', false);
        }

        Ok(())
    }

    /// O leitor não os expande, então a palavra tem de continuar existindo
    /// e dizer o que o bash vai ler. O que `scan` empurra por dentro é descartado.
    fn expansion(
        &mut self,
        start: usize,
        scan: fn(&mut Self) -> Result<(), ReadError>,
    ) -> Result<(), ReadError> {
        let outer_word = self.word.take().unwrap_or_default();
        if self.depth == MAX_DEPTH {
            return Err(ReadError::TooDeep);
        }
        self.depth += 1;
        let result = scan(self);
        self.depth -= 1;
        result?;
        self.word = Some(outer_word);
        for c in self.cursor.text_since(start).chars() {
            self.push(c, false);
        }

        Ok(())
    }

    fn parameter(&mut self) -> Result<(), ReadError> {
        while let Some(c) = self.cursor.bump() {
            match c {
                '}' => break,
                '\\' => self.escape(),
                '\'' => self.single_quoted()?,
                '"' => self.double_quoted()?,
                '<' | '>' if self.cursor.eat('(') => self.nested(')')?,
                '=' => self.assigns = true,
                _ => {
                    self.substitution(c)?;
                }
            }
        }

        Ok(())
    }

    /// `$((...))` é parte da palavra; só `$(` e crase por dentro executam.
    fn arithmetic(&mut self) -> Result<(), ReadError> {
        let mut depth = 0;
        while let Some(c) = self.cursor.bump() {
            match c {
                '(' => depth += 1,
                ')' if depth > 0 => depth -= 1,
                ')' => {
                    self.cursor.eat(')');
                    break;
                }
                _ => {
                    self.substitution(c)?;
                }
            }
        }

        Ok(())
    }

    fn substitution(&mut self, c: char) -> Result<bool, ReadError> {
        match c {
            '$' => self.dollar()?,
            '`' => self.substituted('`')?,
            _ => return Ok(false),
        }

        Ok(true)
    }

    fn escape(&mut self) {
        // A barra antes da quebra de linha é continuação: não deixa nada na palavra.
        if let Some(c) = self.cursor.bump().filter(|c| *c != '\n') {
            self.push(c, true);
        }
    }

    fn single_quoted(&mut self) -> Result<(), ReadError> {
        self.word.get_or_insert_default().quoted = true;
        loop {
            match self.cursor.bump() {
                None => return Err(ReadError::UnclosedQuote),
                Some('\'') => return Ok(()),
                Some(c) => self.push(c, true),
            }
        }
    }

    /// `$'...'` decodificado como o bash faz, para `$'OMHL\x5fROLE'` virar o mesmo nome que `OMHL_ROLE`.
    fn ansi_c_quoted(&mut self) -> Result<(), ReadError> {
        self.word.get_or_insert_default().quoted = true;
        // O bash corta o conteúdo no primeiro NUL; o resto só é lido até a aspa.
        let mut ended = false;
        loop {
            match self.cursor.bump() {
                None => return Err(ReadError::UnclosedQuote),
                Some('\'') => return Ok(()),
                Some('\\') => {
                    let Some(c) = self.cursor.bump() else {
                        continue;
                    };
                    match self.ansi_c_escape(c) {
                        Some('\0') => ended = true,
                        Some(decoded) if !ended => self.push(decoded, true),
                        // O bash mantém a barra de um escape que não conhece.
                        None if !ended => {
                            self.push('\\', true);
                            self.push(c, true);
                        }
                        _ => {}
                    }
                }
                Some(c) if !ended => self.push(c, true),
                Some(_) => {}
            }
        }
    }

    fn ansi_c_escape(&mut self, c: char) -> Option<char> {
        match c {
            'a' => Some('\x07'),
            'b' => Some('\x08'),
            'e' | 'E' => Some('\x1b'),
            'f' => Some('\x0c'),
            'n' => Some('\n'),
            'r' => Some('\r'),
            't' => Some('\t'),
            'v' => Some('\x0b'),
            '\\' | '\'' | '"' | '?' => Some(c),
            '0'..='7' => {
                let (rest, count) = self.digits(8, 2);
                char::from_u32((c.to_digit(8).unwrap_or_default() * 8u32.pow(count) + rest) & 0xff)
            }
            'x' if self.cursor.peek() == Some('{') => self.braced_hex_char(),
            'x' => self.hex_char(2),
            'u' => self.hex_char(4),
            'U' => self.hex_char(8),
            'c' => self
                .cursor
                .bump()
                .and_then(|control| char::from_u32(u32::from(control) & 0x1f)),
            _ => None,
        }
    }

    /// `\x{HH...}` como o bash 5.2: os dígitos até o primeiro não hex, a `}` opcional e só o byte baixo; sem dígito vale NUL.
    fn braced_hex_char(&mut self) -> Option<char> {
        self.cursor.bump();
        let (value, _) = self.digits(16, u32::MAX);
        self.cursor.eat('}');

        char::from_u32(value & 0xff)
    }

    /// Sem char válido (nenhum dígito ou um surrogate) o cursor volta: os dígitos ficam na palavra, como no bash.
    fn hex_char(&mut self, max: u32) -> Option<char> {
        let start = self.cursor.at;
        let decoded = match self.digits(16, max) {
            (_, 0) => None,
            (value, _) => char::from_u32(value),
        };
        if decoded.is_none() {
            self.cursor.at = start;
        }

        decoded
    }

    /// Até `max` dígitos na base `radix`: o valor e quantos foram lidos.
    fn digits(&mut self, radix: u32, max: u32) -> (u32, u32) {
        let mut value = 0u32;
        let mut count = 0;
        while count < max
            && let Some(digit) = self.cursor.peek().and_then(|c| c.to_digit(radix))
        {
            self.cursor.bump();
            value = value.wrapping_mul(radix).wrapping_add(digit);
            count += 1;
        }

        (value, count)
    }

    fn double_quoted(&mut self) -> Result<(), ReadError> {
        self.word.get_or_insert_default().quoted = true;
        loop {
            match self.cursor.bump() {
                None => return Err(ReadError::UnclosedQuote),
                Some('"') => return Ok(()),
                Some('\\') => self.escape(),
                // Entre aspas duplas `$'` é texto, não aspas ANSI-C.
                Some('$') if self.cursor.peek() == Some('\'') => self.push('$', true),
                Some(c) => {
                    if !self.substitution(c)? {
                        self.push(c, true);
                    }
                }
            }
        }
    }
}
