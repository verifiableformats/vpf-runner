//! A run that waits holds nothing: it keeps its state, goes on when what it waits for comes, takes answers from
//! the people a step names, and may follow a new version of its plan.

mod common;

use std::fs;

use jiff::SignedDuration;
use vpf_runner::{Outcome, Record, Reply, Runner, Wait, Waiting};

use common::{Scripted, TestClock, agent, at, no_agent, plan, said};

fn log(folder: &std::path::Path) -> String {
    fs::read_to_string(folder.join("log")).unwrap_or_default()
}

fn waiting(record: &Record) -> Vec<Waiting> {
    match &record.outcome {
        Outcome::Waiting(waiting) => waiting.clone(),
        other => panic!("the run does not wait: {other:?}"),
    }
}

#[test]
fn a_detached_run_waits_for_a_named_person_and_goes_on_with_the_rest() {
    let folder = tempfile::tempdir().expect("a folder");
    let plan = plan(
        r#"{ "$schema": "vpf/1.1", "wish": "A budget",
             "steps": [
               { "id": "budget", "do": "How much may we spend?", "by": "person", "person": "ana" },
               { "id": "other",  "do": "Meanwhile.", "by": "algorithm", "run": "echo other >> log", "after": [] },
               { "id": "spend",  "do": "Spend.", "by": "algorithm", "run": "echo 'spend {{budget}}' >> log",
                 "after": ["budget"] }
             ] }"#,
    );
    let (agent, mut person) = (no_agent(), Scripted::default());
    let record = Runner::new(folder.path(), &agent, &mut person)
        .detach(true)
        .run(&plan, "");

    let asked = waiting(&record);
    assert_eq!(asked.len(), 1);
    assert_eq!(asked[0].step, "budget");
    let Wait::Answer(ask) = &asked[0].wait else {
        panic!("an answer is waited for: {:?}", asked[0].wait);
    };
    assert_eq!(ask.people, ["ana"]);
    assert!(ask.question.contains("How much may we spend?"));
    assert!(person.asks.is_empty(), "no one is asked while detached");
    assert_eq!(log(folder.path()), "other\n");

    let mut record = record;
    let key = asked[0].key.clone();
    assert!(
        record
            .reply(&key, Reply::Text("100".to_owned()), Some("bo"))
            .is_err(),
        "only a person the step names answers it"
    );
    assert!(
        record
            .reply(
                "nothing/waits/here",
                Reply::Text("100".to_owned()),
                Some("ana")
            )
            .is_err()
    );
    record
        .reply(&key, Reply::Text("100".to_owned()), Some("ana"))
        .expect("Ana answers");
    let record = Runner::new(folder.path(), &agent, &mut person)
        .detach(true)
        .resume(&record);

    assert_eq!(record.outcome, Outcome::Done);
    assert_eq!(log(folder.path()), "other\nspend 100\n");
    assert_eq!(record.steps[0].answer.as_deref(), Some("100"));
    let answered = record
        .journal
        .iter()
        .find(|entry| entry.key == key)
        .expect("the answer is kept");
    assert_eq!(answered.by.as_deref(), Some("ana"));
}

#[test]
fn a_resumed_run_asks_no_agent_again_and_keeps_its_cost() {
    let folder = tempfile::tempdir().expect("a folder");
    let plan = plan(
        r#"{ "$schema": "vpf/1.1", "wish": "A letter",
             "steps": [
               { "id": "letter", "do": "Write the letter.", "by": "agent", "tools": ["read"],
                 "proof": { "by": "person", "ask": "Send it?" } },
               { "id": "sent", "do": "Send.", "by": "algorithm", "run": "echo '{{letter}}' >> log" }
             ] }"#,
    );
    let (first, requests) =
        agent(|_, _| vpf_runner::AgentAnswer::new("Dear Ana".to_owned()).with_cost(0.25));
    let mut person = Scripted::default();
    let record = Runner::new(folder.path(), &first, &mut person)
        .detach(true)
        .run(&plan, "");
    assert_eq!(requests.borrow().len(), 1);
    let asked = waiting(&record);
    assert!(matches!(&asked[0].wait, Wait::Approval(ask) if ask.question.contains("Send it?")));

    let mut record = record;
    record
        .reply(&asked[0].key, Reply::Yes, None)
        .expect("the person approves");
    let none = no_agent();
    let record = Runner::new(folder.path(), &none, &mut person)
        .detach(true)
        .resume(&record);

    assert_eq!(record.outcome, Outcome::Done);
    assert_eq!(log(folder.path()), "Dear Ana\n");
    assert!((record.cost - 0.25).abs() < f64::EPSILON);
}

#[test]
fn refused_work_waits_for_its_agent_again_after_a_no() {
    let folder = tempfile::tempdir().expect("a folder");
    let plan = plan(
        r#"{ "$schema": "vpf/1.1", "wish": "A letter",
             "steps": [
               { "id": "letter", "do": "Write the letter.", "by": "agent", "tools": ["read"],
                 "proof": { "by": "person", "ask": "Send it?" } }
             ] }"#,
    );
    let (writer, requests) = agent(|_, count| said(&format!("Draft {count}")));
    let mut person = Scripted::default();
    let record = Runner::new(folder.path(), &writer, &mut person)
        .detach(true)
        .run(&plan, "");
    let mut record = record;
    let key = waiting(&record)[0].key.clone();
    record
        .reply(
            &key,
            Reply::No {
                points: "Too long.".to_owned(),
                back: Vec::new(),
            },
            None,
        )
        .expect("the person refuses");
    let record = Runner::new(folder.path(), &writer, &mut person)
        .detach(true)
        .resume(&record);

    let asked = waiting(&record);
    assert_ne!(asked[0].key, key, "the second draft has its own question");
    assert_eq!(requests.borrow().len(), 2);
    assert!(requests.borrow()[1].prompt.contains("Too long."));
    assert_eq!(record.steps[0].attempts.len(), 2);
}

#[test]
fn a_detached_run_holds_nothing_while_a_time_waits() {
    let folder = tempfile::tempdir().expect("a folder");
    let plan = plan(
        r#"{ "$schema": "vpf/1.1", "wish": "Later",
             "steps": [
               { "id": "now",   "do": "Now.",   "by": "algorithm", "run": "echo now >> log" },
               { "id": "later", "do": "Later.", "by": "algorithm", "run": "echo later >> log",
                 "not_before": "P1D" }
             ] }"#,
    );
    let (agent, mut person) = (no_agent(), Scripted::default());
    let clock = TestClock::at("2027-03-01T10:00:00Z");
    let record = Runner::new(folder.path(), &agent, &mut person)
        .detach(true)
        .clock(Box::new(clock.clone()))
        .run(&plan, "");

    let asked = waiting(&record);
    assert_eq!(asked[0].step, "later");
    assert_eq!(asked[0].wait, Wait::Time(at("2027-03-02T10:00:00Z")));
    assert!(clock.waits.borrow().is_empty(), "nothing is held");

    clock.pass(SignedDuration::from_hours(2));
    let record = Runner::new(folder.path(), &agent, &mut person)
        .detach(true)
        .clock(Box::new(clock.clone()))
        .resume(&record);
    assert_eq!(
        waiting(&record)[0].wait,
        Wait::Time(at("2027-03-02T10:00:00Z"))
    );

    clock.pass(SignedDuration::from_hours(22));
    let record = Runner::new(folder.path(), &agent, &mut person)
        .detach(true)
        .clock(Box::new(clock.clone()))
        .resume(&record);
    assert_eq!(record.outcome, Outcome::Done);
    assert_eq!(log(folder.path()), "now\nlater\n");
    assert!(clock.waits.borrow().is_empty());
}

#[test]
fn each_item_waits_for_its_own_person_at_once() {
    let folder = tempfile::tempdir().expect("a folder");
    let plan = plan(
        r#"{ "$schema": "vpf/1.1", "wish": "Everyone agrees",
             "steps": [
               { "id": "who", "do": "Who?", "by": "algorithm", "run": "printf 'ana\\nbo\\n'" },
               { "id": "agree", "do": "Do you agree?", "by": "person", "person": "{{item}}",
                 "for_each": "who" }
             ] }"#,
    );
    let (agent, mut person) = (no_agent(), Scripted::default());
    let record = Runner::new(folder.path(), &agent, &mut person)
        .detach(true)
        .run(&plan, "");

    let asked = waiting(&record);
    let people: Vec<Vec<String>> = asked
        .iter()
        .map(|waiting| match &waiting.wait {
            Wait::Answer(ask) => ask.people.clone(),
            other => panic!("{other:?}"),
        })
        .collect();
    assert_eq!(people, [vec!["ana".to_owned()], vec!["bo".to_owned()]]);

    let mut record = record;
    record
        .reply(&asked[1].key, Reply::Text("yes".to_owned()), Some("bo"))
        .expect("Bo answers first");
    let record = Runner::new(folder.path(), &agent, &mut person)
        .detach(true)
        .resume(&record);
    let still = waiting(&record);
    assert_eq!(still.len(), 1);
    assert_eq!(still[0].key, asked[0].key);

    let mut record = record;
    record
        .reply(&asked[0].key, Reply::Text("I do".to_owned()), Some("ana"))
        .expect("Ana answers");
    let record = Runner::new(folder.path(), &agent, &mut person)
        .detach(true)
        .resume(&record);
    assert_eq!(record.outcome, Outcome::Done);
    assert_eq!(record.steps[1].answer.as_deref(), Some(r#"["I do","yes"]"#));
}

#[test]
fn a_kept_run_is_loaded_and_goes_on_in_the_same_record() {
    let folder = tempfile::tempdir().expect("a folder");
    let plan = plan(
        r#"{ "$schema": "vpf/1.1", "wish": "A name",
             "steps": [
               { "id": "name", "do": "Say a name.", "by": "person" },
               { "id": "hello", "do": "Greet.", "by": "algorithm", "run": "echo 'hello {{name}}' >> log" }
             ] }"#,
    );
    let (agent, mut person) = (no_agent(), Scripted::default());
    let record = Runner::new(folder.path(), &agent, &mut person)
        .detach(true)
        .keep_records("names")
        .run(&plan, "");
    let runs = folder.path().join(".vpf").join("runs");
    let file = runs.join(format!("{}.json", record.id));
    assert!(record.id.ends_with("-names"), "{}", record.id);

    let mut loaded = Record::load(&file).expect("the run is kept");
    assert_eq!(loaded.id, record.id);
    assert_eq!(loaded.outcome, record.outcome);
    assert_eq!(loaded.versions.len(), 1);
    assert_eq!(loaded.versions[0].plan, plan);
    let key = waiting(&loaded)[0].key.clone();
    loaded
        .reply(&key, Reply::Text("Ana".to_owned()), None)
        .expect("an answer");
    let ended = Runner::new(folder.path(), &agent, &mut person)
        .keep_records("names")
        .resume(&loaded);

    assert_eq!(ended.outcome, Outcome::Done);
    assert_eq!(log(folder.path()), "hello Ana\n");
    assert_eq!(fs::read_dir(&runs).expect("runs").count(), 1);
    assert_eq!(Record::load(&file).expect("kept").outcome, Outcome::Done);
}

#[test]
fn a_question_no_one_answers_leaves_the_run_waiting() {
    let folder = tempfile::tempdir().expect("a folder");
    let plan = plan(
        r#"{ "$schema": "vpf/1.1", "wish": "A name",
             "steps": [ { "id": "name", "do": "Say a name.", "by": "person" } ] }"#,
    );
    let (agent, mut person) = (no_agent(), Scripted::default());
    let record = Runner::new(folder.path(), &agent, &mut person).run(&plan, "");

    assert_eq!(person.asks.len(), 1, "the person at hand is asked first");
    assert!(matches!(waiting(&record)[0].wait, Wait::Answer(_)));
}

#[test]
fn a_plan_may_change_while_its_run_waits() {
    let folder = tempfile::tempdir().expect("a folder");
    let first = plan(
        r#"{ "$schema": "vpf/1.1", "wish": "A trip",
             "steps": [
               { "id": "where", "do": "Where to?", "by": "algorithm", "run": "echo Rome" },
               { "id": "dates", "do": "When?", "by": "person" },
               { "id": "book",  "do": "Book a hotel.", "by": "algorithm", "run": "echo 'hotel {{where}} {{dates}}' >> log" }
             ] }"#,
    );
    let (agent, mut person) = (no_agent(), Scripted::default());
    let clock = TestClock::at("2027-03-01T10:00:00Z");
    let record = Runner::new(folder.path(), &agent, &mut person)
        .detach(true)
        .clock(Box::new(clock.clone()))
        .run(&first, "");
    let key = waiting(&record)[0].key.clone();

    let changed = |text: &str| {
        let mut record = record.clone();
        record
            .change(&plan(text), "caio", at("2027-03-01T11:00:00Z"))
            .map(|()| record)
    };
    let ended_changed = changed(
        r#"{ "$schema": "vpf/1.1", "wish": "A trip",
             "steps": [
               { "id": "where", "do": "Where to?", "by": "algorithm", "run": "echo Paris" },
               { "id": "dates", "do": "When?", "by": "person" }
             ] }"#,
    );
    assert!(ended_changed.is_err(), "a step that ended stays as it was");
    let started_changed = changed(
        r#"{ "$schema": "vpf/1.1", "wish": "A trip",
             "steps": [
               { "id": "where", "do": "Where to?", "by": "algorithm", "run": "echo Rome" },
               { "id": "dates", "do": "Which week?", "by": "person" }
             ] }"#,
    );
    assert!(started_changed.is_err(), "a started step keeps its do");
    let started_left_out = changed(
        r#"{ "$schema": "vpf/1.1", "wish": "A trip",
             "steps": [ { "id": "where", "do": "Where to?", "by": "algorithm", "run": "echo Rome" } ] }"#,
    );
    assert!(started_left_out.is_err(), "a started step stays");
    let mut unapproved = record.clone();
    assert!(
        unapproved
            .change(&first, " ", at("2027-03-01T11:00:00Z"))
            .is_err()
    );

    let second = r#"{ "$schema": "vpf/1.1", "wish": "A trip",
             "steps": [
               { "id": "where", "do": "Where to?", "by": "algorithm", "run": "echo Rome" },
               { "id": "dates", "do": "When?", "by": "person", "person": "bo" },
               { "id": "train", "do": "Book a train.", "by": "algorithm", "run": "echo 'train {{where}} {{dates}}' >> log" }
             ] }"#;
    let mut record = changed(second).expect("the new version is taken");
    assert_eq!(record.versions.len(), 2);
    assert_eq!(record.versions[1].approved_by.as_deref(), Some("caio"));
    assert_eq!(record.versions[1].from.as_deref(), Some("dates"));

    record
        .reply(&key, Reply::Text("May".to_owned()), None)
        .expect("the answer asked before the change still counts");
    let record = Runner::new(folder.path(), &agent, &mut person)
        .detach(true)
        .clock(Box::new(clock.clone()))
        .resume(&record);
    assert_eq!(record.outcome, Outcome::Done);
    assert_eq!(log(folder.path()), "train Rome May\n");
}

#[test]
fn a_run_that_goes_on_tells_only_what_is_new() {
    let folder = tempfile::tempdir().expect("a folder");
    let plan = plan(
        r#"{ "$schema": "vpf/1.1", "wish": "A name",
             "steps": [
               { "id": "first", "do": "Begin.", "by": "algorithm", "run": "echo begun" },
               { "id": "name", "do": "Say a name.", "by": "person" },
               { "id": "hello", "do": "Greet {{name}}.", "by": "algorithm", "run": "echo hello" }
             ] }"#,
    );
    let (agent, mut person) = (no_agent(), Scripted::default());
    let mut record = Runner::new(folder.path(), &agent, &mut person)
        .detach(true)
        .run(&plan, "");
    assert!(person.all().contains("Step 1 · first: Begin."));

    let key = waiting(&record)[0].key.clone();
    record
        .reply(&key, Reply::Text("Ana".to_owned()), None)
        .expect("an answer");
    let mut later = Scripted::default();
    let record = Runner::new(folder.path(), &agent, &mut later)
        .detach(true)
        .resume(&record);

    assert_eq!(record.outcome, Outcome::Done);
    assert_eq!(later.all(), "Step 3 · hello: Greet Ana.");
}

#[test]
fn the_record_says_who_answered_a_step_and_who_approved_it() {
    let folder = tempfile::tempdir().expect("a folder");
    let plan = plan(
        r#"{ "$schema": "vpf/1.1", "wish": "A budget",
             "steps": [
               { "id": "budget", "do": "How much may we spend?", "by": "person", "person": "ana",
                 "proof": { "by": "person", "person": "bo", "ask": "Is the budget right?" } }
             ] }"#,
    );
    let (agent, mut person) = (no_agent(), Scripted::default());
    let mut record = Runner::new(folder.path(), &agent, &mut person)
        .detach(true)
        .run(&plan, "");
    let key = waiting(&record)[0].key.clone();
    record
        .reply(&key, Reply::Text("100".to_owned()), Some("ana"))
        .expect("Ana answers");
    let mut record = Runner::new(folder.path(), &agent, &mut person)
        .detach(true)
        .resume(&record);
    let key = waiting(&record)[0].key.clone();
    record
        .reply(&key, Reply::Yes, Some("bo"))
        .expect("Bo approves");
    let record = Runner::new(folder.path(), &agent, &mut person)
        .detach(true)
        .resume(&record);

    assert_eq!(record.outcome, Outcome::Done);
    let attempt = &record.steps[0].attempts[0];
    assert_eq!(attempt.answered_by.as_deref(), Some("ana"));
    assert_eq!(attempt.proofs[0].answered_by.as_deref(), Some("bo"));
    let kept = record.to_json();
    assert_eq!(kept["steps"][0]["attempts"][0]["answered_by"], "ana");
    assert_eq!(
        kept["steps"][0]["attempts"][0]["proofs"][0]["answered_by"],
        "bo"
    );
}

#[test]
fn work_that_cannot_be_undone_is_approved_by_the_people_its_step_names() {
    let folder = tempfile::tempdir().expect("a folder");
    let plan = plan(
        r#"{ "$schema": "vpf/1.1", "wish": "A release",
             "steps": [
               { "id": "publish", "do": "Publish the build.", "by": "person", "person": "lead",
                 "irreversible": true }
             ] }"#,
    );
    let (agent, mut person) = (no_agent(), Scripted::default());
    let mut record = Runner::new(folder.path(), &agent, &mut person)
        .detach(true)
        .run(&plan, "");

    let asked = waiting(&record);
    let Wait::Approval(ask) = &asked[0].wait else {
        panic!("an approval is waited for: {:?}", asked[0].wait);
    };
    assert!(
        ask.question.contains("cannot be undone"),
        "{}",
        ask.question
    );
    assert_eq!(ask.people, ["lead"]);
    let key = asked[0].key.clone();
    assert!(
        record.reply(&key, Reply::Yes, None).is_err(),
        "only the step's people approve it"
    );
    record
        .reply(&key, Reply::Yes, Some("lead"))
        .expect("the lead approves");
    let record = Runner::new(folder.path(), &agent, &mut person)
        .detach(true)
        .resume(&record);

    let decision = record
        .decisions
        .iter()
        .find(|decision| decision.step == "publish")
        .expect("the approval is kept");
    assert_eq!(decision.answer, "yes");
    assert_eq!(decision.by.as_deref(), Some("lead"));
}
