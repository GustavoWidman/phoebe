//! the commands an answer suggests, as a shell takes them

use std::fmt;

use super::Common;

/// a command in the making, that reads the same node and prints the same way
/// as the one being answered
pub struct Suggested(String);

impl Suggested {
    pub fn new(command: &str, common: &Common) -> Self {
        let fleet = common.fleet.to_string_lossy();
        Self(format!("phoebe {command}"))
            .flag("--node", common.node.as_deref())
            .flag(
                "--fleet",
                Some(&*fleet).filter(|fleet| *fleet != super::FLEET),
            )
            .switch("--json", common.json)
    }

    pub fn word(mut self, word: &str) -> Self {
        self.0.push(' ');
        self.0.push_str(&quoted(word));
        self
    }

    pub fn flag(self, flag: &str, value: Option<&str>) -> Self {
        match value {
            Some(value) => self.word(flag).word(value),
            None => self,
        }
    }

    pub fn switch(self, flag: &str, on: bool) -> Self {
        match on {
            true => self.word(flag),
            false => self,
        }
    }
}

impl fmt::Display for Suggested {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// `word` as a POSIX shell reads it back
fn quoted(word: &str) -> String {
    let plain = |c: char| c.is_ascii_alphanumeric() || "-_./:@%+,=".contains(c);
    match !word.is_empty() && word.chars().all(plain) {
        true => word.to_owned(),
        false => format!("'{}'", word.replace('\'', r"'\''")),
    }
}
