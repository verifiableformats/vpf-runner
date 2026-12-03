//! The reference runner of the Verifiable Plan Format (VPF).
//!
//! A [`Runner`] runs a checked plan in a folder: it starts each step when the steps it waits for are done and its
//! time has come, takes the path a choice gives, does a step for each item of a list, asks each step's proofs,
//! sends refused work back with the points against it, asks the person when work keeps being refused or a
//! deadline passes, keeps to the plan's limits, and keeps a [`Record`] of the run.

mod agent;
mod command;
mod fill;
mod folder;
pub mod needs;
mod person;
mod record;
mod run;
pub mod start;
mod time;

pub use agent::{Agent, AgentAnswer, AgentRequest, CommandAgent, Role};
pub use fill::{fill, names_asked};
pub use person::{Ask, Person, Terminal, Verdict};
pub use record::{Attempt, Decision, ItemRecord, Outcome, ProofRecord, Record, StepRecord};
pub use run::Runner;
pub use time::{Clock, Moment, SystemClock};
