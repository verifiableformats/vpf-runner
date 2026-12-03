//! What a runner keeps of a run: each step's answers, each proof with its result, the steps skipped, and the
//! person's decisions.

use std::fs;
use std::path::{Path, PathBuf};

use jiff::Timestamp;
use jiff::tz::TimeZone;
use serde::Serialize;
use serde_json::{Value, json};

/// How a run ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// The last step passed.
    Done,
    /// The run stopped, for this reason.
    Stopped(String),
}

/// One proof asked, with its result.
#[derive(Clone, Debug, Serialize)]
pub struct ProofRecord {
    /// Who proved: `algorithm`, `agent` or `person`.
    pub by: &'static str,
    /// What was asked: the command, the needs, the check or the question, with references filled.
    pub asked: String,
    /// Whether it passed.
    pub passed: bool,
    /// The points against the work, when it did not pass.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub points: Option<String>,
}

/// One try at a step's work.
#[derive(Clone, Debug, Serialize)]
pub struct Attempt {
    /// Who did the work: `agent`, `algorithm`, `person` or `plan`.
    pub by: &'static str,
    /// What they answered.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub answer: Option<String>,
    /// The proofs asked, in order, up to the first that refused.
    pub proofs: Vec<ProofRecord>,
    /// The steps of the other plan, for a step by `plan`.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub steps: Vec<StepRecord>,
    /// The earlier steps a refusal sent the work back to, when it named some.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub back: Vec<String>,
}

impl Attempt {
    /// A try by `by`, with nothing done yet.
    pub fn by(by: &'static str) -> Self {
        Self {
            by,
            answer: None,
            proofs: Vec::new(),
            steps: Vec::new(),
            back: Vec::new(),
        }
    }
}

/// One item of a step done for each item.
#[derive(Clone, Debug, Serialize)]
pub struct ItemRecord {
    /// The item, as `{{item}}` names it.
    pub item: String,
    /// Its answer, once it passed.
    pub answer: Option<String>,
    /// Each try at its work.
    pub attempts: Vec<Attempt>,
}

/// One step of the run.
#[derive(Clone, Debug, Serialize)]
pub struct StepRecord {
    /// The step's id.
    pub id: String,
    /// Its answer, once it passed.
    pub answer: Option<String>,
    /// Whether it was skipped: its path was not taken, or the person went on without it.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub skipped: bool,
    /// Each try at its work. Work sent back to it adds more.
    pub attempts: Vec<Attempt>,
    /// Each item, for a step done for each item.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub items: Vec<ItemRecord>,
}

impl StepRecord {
    /// A step not started yet.
    pub fn new(id: &str) -> Self {
        Self {
            id: id.to_owned(),
            answer: None,
            skipped: false,
            attempts: Vec::new(),
            items: Vec::new(),
        }
    }
}

/// A question the person decided.
#[derive(Clone, Debug, Serialize)]
pub struct Decision {
    /// The step it was about.
    pub step: String,
    /// What they were asked.
    pub asked: String,
    /// What they answered: `yes`, `no`, the option they chose, or `none` when they did not answer.
    pub answer: String,
}

/// One run of a plan.
#[derive(Clone, Debug)]
pub struct Record {
    /// The plan's name, when it has one.
    pub plan: Option<String>,
    /// The plan's wish.
    pub wish: String,
    /// What the run was started with.
    pub asked: String,
    /// When it started.
    pub started: Timestamp,
    /// When it ended.
    pub ended: Timestamp,
    /// How it ended.
    pub outcome: Outcome,
    /// What the agents said it cost.
    pub cost: f64,
    /// Whether some agent did not say what it cost.
    pub cost_unmeasured: bool,
    /// Every step of the plan, in the order written.
    pub steps: Vec<StepRecord>,
    /// What the person decided.
    pub decisions: Vec<Decision>,
}

impl Record {
    /// The record as JSON.
    pub fn to_json(&self) -> Value {
        let (outcome, reason) = match &self.outcome {
            Outcome::Done => ("done", None),
            Outcome::Stopped(reason) => ("stopped", Some(reason)),
        };
        json!({
            "plan": self.plan,
            "wish": self.wish,
            "asked": self.asked,
            "started": self.started.to_string(),
            "ended": self.ended.to_string(),
            "outcome": outcome,
            "reason": reason,
            "cost": self.cost,
            "cost_unmeasured": self.cost_unmeasured,
            "steps": self.steps,
            "decisions": self.decisions,
        })
    }

    /// Writes the record in the folder's `.vpf/runs`.
    ///
    /// # Errors
    ///
    /// When the file cannot be written.
    pub fn keep(&self, folder: &Path) -> std::io::Result<PathBuf> {
        let runs = folder.join(".vpf").join("runs");
        fs::create_dir_all(&runs)?;
        let stamp = self.started.to_string().replace(':', "-");
        let name = self.plan.as_deref().unwrap_or("plan");
        let mut file = runs.join(format!("{stamp}-{name}.json"));
        let mut count = 1;
        while file.exists() {
            count += 1;
            file = runs.join(format!("{stamp}-{name}-{count}.json"));
        }
        let text = serde_json::to_string_pretty(&self.to_json()).unwrap_or_default();
        fs::write(&file, text + "\n")?;
        Ok(file)
    }
}

/// What the runs of a plan kept in the folder cost in the calendar month of `now`, where the runner runs.
pub fn spent_this_month(folder: &Path, plan: &str, now: Timestamp) -> f64 {
    let zone = TimeZone::system();
    let month = |at: Timestamp| {
        let date = at.to_zoned(zone.clone()).date();
        (date.year(), date.month())
    };
    let this = month(now);
    let Ok(read) = fs::read_dir(folder.join(".vpf").join("runs")) else {
        return 0.0;
    };
    read.filter_map(Result::ok)
        .filter_map(|entry| fs::read_to_string(entry.path()).ok())
        .filter_map(|text| serde_json::from_str::<Value>(&text).ok())
        .filter(|record| record["plan"] == plan)
        .filter(|record| {
            record["started"]
                .as_str()
                .and_then(|started| started.parse::<Timestamp>().ok())
                .is_some_and(|started| month(started) == this)
        })
        .filter_map(|record| record["cost"].as_f64())
        .sum()
}
