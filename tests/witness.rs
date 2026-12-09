//! What a proof is shown of the work it proves: the work's answer, what already passed and the files the work changed.

mod common;

use std::fs;

use vpf_runner::{Outcome, Role, Runner};

use common::{Scripted, agent, plan, said};

#[test]
fn the_agent_that_proves_a_fix_sees_the_command_pass_and_the_files_changed() {
    let folder = tempfile::tempdir().expect("a folder");
    let path = folder.path().to_owned();
    fs::write(path.join("untouched.txt"), "as it was").expect("a file");
    let plan = plan(
        r#"{ "$schema": "vpf/1.1", "wish": "The build is green again",
             "steps": [
               { "id": "build", "do": "Build the project.", "by": "algorithm", "run": "test -f fixed.txt",
                 "on_fail": "agent",
                 "proof": { "by": "agent", "check": "The fix changes the code that was wrong." } }
             ] }"#,
    );
    let (agent, requests) = agent(move |request, _| match request.role {
        Role::Fix => {
            fs::write(path.join("fixed.txt"), "fixed").expect("a file");
            said("I wrote fixed.txt.")
        }
        _ => said("PASS"),
    });
    let mut person = Scripted::default();
    let record = Runner::new(folder.path(), &agent, &mut person).run(&plan, "");

    assert_eq!(record.outcome, Outcome::Done);
    let requests = requests.borrow();
    let judged = &requests
        .iter()
        .find(|request| request.role == Role::Judge)
        .expect("a judge")
        .prompt;
    assert!(
        judged.contains("`test -f fixed.txt` ended with 0"),
        "{judged}"
    );
    assert!(judged.contains("fixed.txt"), "{judged}");
    assert!(!judged.contains("untouched.txt"), "{judged}");
}

#[test]
fn the_agent_that_proves_work_sees_what_passed_before_it() {
    let folder = tempfile::tempdir().expect("a folder");
    let path = folder.path().to_owned();
    let plan = plan(
        r#"{ "$schema": "vpf/1.1", "wish": "A short note",
             "steps": [
               { "id": "note", "do": "Write note.md.", "by": "agent", "tools": ["read", "write"],
                 "proof": [
                   { "by": "algorithm", "needs": [{ "need": "files", "path": "note.md" }] },
                   { "by": "algorithm", "run": "test -s note.md" },
                   { "by": "agent", "check": "note.md is short." }
                 ] }
             ] }"#,
    );
    let (agent, requests) = agent(move |request, _| match request.role {
        Role::Work => {
            fs::write(path.join("note.md"), "A note.").expect("a file");
            said("Written.")
        }
        _ => said("PASS"),
    });
    let mut person = Scripted::default();
    let record = Runner::new(folder.path(), &agent, &mut person).run(&plan, "");

    assert_eq!(record.outcome, Outcome::Done);
    let requests = requests.borrow();
    let judged = &requests[1].prompt;
    assert_eq!(requests[1].role, Role::Judge);
    assert!(judged.contains("Already passed"), "{judged}");
    assert!(
        judged.contains("`test -s note.md` ended with 0"),
        "{judged}"
    );
    assert!(judged.contains("These are there: `note.md`"), "{judged}");
    assert!(judged.contains("Files the work changed"), "{judged}");
}

#[test]
fn the_person_who_proves_work_sees_its_answer() {
    let folder = tempfile::tempdir().expect("a folder");
    let plan = plan(
        r#"{ "$schema": "vpf/1.1", "wish": "The role posted",
             "steps": [
               { "id": "post", "do": "Post the role.", "by": "agent",
                 "proof": { "by": "person", "ask": "Is the role posted as written?" } }
             ] }"#,
    );
    let (agent, _) =
        agent(|_, _| said("I could not post it: I have no account on the job boards."));
    let mut person = Scripted::new(&["yes"]);
    let record = Runner::new(folder.path(), &agent, &mut person).run(&plan, "");

    assert_eq!(record.outcome, Outcome::Done);
    let question = &person.asks[0].question;
    assert!(
        question.starts_with("Is the role posted as written?"),
        "{question}"
    );
    assert!(question.contains("I could not post it"), "{question}");
}

#[test]
fn the_agent_that_proves_work_gets_the_tools_its_proof_names() {
    let folder = tempfile::tempdir().expect("a folder");
    let plan = plan(
        r#"{ "$schema": "vpf/1.1", "wish": "A brief with sources",
             "steps": [
               { "id": "brief", "do": "Write brief.md.", "by": "agent", "tools": ["read", "write", "internet"],
                 "proof": [
                   { "by": "agent", "check": "Its sources say it.", "tools": ["read", "internet"] },
                   { "by": "agent", "check": "It is short." }
                 ] }
             ] }"#,
    );
    let (agent, requests) = agent(|request, _| match request.role {
        Role::Work => said("Written."),
        _ => said("PASS"),
    });
    let mut person = Scripted::default();
    let record = Runner::new(folder.path(), &agent, &mut person).run(&plan, "");

    assert_eq!(record.outcome, Outcome::Done);
    let requests = requests.borrow();
    let judges: Vec<_> = requests.iter().filter(|r| r.role == Role::Judge).collect();
    assert_eq!(judges.len(), 2);
    assert_eq!(judges[0].tools, vec!["read", "internet"]);
    assert_eq!(judges[1].tools, vec!["read"]);
}

#[test]
fn the_agent_that_proves_a_fix_sees_the_lines_it_changed() {
    let folder = tempfile::tempdir().expect("a folder");
    let path = folder.path().to_owned();
    fs::write(
        path.join("invoice.py"),
        "def total(price, count):\n    return price + count\n",
    )
    .expect("a file");
    fs::write(path.join("photo.png"), [0_u8, 159, 146, 150]).expect("a file");
    let plan = plan(
        r#"{ "$schema": "vpf/1.1", "wish": "The build is green again",
             "steps": [
               { "id": "build", "do": "Build the project.", "by": "algorithm",
                 "run": "grep -q 'price \\* count' invoice.py", "on_fail": "agent",
                 "proof": { "by": "agent", "check": "The fix changes the code that was wrong." } }
             ] }"#,
    );
    let (agent, requests) = agent(move |request, _| match request.role {
        Role::Fix => {
            fs::write(
                path.join("invoice.py"),
                "def total(price, count):\n    return price * count\n",
            )
            .expect("a file");
            fs::write(path.join("photo.png"), [0_u8, 1, 2, 3]).expect("a file");
            said("I fixed total.")
        }
        _ => said("PASS"),
    });
    let mut person = Scripted::default();
    let record = Runner::new(folder.path(), &agent, &mut person).run(&plan, "");

    assert_eq!(record.outcome, Outcome::Done);
    let requests = requests.borrow();
    let judged = &requests
        .iter()
        .find(|request| request.role == Role::Judge)
        .expect("a judge")
        .prompt;
    assert!(judged.contains("-    return price + count"), "{judged}");
    assert!(judged.contains("+    return price * count"), "{judged}");
    assert!(judged.contains("photo.png"), "{judged}");
    assert!(!judged.contains("+\u{0}"), "{judged}");
}

#[test]
fn the_agent_that_proves_work_judges_only_its_check() {
    let folder = tempfile::tempdir().expect("a folder");
    let plan = plan(
        r#"{ "$schema": "vpf/1.1", "wish": "A note",
             "steps": [
               { "id": "note", "do": "Say hello.", "by": "agent",
                 "proof": [
                   { "by": "algorithm", "run": "true" },
                   { "by": "agent", "check": "It says hello." }
                 ] }
             ] }"#,
    );
    let (agent, requests) = agent(|request, _| match request.role {
        Role::Work => said("Hello."),
        _ => said("PASS"),
    });
    let mut person = Scripted::default();
    Runner::new(folder.path(), &agent, &mut person).run(&plan, "");

    let requests = requests.borrow();
    let judged = &requests[1].prompt;
    assert!(
        judged.contains("Judge only whether this is true"),
        "{judged}"
    );
    assert!(
        judged.contains("What already passed is settled"),
        "{judged}"
    );
}

#[test]
fn the_agent_that_proves_work_is_not_shown_the_folders_the_host_keeps() {
    let folder = tempfile::tempdir().expect("a folder");
    let path = folder.path().to_owned();
    let plan = plan(
        r#"{ "$schema": "vpf/1.1", "wish": "A short note",
             "steps": [
               { "id": "note", "do": "Write note.md.", "by": "agent", "tools": ["read", "write"],
                 "proof": { "by": "agent", "check": "note.md is short." } }
             ] }"#,
    );
    let (agent, requests) = agent(move |request, count| {
        fs::create_dir_all(path.join(".host")).expect("a folder");
        fs::write(path.join(".host").join(format!("{count}.jsonl")), "{}").expect("a file");
        if request.role == Role::Work {
            fs::write(path.join("note.md"), "A note.").expect("a file");
        }
        said("PASS")
    });
    let mut person = Scripted::default();
    let record = Runner::new(folder.path(), &agent, &mut person)
        .leave_out(".host")
        .run(&plan, "");

    assert_eq!(record.outcome, Outcome::Done);
    let requests = requests.borrow();
    let judged = &requests[1].prompt;
    assert!(judged.contains("note.md"), "{judged}");
    assert!(!judged.contains(".host"), "{judged}");
}
