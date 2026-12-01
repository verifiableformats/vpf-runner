//! The person: who answers a step by `person`, approves work, and decides when work keeps being refused.

use std::io::{BufRead, Write};

/// What the person said of the work.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// They approve.
    Yes,
    /// They do not, with the points against it.
    No(String),
}

/// The person the plan is for.
pub trait Person {
    /// Tells them what happens.
    fn tell(&mut self, text: &str);

    /// Asks for a text. `None` when they do not answer.
    fn answer(&mut self, question: &str) -> Option<String>;

    /// Asks them to approve work. `None` when they do not answer.
    fn approve(&mut self, question: &str) -> Option<Verdict>;

    /// Asks a yes or no question. `None` when they do not answer.
    fn decide(&mut self, question: &str) -> Option<bool> {
        self.approve(question)
            .map(|verdict| verdict == Verdict::Yes)
    }
}

/// A person at a terminal: told on one stream and answering on another.
pub struct Terminal<R, W> {
    input: R,
    output: W,
}

impl<R: BufRead, W: Write> Terminal<R, W> {
    /// A person who reads `output` and writes to `input`.
    pub fn new(input: R, output: W) -> Self {
        Self { input, output }
    }

    fn line(&mut self, prompt: &str) -> Option<String> {
        let _ = write!(self.output, "{prompt}");
        let _ = self.output.flush();
        let mut line = String::new();
        match self.input.read_line(&mut line) {
            Ok(0) | Err(_) => {
                let _ = writeln!(self.output);
                None
            }
            Ok(_) => Some(line.trim().to_owned()),
        }
    }

    fn yes_or_no(&mut self, question: &str) -> Option<bool> {
        let mut prompt = format!("{question} (yes/no) ");
        loop {
            let reply = self.line(&prompt)?.to_lowercase();
            match reply.as_str() {
                "y" | "yes" => return Some(true),
                "n" | "no" => return Some(false),
                _ => "Please answer yes or no: ".clone_into(&mut prompt),
            }
        }
    }
}

impl<R: BufRead, W: Write> Person for Terminal<R, W> {
    fn tell(&mut self, text: &str) {
        let _ = writeln!(self.output, "{text}");
    }

    fn answer(&mut self, question: &str) -> Option<String> {
        self.line(&format!("{question}\n> "))
    }

    fn approve(&mut self, question: &str) -> Option<Verdict> {
        if self.yes_or_no(question)? {
            Some(Verdict::Yes)
        } else {
            let points = self.line("What is wrong with it?\n> ").unwrap_or_default();
            Some(Verdict::No(points))
        }
    }

    fn decide(&mut self, question: &str) -> Option<bool> {
        self.yes_or_no(question)
    }
}

#[cfg(test)]
mod tests {
    use super::{Person, Terminal, Verdict};

    #[test]
    fn a_terminal_person_answers_by_lines() {
        let mut output = Vec::new();
        let mut person = Terminal::new("Ana\nmaybe\nno\ntoo short\nYES\n".as_bytes(), &mut output);

        assert_eq!(person.answer("Who?").as_deref(), Some("Ana"));
        assert_eq!(
            person.approve("Good?"),
            Some(Verdict::No("too short".to_owned()))
        );
        assert_eq!(person.decide("Go on?"), Some(true));
        assert_eq!(person.decide("Again?"), None);
        let said = String::from_utf8(output).expect("text");
        assert!(said.contains("Please answer yes or no"), "{said}");
    }
}
