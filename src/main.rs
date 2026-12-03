//! `vpf-run`: run a plan in the Verifiable Plan Format, step by step, proving each step.

use std::fs;
use std::io::{self, BufReader};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::thread;
use std::time::Duration;

use clap::Parser;
use jiff::{Timestamp, Zoned};
use vpf::{By, Plan, Prover, Start};
use vpf_runner::start::{Snapshot, next_schedule};
use vpf_runner::{
    CommandAgent, Moment, Outcome, Person, Runner, Terminal, names_asked as names_asked_in,
};

/// Run a plan in the Verifiable Plan Format (VPF), step by step, proving each step.
#[derive(Parser)]
#[command(name = "vpf-run", version, about)]
struct Cli {
    /// The plan file.
    plan: PathBuf,
    /// The folder the plan works in. The current folder when absent.
    #[arg(long)]
    folder: Option<PathBuf>,
    /// The command that answers as an agent: it reads the prompt on its input and writes its answer.
    #[arg(long, env = "VPF_AGENT_COMMAND")]
    agent: Option<String>,
    /// What the run starts with, the text `{{asked}}` names. Asked of the person when the plan names it.
    #[arg(long)]
    asked: Option<String>,
    /// For a plan that starts on a schedule, every so many minutes or on files: stop after this many runs.
    #[arg(long)]
    runs: Option<u32>,
    /// How often to look for changed files, in milliseconds.
    #[arg(long, default_value_t = 2000, hide = true)]
    poll_ms: u64,
}

fn needs_agent(plan: &Plan) -> bool {
    plan.steps.iter().any(|step| {
        step.by == By::Agent
            || step.on_fail.is_some()
            || step.proofs().iter().any(|proof| proof.by == Prover::Agent)
    })
}

fn names_asked(plan: &Plan) -> bool {
    plan.steps.iter().any(|step| {
        let mut texts = vec![step.what.as_str()];
        texts.extend(step.run.as_deref());
        texts.extend(step.agent.as_deref());
        texts.extend(
            step.person
                .iter()
                .flat_map(vpf::Ids::list)
                .map(String::as_str),
        );
        for proof in step.proofs() {
            texts.extend(
                [&proof.run, &proof.check, &proof.ask, &proof.agent]
                    .into_iter()
                    .flatten()
                    .map(String::as_str),
            );
            texts.extend(
                proof
                    .person
                    .iter()
                    .flat_map(vpf::Ids::list)
                    .map(String::as_str),
            );
            texts.extend(proof.needs().iter().map(vpf::Need::path));
        }
        texts.into_iter().any(names_asked_in)
    })
}

/// The dates the plan writes that have already passed, in words.
fn passed_dates(plan: &Plan, now: Timestamp) -> Vec<String> {
    let mut dates: Vec<(String, String)> = Vec::new();
    if let Some(deadline) = plan.limits().deadline {
        dates.push(("the run's deadline".to_owned(), deadline));
    }
    for step in &plan.steps {
        if let Some(deadline) = &step.deadline {
            dates.push((format!("the deadline of {}", step.id), deadline.clone()));
        }
        if let Some(not_before) = &step.not_before {
            dates.push((format!("the start of {}", step.id), not_before.clone()));
        }
    }
    dates
        .into_iter()
        .filter(|(_, text)| matches!(Moment::read(text), Some(Moment::At(at)) if at < now))
        .map(|(what, text)| format!("{what}, {text}"))
        .collect()
}

fn name_of(file: &Path) -> String {
    let name = file
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("plan");
    name.strip_suffix(".vpf.json")
        .or_else(|| name.strip_suffix(".json"))
        .unwrap_or(name)
        .to_owned()
}

fn wait_until(person: &mut dyn Person, start: &Zoned) {
    person.tell(&format!(
        "Waiting until {}.",
        start.strftime("%A %Y-%m-%d %H:%M %Z")
    ));
    while let Ok(left) = Duration::try_from(start.duration_since(&Zoned::now())) {
        if left.is_zero() {
            break;
        }
        thread::sleep(left.min(Duration::from_secs(30)));
    }
}

/// Reads and checks the plan. Tells why it may not run.
fn load(file: &Path) -> Result<Plan, ExitCode> {
    let text = fs::read_to_string(file).map_err(|error| {
        eprintln!("vpf-run: cannot read {}: {error}", file.display());
        ExitCode::from(2)
    })?;
    let report = vpf::check(&text);
    if let (Some(plan), true) = (report.plan, report.problems.is_empty()) {
        return Ok(plan);
    }
    let count = report.problems.len();
    let noun = if count == 1 { "problem" } else { "problems" };
    println!("{}: {count} {noun}, it may not run", file.display());
    for problem in &report.problems {
        println!("  {problem}");
    }
    Err(ExitCode::from(1))
}

/// Starts runs as the plan's start says. Whether the last run was done.
fn serve(
    start: Start,
    most: u32,
    poll: Duration,
    folder: &Path,
    person: &mut dyn Person,
    run_once: &mut dyn FnMut(&mut dyn Person) -> bool,
) -> bool {
    let mut done = true;
    match start {
        Start::Asked | Start::Request => done = run_once(person),
        Start::Schedule { days, dates, time } => {
            for _ in 0..most {
                wait_until(person, &next_schedule(&days, &dates, &time, &Zoned::now()));
                done = run_once(person);
            }
        }
        Start::Every { minutes } => {
            for count in 0..most {
                if count > 0 {
                    person.tell(&format!("Waiting {minutes} minutes."));
                    thread::sleep(Duration::from_secs(u64::from(minutes) * 60));
                }
                done = run_once(person);
            }
        }
        Start::Files { paths } => {
            for _ in 0..most {
                person.tell(&format!("Waiting for a change to {}.", paths.join(", ")));
                let before = Snapshot::take(folder, &paths);
                while Snapshot::take(folder, &paths) == before {
                    thread::sleep(poll);
                }
                done = run_once(person);
            }
        }
    }
    done
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let plan = match load(&cli.plan) {
        Ok(plan) => plan,
        Err(code) => return code,
    };
    let agent_line = cli.agent.clone().unwrap_or_default();
    if needs_agent(&plan) && agent_line.trim().is_empty() {
        eprintln!(
            "vpf-run: this plan needs an agent. Give the command that answers as one with --agent, or set VPF_AGENT_COMMAND."
        );
        return ExitCode::from(2);
    }
    let folder = match cli.folder.clone().map_or_else(std::env::current_dir, Ok) {
        Ok(folder) => folder,
        Err(error) => {
            eprintln!("vpf-run: cannot find the folder: {error}");
            return ExitCode::from(2);
        }
    };
    let plans = cli
        .plan
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .map_or_else(|| PathBuf::from("."), Path::to_path_buf);
    let plans = std::path::absolute(&plans).unwrap_or(plans);
    let name = name_of(&cli.plan);

    let stdin = io::stdin();
    let mut person = Terminal::new(BufReader::new(stdin.lock()), io::stdout());
    let mut agent = CommandAgent::new(agent_line);
    let start = plan.start();

    let passed = passed_dates(&plan, Timestamp::now());
    if !passed.is_empty() {
        person.tell(&format!(
            "These dates of the plan have already passed: {}.",
            passed.join("; ")
        ));
    }

    let mut asked = cli.asked.clone();
    if asked.is_none() && start == Start::Asked && names_asked(&plan) {
        asked = person.answer(&vpf_runner::Ask {
            question: "What do you ask?".to_owned(),
            ..vpf_runner::Ask::default()
        });
        if asked.is_none() {
            println!("Stopped: nothing was asked.");
            return ExitCode::from(1);
        }
    }
    let asked = asked.unwrap_or_default();

    let mut run_once = |person: &mut dyn Person| {
        person.tell(&format!("Running {}: {}", name, plan.wish));
        let record = {
            let mut runner = Runner::new(&folder, &mut agent, person);
            runner.plans_in(&plans).keep_records(&name);
            runner.run(&plan, &asked)
        };
        match &record.outcome {
            Outcome::Done => person.tell("Done: every step passed its proofs."),
            Outcome::Stopped(reason) => person.tell(&format!("Stopped: {reason}.")),
        }
        record.outcome == Outcome::Done
    };
    let poll = Duration::from_millis(cli.poll_ms.max(10));
    let most = cli.runs.unwrap_or(u32::MAX);
    if serve(
        start.clone(),
        most,
        poll,
        &folder,
        &mut person,
        &mut run_once,
    ) {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(1)
    }
}
