//! Agents: who does a step by `agent`, fixes a command's way, or proves another agent's work.

use std::fs;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

use serde::{Deserialize, Serialize};

use crate::command;

/// Why an agent is asked.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    /// To do a step's work.
    Work,
    /// To fix what stands in a command's way.
    Fix,
    /// To prove another agent's work, only reading.
    Judge,
}

impl Role {
    /// The role's name: `work`, `fix` or `judge`.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Work => "work",
            Self::Fix => "fix",
            Self::Judge => "judge",
        }
    }
}

/// What an agent is asked.
#[derive(Debug)]
pub struct AgentRequest<'a> {
    /// Why it is asked.
    pub role: Role,
    /// Everything it is told, in words.
    pub prompt: String,
    /// The named agent, when the plan names one.
    pub agent: Option<&'a str>,
    /// The model, when the plan names one.
    pub model: Option<&'a str>,
    /// The only kinds of tools it may use.
    pub tools: Vec<&'static str>,
    /// The folder it works in.
    pub folder: &'a Path,
    /// When the run's time is over, when it has a limit.
    pub deadline: Option<Instant>,
}

/// What an agent answered.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AgentAnswer {
    /// Its answer, in words.
    pub text: String,
    /// What the answer cost, when the agent says.
    pub cost: Option<f64>,
}

/// Who answers when an agent is asked. Steps that wait for none of each other ask at the same time, from more
/// than one thread.
pub trait Agent: Sync {
    /// Asks the agent.
    ///
    /// # Errors
    ///
    /// Why the agent could not answer. The run stops.
    fn ask(&self, request: &AgentRequest<'_>) -> Result<AgentAnswer, String>;
}

impl<F> Agent for F
where
    F: Fn(&AgentRequest<'_>) -> Result<AgentAnswer, String> + Sync,
{
    fn ask(&self, request: &AgentRequest<'_>) -> Result<AgentAnswer, String> {
        self(request)
    }
}

/// An agent reached through a command line.
///
/// The command runs in the folder with the prompt on its input, and its output is the answer. It is told
/// `VPF_ROLE` (`work`, `fix` or `judge`), `VPF_AGENT`, `VPF_MODEL`, `VPF_TOOLS` (the kinds of tools it may use,
/// joined by commas), `VPF_FOLDER`, and `VPF_COST_FILE`, a file where it may write what each answer cost, one
/// number per line.
#[derive(Clone, Debug)]
pub struct CommandAgent {
    line: String,
}

impl CommandAgent {
    /// An agent reached through this command line.
    pub fn new(line: impl Into<String>) -> Self {
        Self { line: line.into() }
    }
}

static ASKED: AtomicU64 = AtomicU64::new(0);

impl Agent for CommandAgent {
    fn ask(&self, request: &AgentRequest<'_>) -> Result<AgentAnswer, String> {
        let cost_file = std::env::temp_dir().join(format!(
            "vpf-cost-{}-{}",
            std::process::id(),
            ASKED.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = fs::remove_file(&cost_file);
        let variables = [
            ("VPF_ROLE", request.role.as_str().to_owned()),
            ("VPF_AGENT", request.agent.unwrap_or_default().to_owned()),
            ("VPF_MODEL", request.model.unwrap_or_default().to_owned()),
            ("VPF_TOOLS", request.tools.join(",")),
            ("VPF_FOLDER", request.folder.display().to_string()),
            ("VPF_COST_FILE", cost_file.display().to_string()),
        ];
        let ended = command::run(
            &self.line,
            request.folder,
            &variables,
            &request.prompt,
            request.deadline,
        )
        .map_err(|command::TimeOver| {
            "the run's time was over before the agent answered".to_owned()
        })?;
        let cost = fs::read_to_string(&cost_file).ok().map(|text| {
            text.lines()
                .filter_map(|line| line.trim().parse::<f64>().ok())
                .sum()
        });
        let _ = fs::remove_file(&cost_file);
        if ended.passed {
            Ok(AgentAnswer {
                text: ended.out.trim().to_owned(),
                cost,
            })
        } else {
            Err(format!("the agent command failed: {}", ended.said()))
        }
    }
}
