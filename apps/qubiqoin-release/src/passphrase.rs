//! Where a passphrase comes from.
//!
//! The passphrase of a production key is typed on a terminal, without echo,
//! and comes from nowhere else: not from an argument, not from an environment
//! variable, not from a file, not from a pipe. Arguments and environment
//! variables are visible to other programs and end up in shell histories and
//! logs; a pipe invites scripts that hold the passphrase.
//!
//! A TEST key (`keygen --test-only`) may also take its passphrase from
//! standard input, one line, so that the automatic tests can run the real
//! program. Such a key cannot sign anything for mainnet.

use crate::keyfile::Class;
use anyhow::{Result, anyhow, bail, ensure};
use std::io::{BufRead as _, IsTerminal as _, Read as _};
use zeroize::Zeroizing;

/// Shortest passphrase of a production key, in characters. Short enough for
/// five random words, long enough to rule out a habit password.
pub const MIN_PRODUCTION_PASSPHRASE: usize = 16;
/// Longest passphrase that is read, in bytes.
pub const MAX_PASSPHRASE_LEN: usize = 1024;

/// Asks for passphrases.
pub trait Passphrases {
    /// The passphrase of an existing key file.
    fn unlock(&mut self, class: Class, what: &str) -> Result<Zeroizing<String>>;
    /// The passphrase for a new key file, given twice.
    fn choose(&mut self, class: Class, what: &str) -> Result<Zeroizing<String>>;
}

/// The rule every new passphrase must meet.
pub fn check_new(class: Class, passphrase: &str) -> Result<()> {
    ensure!(
        passphrase.len() <= MAX_PASSPHRASE_LEN,
        "the passphrase is longer than {MAX_PASSPHRASE_LEN} bytes"
    );
    match class {
        Class::Production => ensure!(
            passphrase.chars().count() >= MIN_PRODUCTION_PASSPHRASE,
            "the passphrase must have at least {MIN_PRODUCTION_PASSPHRASE} characters (five or \
             more random words are a good passphrase); nothing was written"
        ),
        Class::Test => ensure!(!passphrase.is_empty(), "the passphrase is empty"),
    }
    Ok(())
}

/// The terminal, and for TEST keys standard input.
pub struct Console;

impl Console {
    /// One line typed on the terminal, not shown.
    fn typed(prompt: &str) -> Result<Zeroizing<String>> {
        // The prompt goes to the terminal itself and the answer is read from
        // it, never from redirected standard input.
        let line = rpassword::prompt_password(prompt)
            .map(Zeroizing::new)
            .map_err(|e| anyhow!("cannot read the passphrase from the terminal: {}", e.kind()))?;
        ensure!(
            line.len() <= MAX_PASSPHRASE_LEN,
            "the passphrase is longer than {MAX_PASSPHRASE_LEN} bytes"
        );
        Ok(line)
    }

    /// One line from standard input. TEST keys only.
    fn piped() -> Result<Zeroizing<String>> {
        let mut line = Zeroizing::new(String::with_capacity(MAX_PASSPHRASE_LEN + 2));
        let mut input = std::io::stdin().lock().take(MAX_PASSPHRASE_LEN as u64 + 2);
        input.read_line(&mut line).map_err(|e| {
            anyhow!(
                "cannot read the passphrase from standard input: {}",
                e.kind()
            )
        })?;
        ensure!(
            line.ends_with('\n') || line.len() <= MAX_PASSPHRASE_LEN,
            "the passphrase is longer than {MAX_PASSPHRASE_LEN} bytes"
        );
        // The line end is not part of the passphrase; everything else is.
        while line.ends_with(['\n', '\r']) {
            line.pop();
        }
        Ok(line)
    }

    fn one(class: Class, prompt: &str) -> Result<Zeroizing<String>> {
        if std::io::stdin().is_terminal() {
            return Self::typed(prompt);
        }
        match class {
            Class::Production => bail!(
                "the passphrase of a production key is typed on a terminal and nowhere else, \
                 and standard input is not a terminal. Run this command by hand in a console \
                 window, without a pipe or a redirection"
            ),
            Class::Test => Self::piped(),
        }
    }
}

impl Passphrases for Console {
    fn unlock(&mut self, class: Class, what: &str) -> Result<Zeroizing<String>> {
        Self::one(class, &format!("Passphrase of {what}: "))
    }

    fn choose(&mut self, class: Class, what: &str) -> Result<Zeroizing<String>> {
        let first = Self::one(class, &format!("New passphrase for {what}: "))?;
        check_new(class, &first)?;
        // Typed twice: a typing mistake in a passphrase nobody can see would
        // lock the key for good. A piped TEST passphrase is given once.
        if std::io::stdin().is_terminal() {
            let second = Self::one(class, "The same passphrase again: ")?;
            ensure!(
                *first == *second,
                "the two passphrases are not the same; nothing was written"
            );
        }
        Ok(first)
    }
}

#[cfg(test)]
pub(crate) mod testing {
    use super::*;
    use std::collections::VecDeque;

    /// Answers from a list, and remembers what was asked.
    #[derive(Default)]
    pub struct Scripted {
        pub answers: VecDeque<String>,
        pub asked: Vec<(Class, String)>,
    }

    impl Scripted {
        pub fn new(answers: &[&str]) -> Self {
            Self {
                answers: answers.iter().map(|a| a.to_string()).collect(),
                asked: Vec::new(),
            }
        }

        fn next(&mut self, class: Class, what: &str) -> Result<Zeroizing<String>> {
            self.asked.push((class, what.to_string()));
            self.answers
                .pop_front()
                .map(Zeroizing::new)
                .ok_or_else(|| anyhow!("the test has no passphrase left to give"))
        }
    }

    impl Passphrases for Scripted {
        fn unlock(&mut self, class: Class, what: &str) -> Result<Zeroizing<String>> {
            self.next(class, what)
        }

        fn choose(&mut self, class: Class, what: &str) -> Result<Zeroizing<String>> {
            let first = self.next(class, what)?;
            check_new(class, &first)?;
            let second = self.next(class, what)?;
            ensure!(
                *first == *second,
                "the two passphrases are not the same; nothing was written"
            );
            Ok(first)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_production_passphrase_has_sixteen_characters() {
        assert!(check_new(Class::Production, "correct horse battery").is_ok());
        assert!(check_new(Class::Production, "sixteen chars ok").is_ok());
        for short in ["", "short", "fifteen chars 0"] {
            let error = check_new(Class::Production, short).unwrap_err().to_string();
            assert!(error.contains("at least 16 characters"), "{error}");
            assert!(!error.contains(short) || short.is_empty(), "{error}");
        }
        // Characters, not bytes: sixteen letters outside ASCII are enough.
        assert!(check_new(Class::Production, &"\u{10e5}".repeat(16)).is_ok());
        assert!(check_new(Class::Production, &"\u{10e5}".repeat(15)).is_err());
        assert!(check_new(Class::Test, "x").is_ok());
        assert!(check_new(Class::Test, "").is_err());
        assert!(check_new(Class::Production, &"a".repeat(MAX_PASSPHRASE_LEN)).is_ok());
        assert!(check_new(Class::Production, &"a".repeat(MAX_PASSPHRASE_LEN + 1)).is_err());
    }

    /// The automatic tests run without a terminal on standard input. There,
    /// a production passphrase cannot be given at all.
    #[test]
    fn without_a_terminal_a_production_passphrase_is_refused() {
        if std::io::stdin().is_terminal() {
            eprintln!("skipped: standard input is a terminal");
            return;
        }
        for result in [
            Console.unlock(Class::Production, "the release key"),
            Console.choose(Class::Production, "the release key"),
        ] {
            let error = result.unwrap_err().to_string();
            assert!(error.contains("typed on a terminal"), "{error}");
        }
    }
}
