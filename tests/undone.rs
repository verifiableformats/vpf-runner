//! Work that cannot be undone starts only after the person who asked says yes, for each item and each attempt, and
//! is never done again on its own: a run that stopped while it was out asks whether it was done.

mod common;

use std::fs;
use std::path::{Path, PathBuf};

use vpf_runner::{Outcome, Record, Reply, Runner, Wait};

use common::{Scripted, at, no_agent, plan};

fn log(folder: &Path) -> String {
    fs::read_to_string(folder.join("log")).unwrap_or_default()
}

const PUSH: &str = r#"{ "$schema": "vpf/1.1", "wish": "Push {{asked}}",
     "steps": [
       { "id": "push", "do": "Push {{asked}} to the remote.", "by": "algorithm", "run": "echo 'push {{asked}}' >> log",
         "irreversible": true },
       { "id": "after", "do": "Say it.", "by": "algorithm", "run": "echo pushed >> log" }
     ] }"#;

#[test]
fn work_that_cannot_be_undone_starts_after_the_person_says_yes() {
    let folder = tempfile::tempdir().expect("a folder");
    let (agent, mut person) = (no_agent(), Scripted::new(&["yes"]));
    let record = Runner::new(folder.path(), &agent, &mut person).run(&plan(PUSH), "main");

    assert_eq!(record.outcome, Outcome::Done, "{}", person.all());
    assert_eq!(log(folder.path()), "push main\npushed\n");
    assert_eq!(
        person.all().matches("Push main to the remote.").count(),
        1,
        "the question says what the step does, once: {}",
        person.all()
    );
    let asked = &person.heard[0];
    assert!(asked.contains("Push main to the remote."), "{asked}");
    assert!(asked.contains("`echo 'push main' >> log`"), "{asked}");
    assert!(asked.contains("cannot be undone"), "{asked}");
    assert_eq!(record.decisions.len(), 1);
    assert_eq!(record.decisions[0].step, "push");
    assert_eq!(record.decisions[0].answer, "yes");
}

#[test]
fn no_stops_the_run_before_the_work() {
    let folder = tempfile::tempdir().expect("a folder");
    let (agent, mut person) = (no_agent(), Scripted::new(&["no"]));
    let record = Runner::new(folder.path(), &agent, &mut person).run(&plan(PUSH), "main");

    let Outcome::Stopped(reason) = &record.outcome else {
        panic!("the run stops: {:?}", record.outcome);
    };
    assert!(reason.contains("push"), "{reason}");
    assert_eq!(log(folder.path()), "");
}

#[test]
fn each_item_and_each_attempt_is_asked_about() {
    let folder = tempfile::tempdir().expect("a folder");
    let plan = plan(
        r#"{ "$schema": "vpf/1.1", "wish": "Send",
             "steps": [
               { "id": "list", "do": "List.", "by": "algorithm", "run": "printf 'ana\\nbo\\n'" },
               { "id": "send", "do": "Send to {{item}}.", "by": "algorithm", "run": "echo {{item}} >> log",
                 "for_each": "list", "one_by_one": true, "irreversible": true,
                 "proof": { "by": "person", "ask": "Did {{item}} get it?" } }
             ] }"#,
    );
    // Ana: yes to start, no to the proof, yes to start again, yes to the proof. Bo: yes, yes.
    let replies = ["yes", "no: not yet", "yes", "yes", "yes", "yes"];
    let (agent, mut person) = (no_agent(), Scripted::new(&replies));
    let record = Runner::new(folder.path(), &agent, &mut person).run(&plan, "");

    assert_eq!(record.outcome, Outcome::Done, "{}", person.all());
    assert_eq!(log(folder.path()), "ana\nana\nbo\n");
    let starts: Vec<&str> = record
        .decisions
        .iter()
        .filter(|decision| decision.asked.contains("cannot be undone"))
        .map(|decision| decision.asked.as_str())
        .collect();
    assert_eq!(starts.len(), 3, "{starts:?}");
    assert!(starts[0].contains("Send to ana."), "{}", starts[0]);
    assert!(starts[2].contains("Send to bo."), "{}", starts[2]);
}

#[test]
fn a_detached_run_waits_for_the_yes_before_the_work() {
    let folder = tempfile::tempdir().expect("a folder");
    let (agent, mut person) = (no_agent(), Scripted::default());
    let mut record = Runner::new(folder.path(), &agent, &mut person)
        .detach(true)
        .run(&plan(PUSH), "main");

    let Outcome::Waiting(waiting) = &record.outcome else {
        panic!("the run waits: {:?}", record.outcome);
    };
    assert_eq!(waiting.len(), 1);
    assert_eq!(waiting[0].step, "push");
    assert!(waiting[0].key.ends_with("/start"), "{}", waiting[0].key);
    let Wait::Approval(ask) = &waiting[0].wait else {
        panic!("an approval is waited for: {:?}", waiting[0].wait);
    };
    assert!(
        ask.question.contains("cannot be undone"),
        "{}",
        ask.question
    );
    assert_eq!(log(folder.path()), "");

    let key = waiting[0].key.clone();
    record.reply(&key, Reply::Yes, Some("caio")).expect("a yes");
    let record = Runner::new(folder.path(), &agent, &mut person)
        .detach(true)
        .resume(&record);
    assert_eq!(record.outcome, Outcome::Done);
    assert_eq!(log(folder.path()), "push main\npushed\n");
}

/// The plan of a run whose work that cannot be undone copies what the run keeps while the work is out, as a run
/// that stopped then would have left it.
const STOPPED: &str = r#"{ "$schema": "vpf/1.1", "wish": "Push",
     "steps": [
       { "id": "push", "do": "Push.", "by": "algorithm",
         "run": "cp -R .vpf/runs kept && echo push >> log && echo hash1", "irreversible": true },
       { "id": "after", "do": "Say {{push}}.", "by": "algorithm", "run": "echo 'pushed {{push}}' >> log" }
     ] }"#;

/// Runs [`STOPPED`] to its end, then puts the folder back as the run left it while the push was out: its record,
/// and what the push had written so far. The record kept then, and where the push writes.
fn stopped_while_out(folder: &Path) -> (Record, PathBuf) {
    let (agent, mut person) = (no_agent(), Scripted::new(&["yes"]));
    let record = Runner::new(folder, &agent, &mut person)
        .keep_records("push")
        .run(&plan(STOPPED), "");
    assert_eq!(record.outcome, Outcome::Done, "{}", person.all());
    let runs = folder.join(".vpf").join("runs");
    fs::remove_dir_all(&runs).expect("the runs");
    fs::rename(folder.join("kept"), &runs).expect("the runs as they were");
    fs::write(folder.join("log"), "").expect("a fresh log");
    let file = runs.join(format!("{}.json", record.id));
    let kept = Record::load(&file).expect("the record kept while the work was out");
    let out = fs::read_dir(runs.join(format!("{}.out", record.id)))
        .expect("what the work writes is kept")
        .next()
        .expect("one work out")
        .expect("an entry")
        .path();
    (kept, out)
}

#[test]
fn a_run_that_stopped_while_the_work_was_out_asks_whether_it_was_done() {
    let folder = tempfile::tempdir().expect("a folder");
    let (kept, _) = stopped_while_out(folder.path());
    let Outcome::Waiting(waiting) = &kept.outcome else {
        panic!("the kept run waits: {:?}", kept.outcome);
    };
    let Wait::Decision(question) = &waiting[0].wait else {
        panic!("a decision is waited for: {:?}", waiting[0].wait);
    };
    assert!(question.contains("was it done?"), "{question}");
    assert!(waiting[0].key.ends_with("/done"), "{}", waiting[0].key);

    let (agent, mut person) = (no_agent(), Scripted::new(&["yes", "hash9"]));
    let record = Runner::new(folder.path(), &agent, &mut person).resume(&kept);

    assert_eq!(record.outcome, Outcome::Done, "{}", person.all());
    assert!(
        person.all().contains("What did it answer?"),
        "{}",
        person.all()
    );
    assert_eq!(record.steps[0].answer.as_deref(), Some("hash9"));
    assert_eq!(
        log(folder.path()),
        "pushed hash9\n",
        "the work is not done again"
    );
}

#[test]
fn work_that_was_not_done_is_done_again_once_the_person_says_so() {
    let folder = tempfile::tempdir().expect("a folder");
    let (kept, _) = stopped_while_out(folder.path());

    let (agent, mut person) = (no_agent(), Scripted::new(&["no", "yes"]));
    let record = Runner::new(folder.path(), &agent, &mut person).resume(&kept);

    assert_eq!(record.outcome, Outcome::Done, "{}", person.all());
    assert_eq!(log(folder.path()), "push\npushed hash1\n");
}

#[test]
fn work_that_ended_after_the_run_stopped_is_taken_as_it_ended() {
    let folder = tempfile::tempdir().expect("a folder");
    let (kept, out) = stopped_while_out(folder.path());
    fs::write(out.join("out"), "hash2\n").expect("its output");
    fs::write(out.join("code"), "0\n").expect("how it ended");

    let (agent, mut person) = (no_agent(), Scripted::default());
    let record = Runner::new(folder.path(), &agent, &mut person).resume(&kept);

    assert_eq!(record.outcome, Outcome::Done, "{}", person.all());
    assert!(person.asks.is_empty(), "no one is asked: {}", person.all());
    assert_eq!(record.steps[0].answer.as_deref(), Some("hash2"));
    assert_eq!(log(folder.path()), "pushed hash2\n");
}

#[test]
fn work_still_running_from_before_is_waited_for() {
    let folder = tempfile::tempdir().expect("a folder");
    let (kept, out) = stopped_while_out(folder.path());
    let mut still = std::process::Command::new("sh")
        .arg("-c")
        .arg("sleep 1; echo hash3 > out; echo 0 > code")
        .current_dir(&out)
        .spawn()
        .expect("the work still running");
    fs::write(out.join("pid"), format!("{}\n", still.id())).expect("its process");

    let (agent, mut person) = (no_agent(), Scripted::default());
    let record = Runner::new(folder.path(), &agent, &mut person).resume(&kept);

    assert_eq!(record.outcome, Outcome::Done, "{}", person.all());
    assert!(person.all().contains("still running"), "{}", person.all());
    assert!(person.asks.is_empty(), "no one is asked: {}", person.all());
    assert_eq!(record.steps[0].answer.as_deref(), Some("hash3"));
    still.wait().expect("the work ended");
}

#[test]
fn a_no_may_send_the_work_back_to_a_step_it_waits_for() {
    let folder = tempfile::tempdir().expect("a folder");
    let plan = plan(
        r#"{ "$schema": "vpf/1.1", "wish": "Push",
             "steps": [
               { "id": "commit", "do": "Commit.", "by": "algorithm", "run": "echo commit >> log" },
               { "id": "push", "do": "Push.", "by": "algorithm", "run": "echo push >> log", "irreversible": true }
             ] }"#,
    );
    let (agent, mut person) = (
        no_agent(),
        Scripted::new(&["no>commit: the message is wrong", "yes"]),
    );
    let record = Runner::new(folder.path(), &agent, &mut person).run(&plan, "");

    assert_eq!(record.outcome, Outcome::Done, "{}", person.all());
    assert_eq!(log(folder.path()), "commit\ncommit\npush\n");
    assert_eq!(person.asks[0].back_to, ["commit"]);
}

#[test]
fn a_no_that_sends_nothing_back_stops_the_run_with_what_is_wrong() {
    let folder = tempfile::tempdir().expect("a folder");
    let (agent, mut person) = (no_agent(), Scripted::new(&["no: not on a Friday"]));
    let record = Runner::new(folder.path(), &agent, &mut person).run(&plan(PUSH), "main");

    let Outcome::Stopped(reason) = &record.outcome else {
        panic!("the run stops: {:?}", record.outcome);
    };
    assert!(reason.contains("not on a Friday"), "{reason}");
    assert_eq!(log(folder.path()), "");
}

#[test]
fn a_new_version_of_the_plan_keeps_a_started_step_that_cannot_be_undone() {
    let folder = tempfile::tempdir().expect("a folder");
    let proven = PUSH.replace(
        r#""irreversible": true"#,
        r#""irreversible": true, "proof": { "by": "person", "ask": "Is it there?" }"#,
    );
    let (agent, mut person) = (no_agent(), Scripted::default());
    let mut record = Runner::new(folder.path(), &agent, &mut person)
        .detach(true)
        .run(&plan(&proven), "main");
    let Outcome::Waiting(waiting) = &record.outcome else {
        panic!("the run waits: {:?}", record.outcome);
    };
    let key = waiting[0].key.clone();
    record.reply(&key, Reply::Yes, None).expect("a yes");
    let mut record = Runner::new(folder.path(), &agent, &mut person)
        .detach(true)
        .resume(&record);
    assert_eq!(
        log(folder.path()),
        "push main\n",
        "the work is done and its proof waits"
    );

    let undone = plan(&proven.replace(r#""irreversible": true"#, r#""irreversible": false"#));
    let refused = record
        .change(&undone, "caio", at("2027-03-01T10:00:00Z"))
        .expect_err("it cannot be made undoable");
    assert!(refused.contains("cannot be undone"), "{refused}");
}

#[test]
fn work_whose_end_was_lost_is_taken_as_done_when_its_commands_pass() {
    let folder = tempfile::tempdir().expect("a folder");
    let proven = STOPPED.replace(
        r#""irreversible": true"#,
        r#""irreversible": true, "proof": { "by": "algorithm", "run": "test -e kept" }"#,
    );
    let (agent, mut person) = (no_agent(), Scripted::new(&["yes"]));
    let record = Runner::new(folder.path(), &agent, &mut person)
        .keep_records("push")
        .run(&plan(&proven), "");
    assert_eq!(record.outcome, Outcome::Done, "{}", person.all());
    let runs = folder.path().join(".vpf").join("runs");
    fs::remove_dir_all(&runs).expect("the runs");
    fs::rename(folder.path().join("kept"), &runs).expect("the runs as they were");
    fs::create_dir(folder.path().join("kept")).expect("what the push left");
    fs::write(folder.path().join("log"), "").expect("a fresh log");
    let kept = Record::load(&runs.join(format!("{}.json", record.id))).expect("the kept record");

    let (agent, mut person) = (no_agent(), Scripted::new(&["hash4"]));
    let record = Runner::new(folder.path(), &agent, &mut person).resume(&kept);

    assert_eq!(record.outcome, Outcome::Done, "{}", person.all());
    assert!(!person.all().contains("was it done?"), "{}", person.all());
    assert!(
        person.all().contains("What did it answer?"),
        "{}",
        person.all()
    );
    assert_eq!(log(folder.path()), "pushed hash4\n");
}

#[test]
fn whether_it_was_done_is_asked_with_what_its_commands_found() {
    let folder = tempfile::tempdir().expect("a folder");
    let proven = STOPPED.replace(
        r#""irreversible": true"#,
        r#""irreversible": true, "proof": { "by": "algorithm", "run": "test -e kept || echo 'origin is not at the hash'; test -e kept" }"#,
    );
    let (agent, mut person) = (no_agent(), Scripted::new(&["yes"]));
    let record = Runner::new(folder.path(), &agent, &mut person)
        .keep_records("push")
        .run(&plan(&proven), "");
    assert_eq!(record.outcome, Outcome::Done, "{}", person.all());
    let runs = folder.path().join(".vpf").join("runs");
    fs::remove_dir_all(&runs).expect("the runs");
    fs::rename(folder.path().join("kept"), &runs).expect("the runs as they were");
    fs::write(folder.path().join("log"), "").expect("a fresh log");
    let kept = Record::load(&runs.join(format!("{}.json", record.id))).expect("the kept record");

    let (agent, mut person) = (no_agent(), Scripted::new(&["no", "yes"]));
    let record = Runner::new(folder.path(), &agent, &mut person).resume(&kept);

    assert_eq!(record.outcome, Outcome::Done, "{}", person.all());
    let asked = person
        .heard
        .iter()
        .find(|said| said.contains("was it done?"))
        .expect("whether it was done is asked");
    assert!(asked.contains("origin is not at the hash"), "{asked}");
}
