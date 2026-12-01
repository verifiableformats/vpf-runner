//! A run: the steps in order, each proven before the next starts.

use std::collections::HashMap;
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use jiff::Timestamp;
use vpf::{By, OnFail, Plan, Proof, Prover, Step, Tool};

use crate::agent::{Agent, AgentRequest, Role};
use crate::command::{self, TimeOver};
use crate::fill::fill;
use crate::folder;
use crate::needs::{describe, meets};
use crate::person::{Person, Verdict};
use crate::record::{
    Attempt, Decision, Outcome, ProofRecord, Record, StepRecord, spent_this_month,
};

const ALL_TOOLS: [&str; 5] = ["read", "write", "commands", "internet", "screen"];

fn tool_name(tool: Tool) -> &'static str {
    match tool {
        Tool::Read => "read",
        Tool::Write => "write",
        Tool::Commands => "commands",
        Tool::Internet => "internet",
        Tool::Screen => "screen",
    }
}

fn by_name(by: By) -> &'static str {
    match by {
        By::Agent => "agent",
        By::Algorithm => "algorithm",
        By::Person => "person",
        By::Plan => "plan",
    }
}

fn prover_name(by: Prover) -> &'static str {
    match by {
        Prover::Algorithm => "algorithm",
        Prover::Agent => "agent",
        Prover::Person => "person",
    }
}

/// Why a run stops.
type Stop = String;

/// Runs plans in a folder, with an agent and a person.
pub struct Runner<'a> {
    folder: PathBuf,
    plans: PathBuf,
    agent: &'a mut dyn Agent,
    person: &'a mut dyn Person,
    time_cap: Option<Duration>,
    name: Option<String>,
    // What one run has used so far.
    deadline: Instant,
    minutes: u32,
    repeats: u32,
    cost: f64,
    cost_limit: Option<f64>,
    unmeasured: bool,
    told_unmeasured: bool,
    decisions: Vec<Decision>,
    stack: Vec<String>,
    header: String,
}

impl<'a> Runner<'a> {
    /// A runner for plans that work in `folder`, finding other plans by name in the same folder.
    pub fn new(folder: &Path, agent: &'a mut dyn Agent, person: &'a mut dyn Person) -> Self {
        Self {
            folder: folder.to_owned(),
            plans: folder.to_owned(),
            agent,
            person,
            time_cap: None,
            name: None,
            deadline: Instant::now(),
            minutes: 60,
            repeats: 3,
            cost: 0.0,
            cost_limit: None,
            unmeasured: false,
            told_unmeasured: false,
            decisions: Vec::new(),
            stack: Vec::new(),
            header: String::new(),
        }
    }

    /// Finds the plans that steps name in this folder, `name.vpf.json`.
    pub fn plans_in(&mut self, plans: &Path) -> &mut Self {
        plans.clone_into(&mut self.plans);
        self
    }

    /// Ends each run within this time, even when its plan allows more.
    pub fn time_limit(&mut self, limit: Duration) -> &mut Self {
        self.time_cap = Some(limit);
        self
    }

    /// Keeps a record of each run in the folder's `.vpf/runs`, under the plan's name, and keeps to the plan's
    /// `limits.month` across them.
    pub fn keep_records(&mut self, name: &str) -> &mut Self {
        self.name = Some(name.to_owned());
        self
    }

    /// Runs a plan that has no problems, started with `asked`.
    pub fn run(&mut self, plan: &Plan, asked: &str) -> Record {
        let started = Timestamp::now();
        let limits = plan.limits();
        self.minutes = limits.minutes.unwrap_or(60);
        let mut time = Duration::from_secs(u64::from(self.minutes) * 60);
        if let Some(cap) = self.time_cap {
            time = time.min(cap);
        }
        self.deadline = Instant::now() + time;
        self.repeats = limits.repeats.unwrap_or(3).max(1);
        self.cost = 0.0;
        self.cost_limit = limits.cost;
        self.unmeasured = false;
        self.told_unmeasured = false;
        self.decisions = Vec::new();
        self.stack = self.name.iter().cloned().collect();

        let spent = match (&self.name, limits.month) {
            (Some(name), Some(_)) => spent_this_month(&self.folder, name, started),
            _ => 0.0,
        };
        let mut steps = Vec::new();
        let ended = match limits.month {
            Some(month) if spent >= month => Err(format!(
                "this month's runs of the plan have spent {spent}, which reaches its limit of {month} for the month"
            )),
            _ => self.steps(plan, asked, &mut steps),
        };
        let outcome = match ended {
            Ok(_) => Outcome::Done,
            Err(reason) => Outcome::Stopped(reason),
        };
        let record = Record {
            plan: self.name.clone(),
            wish: plan.wish.clone(),
            asked: asked.to_owned(),
            started,
            ended: Timestamp::now(),
            outcome,
            cost: self.cost,
            cost_unmeasured: self.unmeasured,
            steps,
            decisions: std::mem::take(&mut self.decisions),
        };
        if self.name.is_some() {
            if let Err(error) = record.keep(&self.folder) {
                self.person.tell(&format!(
                    "The record of this run could not be kept: {error}"
                ));
            }
            if let Some(month) = limits.month {
                let total = spent + record.cost;
                if total >= month * 0.8 {
                    self.person.tell(&format!(
                        "The runs of this plan have spent {total} of its {month} for the month: four fifths or more."
                    ));
                }
            }
        }
        record
    }

    /// Runs the steps of a plan in order. The answer of the last step when they all pass.
    fn steps(
        &mut self,
        plan: &Plan,
        asked: &str,
        records: &mut Vec<StepRecord>,
    ) -> Result<String, Stop> {
        let mut answers = HashMap::from([("asked".to_owned(), asked.to_owned())]);
        let mut last = String::new();
        for (number, step) in plan.steps.iter().enumerate() {
            let header = format!(
                "Step {} · {}: {}",
                number + 1,
                step.id,
                fill(&step.what, &answers)
            );
            // A person's step is its own question, so it is not told twice.
            if step.by == By::Person {
                self.header = header;
            } else {
                self.person.tell(&header);
            }
            let mut record = StepRecord {
                id: step.id.clone(),
                answer: None,
                attempts: Vec::new(),
            };
            let result = self.step(plan, step, &answers, &mut record);
            records.push(record);
            last = result?;
            answers.insert(step.id.clone(), last.clone());
        }
        Ok(last)
    }

    fn within_limits(&self) -> Result<(), Stop> {
        if Instant::now() >= self.deadline {
            return Err(self.time_over());
        }
        match self.cost_limit {
            Some(limit) if self.cost >= limit => Err(format!(
                "the run has cost {}, which reaches its limit of {limit}",
                self.cost
            )),
            _ => Ok(()),
        }
    }

    fn time_over(&self) -> Stop {
        format!(
            "the run reached its time limit of {} minutes, or the runner's own",
            self.minutes
        )
    }

    /// Does one step until its proofs pass, or the run stops.
    fn step(
        &mut self,
        plan: &Plan,
        step: &Step,
        answers: &HashMap<String, String>,
        record: &mut StepRecord,
    ) -> Result<String, Stop> {
        let mut refused = 0;
        let mut last: Option<(String, String)> = None;
        let mut fixing: Option<String> = None;
        loop {
            self.within_limits()?;
            let mut attempt = Attempt {
                by: by_name(step.by),
                answer: None,
                proofs: Vec::new(),
                steps: Vec::new(),
            };
            let work = self.work(
                plan,
                step,
                answers,
                last.as_ref(),
                fixing.as_deref(),
                &mut attempt,
            );
            let answer = match work {
                Ok(answer) => answer,
                Err(reason) => {
                    record.attempts.push(attempt);
                    return Err(reason);
                }
            };
            let mut points = attempt
                .proofs
                .iter()
                .find(|proof| !proof.passed)
                .and_then(|proof| proof.points.clone());
            if points.is_none() {
                let mut own = answers.clone();
                own.insert(step.id.clone(), answer.clone());
                for proof in step.proofs() {
                    let proved = self.prove(plan, step, proof, &own, &answer);
                    let proved = match proved {
                        Ok(proved) => proved,
                        Err(reason) => {
                            record.attempts.push(attempt);
                            return Err(reason);
                        }
                    };
                    let passed = proved.passed;
                    let against = proved.points.clone();
                    attempt.proofs.push(proved);
                    if !passed {
                        points = Some(against.unwrap_or_default());
                        break;
                    }
                }
            }
            record.attempts.push(attempt);
            let Some(points) = points else {
                record.answer = Some(answer.clone());
                return Ok(answer);
            };

            self.person.tell(&format!("Refused: {points}"));
            refused += 1;
            if step.by == By::Algorithm && step.on_fail == Some(OnFail::Agent) {
                fixing = Some(points.clone());
            }
            last = Some((answer, points.clone()));
            if refused >= self.repeats {
                let asked = format!(
                    "The step {} was refused {refused} times. The last points against it: {points}\nGo on?",
                    step.id
                );
                let decided = self.person.decide(&asked);
                self.decisions.push(Decision {
                    step: step.id.clone(),
                    asked,
                    answer: match decided {
                        Some(true) => "yes",
                        Some(false) => "no",
                        None => "none",
                    }
                    .to_owned(),
                });
                if decided != Some(true) {
                    return Err(format!(
                        "the person did not go on after the step {} was refused {refused} times",
                        step.id
                    ));
                }
                refused = 0;
            }
        }
    }

    /// Does the work of one attempt. For an algorithm, the command is recorded as the attempt's first proof.
    fn work(
        &mut self,
        plan: &Plan,
        step: &Step,
        answers: &HashMap<String, String>,
        last: Option<&(String, String)>,
        fixing: Option<&str>,
        attempt: &mut Attempt,
    ) -> Result<String, Stop> {
        match step.by {
            By::Agent => {
                let prompt = work_prompt(plan, step, answers, last);
                let tools: Vec<&'static str> = match &step.tools {
                    Some(tools) => tools.iter().copied().map(tool_name).collect(),
                    None => ALL_TOOLS.to_vec(),
                };
                let may_write = tools.contains(&"write");
                let answer = self.ask(
                    Role::Work,
                    prompt,
                    step.agent.as_deref(),
                    step.model.as_deref(),
                    tools,
                    (!may_write).then(|| {
                        format!(
                            "the agent of the step {} changed the folder, but its step does not give it write",
                            step.id
                        )
                    }),
                )?;
                attempt.answer = Some(answer.clone());
                Ok(answer)
            }
            By::Person => {
                let answer = self
                    .person
                    .answer(&std::mem::take(&mut self.header))
                    .ok_or_else(|| format!("the person did not answer the step {}", step.id))?;
                attempt.answer = Some(answer.clone());
                Ok(answer)
            }
            By::Plan => {
                let answer = self.other_plan(step, answers, attempt)?;
                attempt.answer = Some(answer.clone());
                Ok(answer)
            }
            By::Algorithm => {
                let line = fill(step.run.as_deref().unwrap_or_default(), answers);
                if let Some(points) = fixing {
                    attempt.by = "agent";
                    let prompt = fix_prompt(plan, step, &line, points);
                    let fixed =
                        self.ask(Role::Fix, prompt, None, None, ALL_TOOLS.to_vec(), None)?;
                    attempt.answer = Some(fixed);
                }
                let ended = self.command(&line)?;
                attempt.proofs.push(ProofRecord {
                    by: "algorithm",
                    asked: line,
                    passed: ended.passed,
                    points: (!ended.passed).then(|| ended.said()),
                });
                if fixing.is_none() {
                    attempt.answer = Some(ended.out.trim().to_owned());
                }
                Ok(ended.out.trim().to_owned())
            }
        }
    }

    fn command(&self, line: &str) -> Result<command::Ended, Stop> {
        command::run(line, &self.folder, &[], "", self.deadline)
            .map_err(|TimeOver| self.time_over())
    }

    /// Asks the agent. With `guard`, the agent may not change the folder, and the run stops with `guard` if it does.
    fn ask(
        &mut self,
        role: Role,
        prompt: String,
        agent: Option<&str>,
        model: Option<&str>,
        tools: Vec<&'static str>,
        guard: Option<String>,
    ) -> Result<String, Stop> {
        let before = guard.as_ref().map(|_| folder::digest(&self.folder));
        let request = AgentRequest {
            role,
            prompt,
            agent,
            model,
            tools,
            folder: &self.folder,
            deadline: self.deadline,
        };
        let answer = self.agent.ask(&request);
        if Instant::now() >= self.deadline {
            return Err(self.time_over());
        }
        let answer = answer?;
        if let (Some(before), Some(guard)) = (before, guard) {
            if folder::digest(&self.folder) != before {
                return Err(guard);
            }
        }
        if let Some(cost) = answer.cost {
            self.cost += cost;
        } else {
            self.unmeasured = true;
            if self.cost_limit.is_some() && !self.told_unmeasured {
                self.told_unmeasured = true;
                self.person.tell(
                    "The agent did not say what it cost, so this run's cost is not measured against its limit.",
                );
            }
        }
        Ok(answer.text)
    }

    /// Asks one proof of the work.
    fn prove(
        &mut self,
        plan: &Plan,
        step: &Step,
        proof: &Proof,
        answers: &HashMap<String, String>,
        answer: &str,
    ) -> Result<ProofRecord, Stop> {
        let by = prover_name(proof.by);
        let result = |asked: String, points: Option<String>| ProofRecord {
            by,
            asked,
            passed: points.is_none(),
            points,
        };
        match proof.by {
            Prover::Algorithm => {
                if let Some(run) = &proof.run {
                    let line = fill(run, answers);
                    let ended = self.command(&line)?;
                    let points = (!ended.passed).then(|| ended.said());
                    Ok(result(line, points))
                } else {
                    let needs: Vec<vpf::Need> = proof
                        .needs()
                        .iter()
                        .map(|need| fill_need(need, answers))
                        .collect();
                    let asked = needs.iter().map(describe).collect::<Vec<_>>().join("; ");
                    let missing: Vec<String> = needs
                        .iter()
                        .filter_map(|need| meets(&self.folder, need).err())
                        .collect();
                    let points = (!missing.is_empty()).then(|| missing.join("\n"));
                    Ok(result(asked, points))
                }
            }
            Prover::Agent => {
                let check = fill(proof.check.as_deref().unwrap_or_default(), answers);
                let prompt = judge_prompt(plan, step, answers, answer, &check);
                let said = self.ask(
                    Role::Judge,
                    prompt,
                    proof.agent.as_deref(),
                    proof.model.as_deref(),
                    vec!["read"],
                    Some(format!(
                        "the agent that proved the step {} changed the folder, but it may only read",
                        step.id
                    )),
                )?;
                Ok(result(check, verdict(&said)))
            }
            Prover::Person => {
                let asked = match &proof.ask {
                    Some(ask) if !ask.trim().is_empty() => fill(ask, answers),
                    _ => format!(
                        "Do you approve the step {}, “{}”? Its answer:\n{answer}\n",
                        step.id,
                        fill(&step.what, answers)
                    ),
                };
                match self.person.approve(&asked) {
                    Some(Verdict::Yes) => Ok(result(asked, None)),
                    Some(Verdict::No(points)) => {
                        let points = if points.trim().is_empty() {
                            "The person said no.".to_owned()
                        } else {
                            points
                        };
                        Ok(result(asked, Some(points)))
                    }
                    None => Err(format!(
                        "the person did not answer about the step {}",
                        step.id
                    )),
                }
            }
        }
    }

    /// Runs the plan a step names, as that step.
    fn other_plan(
        &mut self,
        step: &Step,
        answers: &HashMap<String, String>,
        attempt: &mut Attempt,
    ) -> Result<String, Stop> {
        let name = step.plan.clone().unwrap_or_default();
        if self.stack.contains(&name) {
            return Err(format!("the plan {name} runs itself, in a loop"));
        }
        let file = self.plans.join(format!("{name}.vpf.json"));
        let text = fs::read_to_string(&file)
            .map_err(|_| format!("cannot find the plan {name}, in {}", file.display()))?;
        let report = vpf::check(&text);
        let Some(other) = report.plan.filter(|_| report.problems.is_empty()) else {
            let problems: Vec<String> = report.problems.iter().map(ToString::to_string).collect();
            return Err(format!(
                "the plan {name} has problems: {}",
                problems.join("; ")
            ));
        };
        self.stack.push(name);
        let asked = fill(&step.what, answers);
        let ended = self.steps(&other, &asked, &mut attempt.steps);
        self.stack.pop();
        ended
    }
}

fn fill_need(need: &vpf::Need, answers: &HashMap<String, String>) -> vpf::Need {
    use vpf::Need;
    match need {
        Need::Files { path, at_least } => Need::Files {
            path: fill(path, answers),
            at_least: *at_least,
        },
        Need::Folder { path } => Need::Folder {
            path: fill(path, answers),
        },
        Need::Names { path, files } => Need::Names {
            path: fill(path, answers),
            files: fill(files, answers),
        },
        Need::Headings { path, headings } => Need::Headings {
            path: fill(path, answers),
            headings: headings.clone(),
        },
        Need::Repository { path, branch } => Need::Repository {
            path: fill(path, answers),
            branch: branch.clone(),
        },
    }
}

/// `None` when a proving agent's answer passes the work, or the points against it.
fn verdict(said: &str) -> Option<String> {
    let mut lines = said.trim().lines();
    let first = lines.next().unwrap_or_default().trim().to_uppercase();
    let rest = lines.collect::<Vec<_>>().join("\n").trim().to_owned();
    if first.starts_with("PASS") {
        None
    } else if first.starts_with("FAIL") {
        Some(if rest.is_empty() {
            "The proving agent gave no points.".to_owned()
        } else {
            rest
        })
    } else {
        Some(format!(
            "The proving agent did not answer PASS or FAIL: {}",
            said.trim()
        ))
    }
}

/// What will prove a step's work, one line per proof, in order.
fn proofs_in_words(step: &Step, answers: &HashMap<String, String>) -> String {
    let mut lines = String::new();
    let mut number = 0;
    let mut line = |text: String| {
        number += 1;
        let _ = writeln!(lines, "{number}. {text}");
    };
    if step.by == By::Algorithm {
        line(format!(
            "The command `{}` must pass.",
            fill(step.run.as_deref().unwrap_or_default(), answers)
        ));
    }
    for proof in step.proofs() {
        line(match proof.by {
            Prover::Algorithm => match &proof.run {
                Some(run) => format!("The command `{}` must pass.", fill(run, answers)),
                None => format!(
                    "The folder must hold {}.",
                    proof
                        .needs()
                        .iter()
                        .map(|need| describe(&fill_need(need, answers)))
                        .collect::<Vec<_>>()
                        .join("; ")
                ),
            },
            Prover::Agent => format!(
                "Another agent must find this true: “{}”",
                fill(proof.check.as_deref().unwrap_or_default(), answers)
            ),
            Prover::Person => match &proof.ask {
                Some(ask) if !ask.trim().is_empty() => {
                    format!("The person must answer yes to: “{}”", fill(ask, answers))
                }
                _ => "The person must approve your work.".to_owned(),
            },
        });
    }
    lines
}

fn work_prompt(
    plan: &Plan,
    step: &Step,
    answers: &HashMap<String, String>,
    last: Option<&(String, String)>,
) -> String {
    let mut prompt = format!(
        "The wish: {}\n\nYour step, {}: {}\n\nWhat will prove your work, in this order:\n{}",
        plan.wish,
        step.id,
        fill(&step.what, answers),
        proofs_in_words(step, answers)
    );
    if let Some((answer, points)) = last {
        let _ = write!(
            prompt,
            "\nYour last answer was refused.\n\nYour last answer:\n{answer}\n\nThe points against it:\n{points}\n"
        );
    }
    prompt.push_str("\nDo the work, then answer with what you did.\n");
    prompt
}

fn fix_prompt(plan: &Plan, step: &Step, line: &str, points: &str) -> String {
    format!(
        "The wish: {}\n\nThe step {}: {}\n\nThe command `{line}` failed in the folder. What it wrote:\n{points}\n\n\
         Fix what stands in its way. Then the command runs again as the proof of your work, followed by the \
         step's own proofs:\n{}\nAnswer with what you changed.\n",
        plan.wish,
        step.id,
        step.what,
        proofs_in_words(step, &HashMap::new())
    )
}

fn judge_prompt(
    plan: &Plan,
    step: &Step,
    answers: &HashMap<String, String>,
    answer: &str,
    check: &str,
) -> String {
    format!(
        "You prove another agent's work. Only read: do not change the folder.\n\nThe wish: {}\n\nThe step {}: {}\n\n\
         Its answer:\n{answer}\n\nFind whether this is true: “{check}”\n\n\
         Answer PASS or FAIL on the first line. After FAIL, give the points against the work.\n",
        plan.wish,
        step.id,
        fill(&step.what, answers)
    )
}
