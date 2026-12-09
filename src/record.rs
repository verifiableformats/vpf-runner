//! What a runner keeps of a run: each step's answers, each proof with its result, the steps skipped, the
//! person's decisions, each version of the plan, and what the run waits for, so it can go on later.

use std::fs;
use std::path::{Path, PathBuf};

use jiff::Timestamp;
use jiff::tz::TimeZone;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use vpf::{Plan, Step};

use crate::journal::Entry;
use crate::person::Ask;

/// How a run ended, or where it stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// The last step passed.
    Done,
    /// The run stopped, for this reason.
    Stopped(String),
    /// The run waits, holding nothing, for these answers and times. It goes on with [`crate::Runner::resume`].
    Waiting(Vec<Waiting>),
}

/// One thing a waiting run waits for.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Waiting {
    /// The step that waits.
    pub step: String,
    /// What names the answer in the run, to give it with [`Record::reply`].
    pub key: String,
    /// What it waits for.
    pub wait: Wait,
}

/// What a step waits for.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Wait {
    /// A text: a person's step, or a name the plan's reference did not give.
    Answer(Ask),
    /// A person's approval of the work: yes, or no with the points against it.
    Approval(Ask),
    /// Yes or no.
    Decision(String),
    /// One of the options.
    Choice {
        /// The question.
        question: String,
        /// The options, in order.
        options: Vec<String>,
    },
    /// A time: the step may not start before it.
    Time(Timestamp),
}

/// A person's reply to what a run waits for.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Reply {
    /// A text, for [`Wait::Answer`].
    Text(String),
    /// Yes, for [`Wait::Approval`] or [`Wait::Decision`].
    Yes,
    /// No, for [`Wait::Approval`] or [`Wait::Decision`].
    No {
        /// The points against the work.
        points: String,
        /// The earlier steps the work goes back to, among those offered.
        back: Vec<String>,
    },
    /// The option chosen, counted from 0, for [`Wait::Choice`].
    Option(usize),
}

/// One version of the plan a run followed.
#[derive(Clone, Debug, PartialEq)]
pub struct Version {
    /// The plan.
    pub plan: Plan,
    /// Who approved it, for a version taken during the run.
    pub approved_by: Option<String>,
    /// The first step it was followed from, the first that had not ended.
    pub from: Option<String>,
    /// When it was taken.
    pub at: Timestamp,
}

/// One proof asked, with its result. A skipped proof is kept without `passed`, since it neither passed nor refused.
#[derive(Clone, Debug, Deserialize)]
pub struct ProofRecord {
    /// Who proved: `algorithm`, `agent` or `person`.
    pub by: String,
    /// What was asked: the command, the needs, the check or the question, with references filled.
    pub asked: String,
    /// Whether it passed. `false` for a skipped proof.
    #[serde(default)]
    pub passed: bool,
    /// The points against the work, when it did not pass.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub points: Option<String>,
    /// Whether it was skipped: it is for another answer of a choice, so it was not asked and did not refuse.
    #[serde(default)]
    pub skipped: bool,
    /// Why it was skipped: the answer it is for, and the answer given.
    #[serde(default)]
    pub reason: Option<String>,
    /// Who approved or refused, for a proof by a person, when they said who they are.
    #[serde(default)]
    pub answered_by: Option<String>,
}

impl Serialize for ProofRecord {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeMap;
        let mut map = serializer.serialize_map(None)?;
        map.serialize_entry("by", &self.by)?;
        map.serialize_entry("asked", &self.asked)?;
        if self.skipped {
            map.serialize_entry("skipped", &true)?;
        } else {
            map.serialize_entry("passed", &self.passed)?;
        }
        if let Some(points) = &self.points {
            map.serialize_entry("points", points)?;
        }
        if let Some(reason) = &self.reason {
            map.serialize_entry("reason", reason)?;
        }
        if let Some(answered_by) = &self.answered_by {
            map.serialize_entry("answered_by", answered_by)?;
        }
        map.end()
    }
}

/// One try at a step's work.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Attempt {
    /// Who did the work: `agent`, `algorithm`, `person` or `plan`.
    pub by: String,
    /// What they answered.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub answer: Option<String>,
    /// Who answered, for a step by a person, when they said who they are.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub answered_by: Option<String>,
    /// The proofs asked, in order, up to the first that refused.
    pub proofs: Vec<ProofRecord>,
    /// The steps of the other plan, for a step by `plan`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub steps: Vec<StepRecord>,
    /// The earlier steps a refusal sent the work back to, when it named some.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub back: Vec<String>,
    /// Why the work failed before any proof was asked: its agent ended with an error, or it cannot be undone and
    /// was not done when the run stopped.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failed: Option<String>,
    /// The conversation the agent did the work in, when it said.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub conversation: Option<String>,
    /// The files added, changed or removed in the folder from when the work began to when it ended, in order,
    /// when the runner saw both. Work done at the same time by other steps shows here too.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub changed: Vec<String>,
}

impl Attempt {
    /// A try by `by`, with nothing done yet.
    pub fn by(by: &str) -> Self {
        Self {
            by: by.to_owned(),
            answer: None,
            answered_by: None,
            proofs: Vec::new(),
            steps: Vec::new(),
            back: Vec::new(),
            failed: None,
            conversation: None,
            changed: Vec::new(),
        }
    }
}

/// One item of a step done for each item.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ItemRecord {
    /// The item, as `{{item}}` names it.
    pub item: String,
    /// Its answer, once it passed.
    pub answer: Option<String>,
    /// Each try at its work.
    pub attempts: Vec<Attempt>,
}

/// One step of the run.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct StepRecord {
    /// The step's id.
    pub id: String,
    /// Its answer, once it passed.
    pub answer: Option<String>,
    /// Whether it was skipped: its path was not taken, or the person went on without it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub skipped: bool,
    /// Whether it has ended, passed or skipped, and is not to be done again.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub ended: bool,
    /// Each try at its work. Work sent back to it adds more.
    pub attempts: Vec<Attempt>,
    /// Each item, for a step done for each item.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub items: Vec<ItemRecord>,
}

impl StepRecord {
    /// A step not started yet.
    pub fn new(id: &str) -> Self {
        Self {
            id: id.to_owned(),
            answer: None,
            skipped: false,
            ended: false,
            attempts: Vec::new(),
            items: Vec::new(),
        }
    }

    /// Whether its work has started.
    pub fn started(&self) -> bool {
        !self.attempts.is_empty() || !self.items.is_empty()
    }
}

/// A question the person decided.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Decision {
    /// The step it was about.
    pub step: String,
    /// What they were asked.
    pub asked: String,
    /// What they answered: `yes`, `no`, the option they chose, or `none`.
    pub answer: String,
    /// Who answered, when someone answered from elsewhere and said who they are.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub by: Option<String>,
}

/// One run of a plan.
#[derive(Clone, Debug)]
pub struct Record {
    /// What names the run: when it started and the plan's name. Its file in `.vpf/runs` is `{id}.json`.
    pub id: String,
    /// The plan's name, when it has one.
    pub plan: Option<String>,
    /// The plan's wish.
    pub wish: String,
    /// What the run was started with.
    pub asked: String,
    /// When it started.
    pub started: Timestamp,
    /// When it ended, or last stopped to wait.
    pub ended: Timestamp,
    /// How it ended, or what it waits for.
    pub outcome: Outcome,
    /// What the agents said it cost.
    pub cost: f64,
    /// Whether some agent did not say what it cost.
    pub cost_unmeasured: bool,
    /// Every step of the plan, in the order written.
    pub steps: Vec<StepRecord>,
    /// What the person decided.
    pub decisions: Vec<Decision>,
    /// Each version of the plan the run followed, the first first.
    pub versions: Vec<Version>,
    /// Everything the run was given from outside it, by agents, commands, people and the clock, so that it can go
    /// on from where it stands without asking any of it again.
    pub journal: Vec<Entry>,
}

/// A record as kept in its file.
#[derive(Deserialize)]
struct Kept {
    #[serde(default)]
    id: String,
    plan: Option<String>,
    wish: String,
    asked: String,
    started: Timestamp,
    ended: Timestamp,
    outcome: String,
    #[serde(default)]
    reason: Option<String>,
    #[serde(default)]
    waiting: Option<Vec<Waiting>>,
    cost: f64,
    cost_unmeasured: bool,
    steps: Vec<StepRecord>,
    decisions: Vec<Decision>,
    #[serde(default)]
    versions: Vec<KeptVersion>,
    #[serde(default)]
    journal: Vec<Entry>,
}

#[derive(Deserialize)]
struct KeptVersion {
    plan: Value,
    approved_by: Option<String>,
    from: Option<String>,
    at: Timestamp,
}

impl Record {
    /// The record as JSON.
    pub fn to_json(&self) -> Value {
        let (outcome, reason, waiting) = match &self.outcome {
            Outcome::Done => ("done", None, None),
            Outcome::Stopped(reason) => ("stopped", Some(reason), None),
            Outcome::Waiting(waiting) => ("waiting", None, Some(waiting)),
        };
        let versions: Vec<Value> = self
            .versions
            .iter()
            .map(|version| {
                json!({
                    "plan": version.plan,
                    "approved_by": version.approved_by,
                    "from": version.from,
                    "at": version.at,
                })
            })
            .collect();
        json!({
            "id": self.id,
            "plan": self.plan,
            "wish": self.wish,
            "asked": self.asked,
            "started": self.started.to_string(),
            "ended": self.ended.to_string(),
            "outcome": outcome,
            "reason": reason,
            "waiting": waiting,
            "cost": self.cost,
            "cost_unmeasured": self.cost_unmeasured,
            "steps": self.steps,
            "decisions": self.decisions,
            "versions": versions,
            "journal": self.journal,
        })
    }

    /// Reads a record kept in a file.
    ///
    /// # Errors
    ///
    /// When the file cannot be read, or does not hold a record.
    pub fn load(file: &Path) -> Result<Self, String> {
        let text = fs::read_to_string(file)
            .map_err(|error| format!("cannot read {}: {error}", file.display()))?;
        let kept: Kept = serde_json::from_str(&text)
            .map_err(|error| format!("{} does not hold a run: {error}", file.display()))?;
        let outcome = match kept.outcome.as_str() {
            "done" => Outcome::Done,
            "waiting" => Outcome::Waiting(kept.waiting.unwrap_or_default()),
            _ => Outcome::Stopped(kept.reason.unwrap_or_default()),
        };
        let mut versions = Vec::new();
        for version in kept.versions {
            let report = vpf::check(&version.plan.to_string());
            let plan = report
                .plan
                .filter(|_| report.problems.is_empty())
                .ok_or_else(|| format!("{} holds a plan with problems", file.display()))?;
            versions.push(Version {
                plan,
                approved_by: version.approved_by,
                from: version.from,
                at: version.at,
            });
        }
        let id = if kept.id.is_empty() {
            file.file_stem()
                .and_then(|stem| stem.to_str())
                .unwrap_or_default()
                .to_owned()
        } else {
            kept.id
        };
        Ok(Self {
            id,
            plan: kept.plan,
            wish: kept.wish,
            asked: kept.asked,
            started: kept.started,
            ended: kept.ended,
            outcome,
            cost: kept.cost,
            cost_unmeasured: kept.cost_unmeasured,
            steps: kept.steps,
            decisions: kept.decisions,
            versions,
            journal: kept.journal,
        })
    }

    /// The processes that still work for the run, from a runner that stopped while they worked: the agents and
    /// commands it kept in the folder that have not ended.
    pub fn still_working(&self, folder: &Path) -> Vec<u32> {
        self.kept_work(folder)
            .into_iter()
            .filter_map(|(pid, running)| running.then_some(pid))
            .collect()
    }

    /// The processes of agents and commands kept in the folder for the run that stopped without ending, as when the
    /// computer went down: going on does that work again, asking first when it cannot be undone.
    pub fn stopped_working(&self, folder: &Path) -> Vec<u32> {
        self.kept_work(folder)
            .into_iter()
            .filter_map(|(pid, running)| (!running).then_some(pid))
            .collect()
    }

    /// Each process kept in the folder for the run that has not ended by itself, and whether it still runs.
    fn kept_work(&self, folder: &Path) -> Vec<(u32, bool)> {
        let Ok(read) = fs::read_dir(runs(folder).join(format!("{}.out", self.id))) else {
            return Vec::new();
        };
        let mut work: Vec<(u32, bool)> = read
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .filter(|dir| crate::command::kept(dir).is_none())
            .filter_map(|dir| {
                let pid = fs::read_to_string(dir.join("pid"))
                    .ok()?
                    .trim()
                    .parse()
                    .ok()?;
                Some((pid, crate::command::alive(pid)))
            })
            .collect();
        work.sort_unstable();
        work
    }

    /// Where the record is kept in the folder.
    pub fn file(&self, folder: &Path) -> PathBuf {
        runs(folder).join(format!("{}.json", self.id))
    }

    /// Writes the record in the folder's `.vpf/runs`, in place of what it kept of the run before.
    ///
    /// # Errors
    ///
    /// When the file cannot be written.
    pub fn keep(&self, folder: &Path) -> std::io::Result<PathBuf> {
        fs::create_dir_all(runs(folder))?;
        let file = self.file(folder);
        let text = serde_json::to_string_pretty(&self.to_json()).unwrap_or_default();
        fs::write(&file, text + "\n")?;
        Ok(file)
    }

    /// Adds entries a [`Keeper`](crate::Keeper) was handed to the run's journal, in order: an entry under a key
    /// the journal holds takes the place of the one there. A run that stopped in the middle is rebuilt this way
    /// from the record it began with, and goes on without asking any of them again.
    pub fn add_entries(&mut self, entries: impl IntoIterator<Item = Entry>) {
        let mut places: std::collections::HashMap<String, usize> = self
            .journal
            .iter()
            .enumerate()
            .map(|(place, entry)| (entry.key.clone(), place))
            .collect();
        for entry in entries {
            if let Some(&place) = places.get(&entry.key) {
                self.journal[place] = entry;
            } else {
                places.insert(entry.key.clone(), self.journal.len());
                self.journal.push(entry);
            }
        }
    }

    /// Gives a waiting run the reply to what it waits for under `key`, from `by` when they say who they are. The
    /// run goes on with it when it is resumed.
    ///
    /// # Errors
    ///
    /// When the run does not wait for `key`, the reply does not fit what is asked, or the question is for named
    /// people and `by` is not one of them.
    pub fn reply(&mut self, key: &str, reply: Reply, by: Option<&str>) -> Result<(), String> {
        let Outcome::Waiting(waiting) = &mut self.outcome else {
            return Err(format!("the run {} waits for nothing", self.id));
        };
        let place = waiting
            .iter()
            .position(|waiting| waiting.key == key)
            .ok_or_else(|| format!("the run {} does not wait for {key}", self.id))?;
        fits(&waiting[place].wait, &reply, by)?;
        waiting.remove(place);
        self.journal.push(Entry {
            key: key.to_owned(),
            at: Timestamp::now(),
            by: by.map(str::to_owned),
            value: serde_json::to_value(reply).unwrap_or_default(),
        });
        Ok(())
    }

    /// Takes a new version of the plan for a waiting run, approved by `approved_by`: the run goes on with it from
    /// where it stands when it is resumed.
    ///
    /// # Errors
    ///
    /// When the run does not wait, no one approved, the plan has problems, a step that ended is not in it as it
    /// was, or a step that started is not in it with the same `id`, `by` and `do`.
    pub fn change(&mut self, plan: &Plan, approved_by: &str, at: Timestamp) -> Result<(), String> {
        if !matches!(self.outcome, Outcome::Waiting(_)) {
            return Err(format!(
                "the run {} does not wait, so its plan cannot change",
                self.id
            ));
        }
        let approved_by = approved_by.trim();
        if approved_by.is_empty() {
            return Err("a new version of the plan needs the person's approval".to_owned());
        }
        let report = vpf::check(&serde_json::to_string(plan).unwrap_or_default());
        if !report.problems.is_empty() {
            let problems: Vec<String> = report.problems.iter().map(ToString::to_string).collect();
            return Err(format!(
                "the new version has problems: {}",
                problems.join("; ")
            ));
        }
        let old = self
            .versions
            .last()
            .ok_or_else(|| format!("the run {} keeps no plan", self.id))?;
        for (step, record) in old.plan.steps.iter().zip(&self.steps) {
            let new = plan.steps.iter().find(|new| new.id == step.id);
            if record.ended && new != Some(step) {
                return Err(format!(
                    "the step {} has ended, so it must stay as it was",
                    step.id
                ));
            }
            if record.started()
                && !new.is_some_and(|new| new.by == step.by && new.what == step.what)
            {
                return Err(format!(
                    "the step {} has started, so it must keep its id, by and do",
                    step.id
                ));
            }
            if record.started() && step.irreversible() && !new.is_some_and(Step::irreversible) {
                return Err(format!(
                    "the step {} has started and cannot be undone, so it stays so",
                    step.id
                ));
            }
        }
        let ended: Vec<&str> = self
            .steps
            .iter()
            .filter(|record| record.ended)
            .map(|record| record.id.as_str())
            .collect();
        let from = plan
            .steps
            .iter()
            .find(|step| !ended.contains(&step.id.as_str()))
            .map(|step| step.id.clone());
        self.wish = crate::fill::fill(
            &plan.wish,
            &std::collections::HashMap::from([("asked".to_owned(), self.asked.clone())]),
        );
        self.versions.push(Version {
            plan: plan.clone(),
            approved_by: Some(approved_by.to_owned()),
            from,
            at,
        });
        Ok(())
    }
}

/// Whether a reply fits what is waited for, and comes from someone it is for.
fn fits(wait: &Wait, reply: &Reply, by: Option<&str>) -> Result<(), String> {
    let ask = match wait {
        Wait::Answer(ask) | Wait::Approval(ask) => Some(ask),
        _ => None,
    };
    if let Some(ask) = ask.filter(|ask| !ask.people.is_empty()) {
        if !by.is_some_and(|by| ask.people.iter().any(|person| person == by)) {
            return Err(format!(
                "only {} may answer this; say who answers",
                ask.people.join(" or ")
            ));
        }
    }
    match (wait, reply) {
        (Wait::Answer(ask), Reply::Text(text)) => {
            if ask.choices.is_empty() || ask.choices.iter().any(|choice| choice == text.trim()) {
                Ok(())
            } else {
                Err(format!(
                    "the answer must be one of: {}",
                    ask.choices.join(", ")
                ))
            }
        }
        (Wait::Approval(ask), Reply::No { back, .. }) => {
            match back.iter().find(|id| !ask.back_to.contains(id)) {
                Some(id) => Err(format!(
                    "the work may not go back to {id}; it may go back to: {}",
                    ask.back_to.join(", ")
                )),
                None => Ok(()),
            }
        }
        (Wait::Approval(_) | Wait::Decision(_), Reply::Yes)
        | (Wait::Decision(_), Reply::No { .. }) => Ok(()),
        (Wait::Choice { options, .. }, Reply::Option(chosen)) if *chosen < options.len() => Ok(()),
        (Wait::Time(at), _) => Err(format!("this waits for a time, {at}, not for an answer")),
        _ => Err("the reply does not fit what is asked".to_owned()),
    }
}

/// Where a folder keeps its runs.
pub fn runs(folder: &Path) -> PathBuf {
    folder.join(".vpf").join("runs")
}

/// What the runs of a plan kept in the folder cost in the calendar month of `now`, where the runner runs.
pub fn spent_this_month(folder: &Path, plan: &str, now: Timestamp) -> f64 {
    let zone = TimeZone::system();
    let month = |at: Timestamp| {
        let date = at.to_zoned(zone.clone()).date();
        (date.year(), date.month())
    };
    let this = month(now);
    let Ok(read) = fs::read_dir(runs(folder)) else {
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
