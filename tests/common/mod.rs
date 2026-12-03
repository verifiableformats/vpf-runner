//! What the tests share: a person and an agent played by the tests, and a clock they move.

#![allow(dead_code)]

use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;

use jiff::{SignedDuration, Timestamp};
use vpf::Plan;
use vpf_runner::{AgentAnswer, AgentRequest, Ask, Clock, Person, Role, Verdict};

/// A plan that has no problems.
pub fn plan(text: &str) -> Plan {
    let report = vpf::check(text);
    assert!(report.problems.is_empty(), "{:?}", report.problems);
    report.plan.expect("a plan")
}

/// A person who answers from a list, and keeps what they were told and asked.
///
/// To approve, `yes`; to refuse, `no: the points`, or `no>intro,numbers: the points` to send the work back to
/// those steps. To choose, the option's words.
#[derive(Default)]
pub struct Scripted {
    pub replies: VecDeque<String>,
    pub heard: Vec<String>,
    pub asks: Vec<Ask>,
}

impl Scripted {
    pub fn new(replies: &[&str]) -> Self {
        Self {
            replies: replies.iter().map(|&reply| reply.to_owned()).collect(),
            ..Self::default()
        }
    }

    /// Everything they heard, as one text.
    pub fn all(&self) -> String {
        self.heard.join("\n")
    }
}

impl Person for Scripted {
    fn tell(&mut self, text: &str) {
        self.heard.push(text.to_owned());
    }

    fn answer(&mut self, ask: &Ask) -> Option<String> {
        self.heard.push(ask.question.clone());
        self.asks.push(ask.clone());
        self.replies.pop_front()
    }

    fn approve(&mut self, ask: &Ask) -> Option<Verdict> {
        self.heard.push(ask.question.clone());
        self.asks.push(ask.clone());
        let reply = self.replies.pop_front()?;
        let Some(rest) = reply.strip_prefix("no") else {
            return Some(Verdict::Yes);
        };
        let (back, points) = match rest.strip_prefix('>') {
            Some(rest) => {
                let (ids, points) = rest.split_once(':').unwrap_or((rest, ""));
                (
                    ids.split(',').map(|id| id.trim().to_owned()).collect(),
                    points,
                )
            }
            None => (Vec::new(), rest.trim_start_matches(':')),
        };
        Some(Verdict::No {
            points: points.trim().to_owned(),
            back,
        })
    }

    fn choose(&mut self, question: &str, options: &[String]) -> Option<usize> {
        self.heard.push(question.to_owned());
        let reply = self.replies.pop_front()?;
        options.iter().position(|option| *option == reply)
    }
}

pub type Requests = Rc<RefCell<Vec<Request>>>;

/// What an agent was asked.
#[derive(Clone, Debug)]
pub struct Request {
    pub role: Role,
    pub prompt: String,
    pub agent: Option<String>,
}

/// An agent played by a closure, keeping each request it was given.
pub fn agent(
    mut answer: impl FnMut(&AgentRequest<'_>, usize) -> AgentAnswer,
) -> (
    impl FnMut(&AgentRequest<'_>) -> Result<AgentAnswer, String>,
    Requests,
) {
    let requests: Requests = Rc::default();
    let kept = Rc::clone(&requests);
    let agent = move |request: &AgentRequest<'_>| {
        let count = kept.borrow().len();
        kept.borrow_mut().push(Request {
            role: request.role,
            prompt: request.prompt.clone(),
            agent: request.agent.map(str::to_owned),
        });
        Ok(answer(request, count))
    };
    (agent, requests)
}

pub fn said(text: &str) -> AgentAnswer {
    AgentAnswer {
        text: text.to_owned(),
        cost: Some(0.0),
    }
}

pub fn no_agent() -> impl FnMut(&AgentRequest<'_>) -> Result<AgentAnswer, String> {
    |_: &AgentRequest<'_>| Err("no agent in this test".to_owned())
}

/// A clock the test moves: waiting jumps to the time waited for, and each wait is kept.
#[derive(Clone)]
pub struct TestClock {
    pub now: Rc<RefCell<Timestamp>>,
    pub waits: Rc<RefCell<Vec<Timestamp>>>,
}

impl TestClock {
    pub fn at(text: &str) -> Self {
        Self {
            now: Rc::new(RefCell::new(text.parse().expect("a time"))),
            waits: Rc::default(),
        }
    }

    /// Moves the clock on.
    pub fn pass(&self, duration: SignedDuration) {
        let now = *self.now.borrow();
        *self.now.borrow_mut() = now + duration;
    }
}

impl Clock for TestClock {
    fn now(&self) -> Timestamp {
        *self.now.borrow()
    }

    fn wait_until(&mut self, at: Timestamp) {
        self.waits.borrow_mut().push(at);
        if at > *self.now.borrow() {
            *self.now.borrow_mut() = at;
        }
    }
}

/// When `text`, a date and time.
pub fn at(text: &str) -> Timestamp {
    text.parse().expect("a time")
}
