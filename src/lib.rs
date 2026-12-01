//! The reference runner of the Verifiable Plan Format (VPF).
//!
//! A [`Runner`] runs a checked plan in a folder: it does the steps in order, asks each step's proofs, sends
//! refused work back with the points against it, asks the person when work keeps being refused, keeps to the
//! plan's limits, and keeps a [`Record`] of the run.

mod agent;
mod command;
mod fill;
mod folder;
pub mod needs;
mod person;
mod record;
mod run;
pub mod start;

pub use agent::{Agent, AgentAnswer, AgentRequest, CommandAgent, Role};
pub use fill::{fill, names_asked};
pub use person::{Person, Terminal, Verdict};
pub use record::{Attempt, Decision, Outcome, ProofRecord, Record, StepRecord};
pub use run::Runner;
