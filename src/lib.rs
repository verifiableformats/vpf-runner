//! The reference runner of the Verifiable Plan Format (VPF).
//!
//! A [`Runner`] runs a checked plan in a folder: it starts each step when the steps it waits for are done and its
//! time has come, takes the path a choice gives, does a step for each item of a list, asks each step's proofs,
//! sends refused work back with the points against it, asks the person when work keeps being refused or a
//! deadline passes, keeps to the plan's limits, and keeps a [`Record`] of the run. A run that waits for people or
//! for a time holds nothing: it ends as [`Outcome::Waiting`], takes replies with [`Record::reply`] and new versions
//! of its plan with [`Record::change`], and goes on with [`Runner::resume`].

mod agent;
mod command;
mod fill;
mod folder;
mod journal;
pub mod needs;
mod person;
mod record;
mod run;
pub mod start;
mod time;

pub use agent::{Agent, AgentAnswer, AgentRequest, CommandAgent, Role};
pub use fill::{fill, names_asked};
pub use journal::Entry;
pub use person::{Ask, Person, Terminal, Verdict};
pub use record::{
    Attempt, Decision, ItemRecord, Outcome, ProofRecord, Record, Reply, StepRecord, Version, Wait,
    Waiting,
};
pub use run::Runner;
pub use time::{Clock, Moment, SystemClock};
