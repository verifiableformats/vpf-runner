//! What VPF 1.1 adds to a run: the order by `after`, choices, each item, named people, sending work back, times
//! and deadlines.

mod common;

use std::fs;

use jiff::SignedDuration;
use serde_json::Value;
use vpf_runner::{Outcome, Role, Runner};

use common::{Scripted, TestClock, agent, at, no_agent, plan, said};

fn log(folder: &std::path::Path) -> String {
    fs::read_to_string(folder.join("log")).unwrap_or_default()
}

/// The lines of the log, in order of their words.
fn lines(folder: &std::path::Path) -> Vec<String> {
    let mut lines: Vec<String> = log(folder).lines().map(str::to_owned).collect();
    lines.sort();
    lines
}

#[test]
fn a_step_that_waits_for_none_does_not_wait_for_the_one_before() {
    let folder = tempfile::tempdir().expect("a folder");
    let plan = plan(
        r#"{ "$schema": "vpf/1.1", "wish": "Both done",
             "steps": [
               { "id": "slow",  "do": "Later.", "by": "algorithm", "run": "echo slow >> log", "not_before": "P1D" },
               { "id": "quick", "do": "Now.",   "by": "algorithm", "run": "echo quick >> log", "after": [] },
               { "id": "both",  "do": "Join.",  "by": "algorithm", "run": "echo both >> log", "after": ["slow", "quick"] }
             ] }"#,
    );
    let (agent, mut person) = (no_agent(), Scripted::default());
    let clock = TestClock::at("2027-03-01T10:00:00Z");
    let mut runner = Runner::new(folder.path(), &agent, &mut person);
    runner.clock(Box::new(clock.clone()));
    let record = runner.run(&plan, "");

    assert_eq!(record.outcome, Outcome::Done);
    assert_eq!(log(folder.path()), "quick\nslow\nboth\n");
    assert_eq!(*clock.waits.borrow(), vec![at("2027-03-02T10:00:00Z")]);
}

#[test]
fn a_choice_takes_one_path_and_skips_the_others() {
    let folder = tempfile::tempdir().expect("a folder");
    let plan = plan(
        r#"{ "$schema": "vpf/1.1", "wish": "Hired",
             "steps": [
               { "id": "kind", "do": "Employee or contractor?", "by": "person",
                 "choices": ["employee", "contractor"] },
               { "id": "employee", "do": "Contract.", "by": "algorithm", "run": "echo contract",
                 "when": { "kind": "employee" } },
               { "id": "contractor", "do": "Agreement.", "by": "algorithm", "run": "echo agreement",
                 "when": { "kind": "contractor" }, "after": ["kind"] },
               { "id": "done", "do": "Tell.", "by": "algorithm", "run": "echo '[{{employee}}|{{contractor}}]'",
                 "after": ["employee", "contractor"] }
             ] }"#,
    );
    let (agent, mut person) = (no_agent(), Scripted::new(&["  contractor "]));
    let record = Runner::new(folder.path(), &agent, &mut person).run(&plan, "");

    assert_eq!(record.outcome, Outcome::Done);
    assert_eq!(person.asks[0].choices, ["employee", "contractor"]);
    assert_eq!(record.steps[0].answer.as_deref(), Some("contractor"));
    assert!(record.steps[1].skipped);
    assert!(record.steps[1].attempts.is_empty());
    assert!(!record.steps[2].skipped);
    assert_eq!(record.steps[3].answer.as_deref(), Some("[|agreement]"));
}

#[test]
fn an_answer_that_is_not_a_choice_is_refused_with_the_choices() {
    let folder = tempfile::tempdir().expect("a folder");
    let plan = plan(
        r#"{ "$schema": "vpf/1.1", "wish": "Decided",
             "steps": [
               { "id": "go", "do": "Should we go?", "by": "agent", "choices": ["yes", "no"],
                 "proof": { "by": "algorithm", "run": "true" } }
             ] }"#,
    );
    let (agent, requests) = agent(|_, count| said(if count == 0 { "maybe" } else { " yes\n" }));
    let mut person = Scripted::default();
    let record = Runner::new(folder.path(), &agent, &mut person).run(&plan, "");

    assert_eq!(record.outcome, Outcome::Done);
    assert_eq!(record.steps[0].answer.as_deref(), Some("yes"));
    let refused = &record.steps[0].attempts[0].proofs[0];
    assert!(!refused.passed);
    assert!(
        refused
            .points
            .as_deref()
            .unwrap_or_default()
            .contains("yes, no"),
        "{refused:?}"
    );
    let requests = requests.borrow();
    assert!(
        requests[0]
            .prompt
            .trim_end()
            .ends_with("answer with exactly one of: yes, no. Write nothing else."),
        "{}",
        requests[0].prompt
    );
    assert!(
        !requests[0].prompt.contains("answer with what you did"),
        "{}",
        requests[0].prompt
    );
    assert!(
        requests[1].prompt.contains("yes, no"),
        "{}",
        requests[1].prompt
    );
}

#[test]
fn each_item_is_done_and_proven_on_its_own() {
    let folder = tempfile::tempdir().expect("a folder");
    let path = folder.path().to_owned();
    fs::create_dir(path.join("es")).expect("a folder");
    let plan = plan(
        r#"{ "$schema": "vpf/1.1", "wish": "Pages in Spanish",
             "steps": [
               { "id": "pages", "do": "List the pages.", "by": "algorithm", "run": "printf 'a.md\n\n  b.md  \n'" },
               { "id": "translate", "do": "Translate {{item}}.", "by": "agent", "for_each": "pages",
                 "proof": { "by": "algorithm", "needs": [{ "need": "files", "path": "es/{{item}}" }] } },
               { "id": "count", "do": "Count.", "by": "algorithm", "run": "ls es | wc -l" }
             ] }"#,
    );
    let (agent, requests) = agent(move |request, count| {
        let item = if request.prompt.contains("Translate a.md") {
            "a.md"
        } else {
            "b.md"
        };
        // b.md is written only when it is done again.
        if item == "a.md" || count > 1 {
            fs::write(path.join("es").join(item), "hola").expect("a file");
        }
        said(&format!("did {item}"))
    });
    let mut person = Scripted::default();
    let record = Runner::new(folder.path(), &agent, &mut person).run(&plan, "");

    assert_eq!(record.outcome, Outcome::Done);
    let translate = &record.steps[1];
    let answer: Value =
        serde_json::from_str(translate.answer.as_deref().unwrap_or_default()).expect("JSON");
    assert_eq!(answer, serde_json::json!(["did a.md", "did b.md"]));
    assert_eq!(translate.items.len(), 2);
    assert_eq!(translate.items[0].item, "a.md");
    assert_eq!(translate.items[0].attempts.len(), 1);
    assert_eq!(translate.items[1].item, "b.md");
    assert_eq!(translate.items[1].attempts.len(), 2);
    assert_eq!(requests.borrow().len(), 3);
    assert_eq!(record.steps[2].answer.as_deref(), Some("2"));
    let heard = person.all();
    assert!(
        heard.contains("Step 2 · translate (b.md): Translate b.md."),
        "{heard}"
    );
    assert!(!heard.contains("{{item}}"), "{heard}");
}

#[test]
fn items_of_a_json_list_and_fields_of_a_json_answer_are_filled() {
    let folder = tempfile::tempdir().expect("a folder");
    let plan = plan(
        r#"{ "$schema": "vpf/1.1", "wish": "Greeted",
             "steps": [
               { "id": "people", "do": "List.", "by": "algorithm",
                 "run": "echo '[{\"name\":\"Ana\",\"mail\":\"a@x\"},{\"name\":\"Bo\"},\"Cy\"]'" },
               { "id": "greet", "do": "Greet.", "by": "algorithm", "for_each": "people",
                 "run": "echo 'hi {{item.name}} {{ item.mail }}' ; echo '{{item}}' > last" },
               { "id": "deep", "do": "Deep.", "by": "algorithm", "run": "echo '{\"a\":{\"b\":\"deep\"},\"n\":2}'",
                 "after": [] },
               { "id": "use", "do": "Use.", "by": "algorithm", "run": "echo '{{deep.a.b}}-{{deep.n}}-{{deep.none}}-{{deep}}'",
                 "after": ["deep"] }
             ] }"#,
    );
    let (agent, mut person) = (no_agent(), Scripted::default());
    let record = Runner::new(folder.path(), &agent, &mut person).run(&plan, "");

    assert_eq!(record.outcome, Outcome::Done);
    let answer: Value =
        serde_json::from_str(record.steps[1].answer.as_deref().unwrap_or_default()).expect("JSON");
    assert_eq!(answer, serde_json::json!(["hi Ana a@x", "hi Bo", "hi"]));
    assert_eq!(
        record.steps[1].items[0].item,
        r#"{"mail":"a@x","name":"Ana"}"#
    );
    assert_eq!(record.steps[1].items[2].item, "Cy");
    assert_eq!(
        record.steps[3].answer.as_deref(),
        Some(r#"deep-2--{"a":{"b":"deep"},"n":2}"#)
    );
}

#[test]
fn a_step_for_named_people_is_given_to_them() {
    let folder = tempfile::tempdir().expect("a folder");
    let plan = plan(
        r#"{ "$schema": "vpf/1.1", "wish": "Signed",
             "steps": [
               { "id": "signer", "do": "Who signs?", "by": "algorithm", "run": "echo dra-lucia" },
               { "id": "review", "do": "Review it.", "by": "person", "person": ["carlos", "marta"] },
               { "id": "sign", "do": "Sign it.", "by": "person", "person": "{{signer}}",
                 "proof": { "by": "person", "person": "editor", "ask": "Is it signed?" } },
               { "id": "mine", "do": "Read it.", "by": "person" }
             ] }"#,
    );
    let (agent, mut person) = (no_agent(), Scripted::new(&["ok", "signed", "yes", "read"]));
    let record = Runner::new(folder.path(), &agent, &mut person).run(&plan, "");

    assert_eq!(record.outcome, Outcome::Done);
    assert_eq!(person.asks[0].people, ["carlos", "marta"]);
    assert_eq!(person.asks[1].people, ["dra-lucia"]);
    assert_eq!(person.asks[2].people, ["editor"]);
    assert_eq!(person.asks[3].people, Vec::<String>::new());
}

const REPORT: &str = r#"{ "$schema": "vpf/1.1", "wish": "The report",
     "steps": [
       { "id": "intro",   "do": "Intro.", "by": "algorithm", "run": "echo intro >> log; echo intro", "after": [] },
       { "id": "numbers", "do": "Write the numbers.", "by": "agent", "after": [],
         "proof": { "by": "algorithm", "run": "true" } },
       { "id": "ending",  "do": "Ending.", "by": "algorithm", "run": "echo ending >> log; echo ending", "after": [] },
       { "id": "report",  "do": "Join.", "by": "algorithm", "after": ["intro", "numbers", "ending"],
         "run": "echo report >> log; echo {{intro}} {{numbers}} {{ending}}",
         "proof": PROOF }
     ] }"#;

fn report(proof: &str) -> vpf::Plan {
    plan(&REPORT.replace("PROOF", proof))
}

#[test]
fn a_person_sends_refused_work_back_to_the_step_it_is_about() {
    let folder = tempfile::tempdir().expect("a folder");
    let plan = report(
        r#"{ "by": "person", "ask": "Is the report right?", "back_to": ["intro", "numbers", "ending"] }"#,
    );
    let (agent, requests) = agent(|_, count| said(&format!("N{count}")));
    let mut person = Scripted::new(&["no>numbers: the numbers are wrong", "yes"]);
    let record = Runner::new(folder.path(), &agent, &mut person).run(&plan, "");

    assert_eq!(record.outcome, Outcome::Done);
    assert_eq!(person.asks[0].back_to, ["intro", "numbers", "ending"]);
    let requests = requests.borrow();
    assert_eq!(requests.len(), 2);
    assert!(
        requests[1].prompt.contains("the numbers are wrong"),
        "{}",
        requests[1].prompt
    );
    // The intro and the ending wait for none of each other, so they are written at the same time.
    assert_eq!(
        lines(folder.path()),
        ["ending", "intro", "report", "report"]
    );
    let report = &record.steps[3];
    assert_eq!(report.answer.as_deref(), Some("intro N1 ending"));
    assert_eq!(report.attempts.len(), 2);
    assert_eq!(report.attempts[0].back, ["numbers"]);
    assert_eq!(record.steps[1].attempts.len(), 2);
    assert_eq!(record.steps[0].attempts.len(), 1);
}

#[test]
fn a_command_names_the_steps_to_send_back_on_its_first_lines() {
    let folder = tempfile::tempdir().expect("a folder");
    let plan = report(
        r#"{ "by": "algorithm", "run": "if [ -f ok ]; then exit 0; fi; touch ok; printf 'numbers\nthe totals are missing\n'; exit 1",
             "back_to": ["intro", "numbers", "ending"] }"#,
    );
    let (agent, requests) = agent(|_, count| said(&format!("N{count}")));
    let mut person = Scripted::default();
    let record = Runner::new(folder.path(), &agent, &mut person).run(&plan, "");

    assert_eq!(record.outcome, Outcome::Done);
    let requests = requests.borrow();
    assert_eq!(requests.len(), 2);
    assert!(
        requests[1].prompt.contains("the totals are missing"),
        "{}",
        requests[1].prompt
    );
    assert_eq!(record.steps[3].attempts[0].back, ["numbers"]);
    assert_eq!(record.steps[3].answer.as_deref(), Some("intro N1 ending"));
}

#[test]
fn an_agent_names_the_steps_to_send_back_in_its_points() {
    let folder = tempfile::tempdir().expect("a folder");
    let plan = report(
        r#"{ "by": "agent", "check": "The parts agree.", "back_to": ["intro", "numbers", "ending"] }"#,
    );
    let (agent, requests) = agent(|request, count| match request.role {
        Role::Judge if count == 1 => said("FAIL\nThe totals do not add up.\nBack to: numbers"),
        Role::Judge => said("PASS"),
        _ => said(&format!("N{count}")),
    });
    let mut person = Scripted::default();
    let record = Runner::new(folder.path(), &agent, &mut person).run(&plan, "");

    assert_eq!(record.outcome, Outcome::Done);
    let requests = requests.borrow();
    assert!(
        requests[1].prompt.contains("Back to:"),
        "{}",
        requests[1].prompt
    );
    assert!(
        requests[1].prompt.contains("intro, numbers, ending"),
        "{}",
        requests[1].prompt
    );
    assert!(
        requests[2].prompt.contains("The totals do not add up."),
        "{}",
        requests[2].prompt
    );
    assert_eq!(record.steps[3].attempts[0].back, ["numbers"]);
}

#[test]
fn with_no_step_chosen_the_work_goes_back_to_its_own_step() {
    let folder = tempfile::tempdir().expect("a folder");
    let plan = report(
        r#"{ "by": "person", "ask": "Is the report right?", "back_to": ["intro", "numbers", "ending"] }"#,
    );
    let (agent, requests) = agent(|_, count| said(&format!("N{count}")));
    let mut person = Scripted::new(&["no: try again", "yes"]);
    let record = Runner::new(folder.path(), &agent, &mut person).run(&plan, "");

    assert_eq!(record.outcome, Outcome::Done);
    assert_eq!(requests.borrow().len(), 1);
    // The intro and the ending wait for none of each other, so they are written at the same time.
    assert_eq!(
        lines(folder.path()),
        ["ending", "intro", "report", "report"]
    );
    assert_eq!(record.steps[3].attempts[0].back, Vec::<String>::new());
}

#[test]
fn work_sent_back_counts_toward_the_repeats_of_the_refused_step() {
    let folder = tempfile::tempdir().expect("a folder");
    let plan = plan(
        &REPORT
            .replace(
                "PROOF",
                r#"{ "by": "person", "ask": "Right?", "back_to": ["numbers"] }"#,
            )
            .replace(
                r#""wish": "The report","#,
                r#""wish": "The report", "limits": { "repeats": 2 },"#,
            ),
    );
    let (agent, _) = agent(|_, count| said(&format!("N{count}")));
    let mut person = Scripted::new(&["no>numbers: wrong", "no>numbers: still wrong", "no"]);
    let record = Runner::new(folder.path(), &agent, &mut person).run(&plan, "");

    let Outcome::Stopped(reason) = &record.outcome else {
        panic!("the run went on");
    };
    assert!(reason.contains("report"), "{reason}");
    assert!(person.all().contains("refused 2 times"), "{}", person.all());
}

#[test]
fn a_step_waits_for_its_time() {
    let folder = tempfile::tempdir().expect("a folder");
    let plan = plan(
        r#"{ "$schema": "vpf/1.1", "wish": "A house",
             "steps": [
               { "id": "slab",  "do": "Pour.", "by": "algorithm", "run": "echo slab" },
               { "id": "walls", "do": "Raise.", "by": "algorithm", "run": "echo walls", "not_before": "P7D" },
               { "id": "roof",  "do": "Roof.", "by": "algorithm", "run": "echo roof",
                 "not_before": "2027-03-20T07:00-03:00" },
               { "id": "paint", "do": "Paint.", "by": "algorithm", "run": "echo paint",
                 "not_before": "2027-03-01T00:00Z" }
             ] }"#,
    );
    let (agent, mut person) = (no_agent(), Scripted::default());
    let clock = TestClock::at("2027-03-01T10:00:00Z");
    let record = {
        let mut runner = Runner::new(folder.path(), &agent, &mut person);
        runner.clock(Box::new(clock.clone()));
        runner.run(&plan, "")
    };

    assert_eq!(record.outcome, Outcome::Done);
    assert_eq!(
        *clock.waits.borrow(),
        vec![at("2027-03-08T10:00:00Z"), at("2027-03-20T10:00:00Z")]
    );
    assert!(person.all().contains("walls"), "{}", person.all());
    assert!(person.all().contains("Waiting until"), "{}", person.all());
}

const LATE: &str = r#"{ "$schema": "vpf/1.1", "wish": "Written",
     "steps": [
       { "id": "draft", "do": "Draft.", "by": "agent", "deadline": "PT1H",
         "proof": { "by": "algorithm", "needs": [{ "need": "files", "path": "draft.md" }] } },
       { "id": "send", "do": "Send.", "by": "algorithm", "run": "echo sent [{{draft}}]" }
     ] }"#;

fn late(reply: &str) -> (vpf_runner::Record, Scripted) {
    let folder = tempfile::tempdir().expect("a folder");
    let clock = TestClock::at("2027-03-01T10:00:00Z");
    let moved = clock.clone();
    let (agent, _) = agent(move |_, _| {
        moved.pass(SignedDuration::from_hours(2));
        said("not yet")
    });
    let mut person = Scripted::new(&[reply]);
    let record = {
        let mut runner = Runner::new(folder.path(), &agent, &mut person);
        runner.clock(Box::new(clock));
        runner.run(&plan(LATE), "")
    };
    (record, person)
}

#[test]
fn a_step_past_its_deadline_may_be_left_out() {
    let (record, person) = late("go on without it");

    assert_eq!(record.outcome, Outcome::Done);
    assert!(person.all().contains("deadline"), "{}", person.all());
    assert!(record.steps[0].skipped);
    assert_eq!(record.steps[0].attempts.len(), 1);
    assert_eq!(record.steps[1].answer.as_deref(), Some("sent []"));
    assert_eq!(record.decisions[0].answer, "go on without it");
}

#[test]
fn a_step_past_its_deadline_may_stop_the_run() {
    let (record, _) = late("stop the run");

    let Outcome::Stopped(reason) = &record.outcome else {
        panic!("the run went on");
    };
    assert!(reason.contains("draft"), "{reason}");
}

#[test]
fn the_run_stops_at_its_deadline() {
    let folder = tempfile::tempdir().expect("a folder");
    let plan = plan(
        r#"{ "$schema": "vpf/1.1", "wish": "Soon", "limits": { "deadline": "PT1H" },
             "steps": [ { "id": "later", "do": "Later.", "by": "algorithm", "run": "echo later", "not_before": "PT2H" } ] }"#,
    );
    let (agent, mut person) = (no_agent(), Scripted::default());
    let clock = TestClock::at("2027-03-01T10:00:00Z");
    let mut runner = Runner::new(folder.path(), &agent, &mut person);
    runner.clock(Box::new(clock));
    let record = runner.run(&plan, "");

    let Outcome::Stopped(reason) = &record.outcome else {
        panic!("the run went on");
    };
    assert!(reason.contains("deadline"), "{reason}");
    assert!(record.steps[0].attempts.is_empty());
}

#[test]
fn an_agent_named_by_an_empty_reference_is_asked_of_the_person() {
    let folder = tempfile::tempdir().expect("a folder");
    let plan = plan(
        r#"{ "$schema": "vpf/1.1", "wish": "Written",
             "steps": [
               { "id": "pick", "do": "Pick.", "by": "algorithm", "run": "true" },
               { "id": "write", "do": "Write.", "by": "agent", "agent": "{{pick}}",
                 "proof": { "by": "agent", "agent": "writer", "check": "It is written." } }
             ] }"#,
    );
    let (agent, requests) = agent(|request, _| {
        said(if request.role == Role::Judge {
            "PASS"
        } else {
            "done"
        })
    });
    let mut person = Scripted::new(&["writer", "editor"]);
    let record = Runner::new(folder.path(), &agent, &mut person).run(&plan, "");

    assert_eq!(record.outcome, Outcome::Done, "{}", person.all());
    let requests = requests.borrow();
    assert_eq!(requests[0].agent.as_deref(), Some("writer"));
    // The agent that did the work does not judge it: the person names another.
    assert_eq!(requests[1].agent.as_deref(), Some("editor"));
    assert!(person.all().contains("its own work"), "{}", person.all());
}

#[test]
fn more_than_two_hundred_items_are_asked_first() {
    let folder = tempfile::tempdir().expect("a folder");
    let plan = plan(
        r#"{ "$schema": "vpf/1.1", "wish": "Many",
             "steps": [
               { "id": "lines", "do": "List.", "by": "algorithm", "run": "seq 201" },
               { "id": "each", "do": "Each.", "by": "algorithm", "run": "echo {{item}}", "for_each": "lines" }
             ] }"#,
    );
    let (agent, mut person) = (no_agent(), Scripted::new(&["no"]));
    let record = Runner::new(folder.path(), &agent, &mut person).run(&plan, "");

    assert!(matches!(record.outcome, Outcome::Stopped(_)));
    assert!(person.all().contains("201"), "{}", person.all());
    assert!(record.steps[1].items.is_empty());
}

#[test]
fn a_list_of_no_items_passes_with_an_empty_list() {
    let folder = tempfile::tempdir().expect("a folder");
    let plan = plan(
        r#"{ "$schema": "vpf/1.1", "wish": "None",
             "steps": [
               { "id": "lines", "do": "List.", "by": "algorithm", "run": "true" },
               { "id": "each", "do": "Each.", "by": "algorithm", "run": "echo {{item}}", "for_each": "lines" }
             ] }"#,
    );
    let (agent, mut person) = (no_agent(), Scripted::default());
    let record = Runner::new(folder.path(), &agent, &mut person).run(&plan, "");

    assert_eq!(record.outcome, Outcome::Done);
    assert_eq!(record.steps[1].answer.as_deref(), Some("[]"));
}

#[test]
fn work_sent_back_to_a_step_for_each_item_reaches_every_item() {
    let folder = tempfile::tempdir().expect("a folder");
    let plan = plan(
        r#"{ "$schema": "vpf/1.1", "wish": "Notes and a summary",
             "steps": [
               { "id": "topics", "do": "List.", "by": "algorithm", "run": "printf 'cats\ndogs\n'" },
               { "id": "notes", "do": "Write about {{item}}.", "by": "agent", "for_each": "topics",
                 "proof": { "by": "algorithm", "run": "true" } },
               { "id": "summary", "do": "Sum up.", "by": "algorithm", "run": "echo {{notes}}",
                 "proof": { "by": "person", "ask": "Good?", "back_to": ["notes"] } }
             ] }"#,
    );
    let (agent, requests) = agent(|_, count| said(&format!("note {count}")));
    let mut person = Scripted::new(&["no>notes: say what each one eats", "yes"]);
    let record = Runner::new(folder.path(), &agent, &mut person).run(&plan, "");

    assert_eq!(record.outcome, Outcome::Done);
    let requests = requests.borrow();
    assert_eq!(requests.len(), 4);
    for again in &requests[2..] {
        assert!(
            again.prompt.contains("say what each one eats"),
            "{}",
            again.prompt
        );
    }
    let notes = &record.steps[1];
    assert_eq!(notes.items.len(), 2);
    assert_eq!(notes.items[0].attempts.len(), 2);
    assert_eq!(notes.items[1].attempts.len(), 2);
    // The items are done again at the same time, so either may answer first.
    let mut again: Vec<_> = notes.items.iter().map(|item| item.answer.clone()).collect();
    again.sort();
    assert_eq!(
        again,
        [Some("note 2".to_owned()), Some("note 3".to_owned())]
    );
}

#[test]
fn an_agent_that_explains_its_choice_is_taken_at_the_choice_on_its_last_line() {
    let folder = tempfile::tempdir().expect("a folder");
    let plan = plan(
        r#"{ "$schema": "vpf/1.1", "wish": "Designed",
             "steps": [
               { "id": "design", "do": "Write the design, then answer mac or cloud.", "by": "agent",
                 "choices": ["mac", "cloud"], "proof": { "by": "algorithm", "run": "true" } },
               { "id": "test", "do": "Test.", "by": "algorithm", "run": "echo tested", "when": { "design": "mac" } }
             ] }"#,
    );
    let agent = |_: &vpf_runner::AgentRequest<'_>| {
        Ok(vpf_runner::AgentAnswer {
            text: "The design needs the screen, so it is tested on the Mac.\n\n  mac\n".to_owned(),
            cost: Some(0.0),
        })
    };
    let mut person = Scripted::default();
    let record = Runner::new(folder.path(), &agent, &mut person).run(&plan, "");

    assert_eq!(record.outcome, Outcome::Done, "{}", person.all());
    assert_eq!(record.steps[0].attempts.len(), 1);
    assert_eq!(record.steps[0].answer.as_deref(), Some("mac"));
    assert_eq!(record.steps[1].answer.as_deref(), Some("tested"));
}
