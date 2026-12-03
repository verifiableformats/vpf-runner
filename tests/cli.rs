//! The `vpf-run` command.

use std::fs;
use std::io::Write as _;
use std::path::Path;
use std::process::{Command, Output, Stdio};

fn run(folder: &Path, args: &[&str], input: &str) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_vpf-run"))
        .args(args)
        .current_dir(folder)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("vpf-run starts");
    child
        .stdin
        .take()
        .expect("stdin")
        .write_all(input.as_bytes())
        .expect("input");
    child.wait_with_output().expect("vpf-run ends")
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

#[test]
fn a_plan_runs_with_an_agent_command_and_a_person() {
    let folder = tempfile::tempdir().expect("a folder");
    fs::write(
        folder.path().join("note.vpf.json"),
        r#"{ "$schema": "vpf/1.1", "wish": "A note",
             "steps": [
               { "id": "topic", "do": "What should the note be about?", "by": "person" },
               { "id": "note", "do": "Write a note about {{topic}} in note.md.", "by": "agent",
                 "proof": [ { "by": "algorithm", "needs": [{ "need": "files", "path": "note.md" }] },
                            { "by": "person", "ask": "Is the note good?" } ] }
             ] }"#,
    )
    .expect("a plan");
    let agent = r##"prompt=$(cat); echo "$prompt" > prompt.txt; echo "# Note" > note.md; echo 0.01 >> "$VPF_COST_FILE"; echo "I wrote note.md""##;
    let output = run(
        folder.path(),
        &["note.vpf.json", "--agent", agent],
        "the garden\nyes\n",
    );
    let out = text(&output.stdout);

    assert!(output.status.success(), "{out}\n{}", text(&output.stderr));
    assert!(out.contains("What should the note be about?"), "{out}");
    assert!(out.contains("Is the note good?"), "{out}");
    assert!(out.contains("Done"), "{out}");
    let prompt = fs::read_to_string(folder.path().join("prompt.txt")).expect("the prompt");
    assert!(
        prompt.contains("Write a note about the garden in note.md."),
        "{prompt}"
    );
    let records: Vec<_> = fs::read_dir(folder.path().join(".vpf/runs"))
        .expect("records")
        .collect();
    assert_eq!(records.len(), 1);
    let record =
        fs::read_to_string(records[0].as_ref().expect("a record").path()).expect("a record");
    let record: serde_json::Value = serde_json::from_str(&record).expect("JSON");
    assert_eq!(record["outcome"], "done");
    assert_eq!(record["plan"], "note");
    assert_eq!(record["steps"][1]["answer"], "I wrote note.md");
    assert!((record["cost"].as_f64().expect("a cost") - 0.01).abs() < 1e-9);
}

#[test]
fn a_plan_with_problems_does_not_run() {
    let folder = tempfile::tempdir().expect("a folder");
    fs::write(
        folder.path().join("bad.vpf.json"),
        r#"{ "$schema": "vpf/1.1", "wish": "W", "steps": [ { "id": "a", "do": "A.", "by": "agent" } ] }"#,
    )
    .expect("a plan");
    let output = run(folder.path(), &["bad.vpf.json"], "");

    assert_eq!(output.status.code(), Some(1));
    assert!(
        text(&output.stdout).contains("proof.missing"),
        "{}",
        text(&output.stdout)
    );
    assert!(!folder.path().join(".vpf").exists());
}

#[test]
fn a_plan_that_needs_an_agent_asks_for_one() {
    let folder = tempfile::tempdir().expect("a folder");
    fs::write(
        folder.path().join("a.vpf.json"),
        r#"{ "$schema": "vpf/1.1", "wish": "W",
             "steps": [ { "id": "a", "do": "A.", "by": "agent", "proof": { "by": "person" } } ] }"#,
    )
    .expect("a plan");
    let output = run(folder.path(), &["a.vpf.json"], "");

    assert_eq!(output.status.code(), Some(2));
    assert!(
        text(&output.stderr).contains("--agent"),
        "{}",
        text(&output.stderr)
    );
}

#[test]
fn a_stopped_run_ends_with_one() {
    let folder = tempfile::tempdir().expect("a folder");
    fs::write(
        folder.path().join("red.vpf.json"),
        r#"{ "$schema": "vpf/1.1", "wish": "Green", "limits": { "repeats": 1 },
             "steps": [ { "id": "test", "do": "Test.", "by": "algorithm", "run": "echo red; exit 1" } ] }"#,
    )
    .expect("a plan");
    let output = run(folder.path(), &["red.vpf.json"], "no\n");
    let out = text(&output.stdout);

    assert_eq!(output.status.code(), Some(1), "{out}");
    assert!(out.contains("red"), "{out}");
    assert!(out.contains("Stopped"), "{out}");
}

#[test]
fn a_scheduled_plan_runs_as_many_times_as_asked() {
    let folder = tempfile::tempdir().expect("a folder");
    fs::create_dir(folder.path().join("inbox")).expect("a folder");
    fs::write(
        folder.path().join("watch.vpf.json"),
        r#"{ "$schema": "vpf/1.1", "wish": "Counted", "start": { "on": "files", "paths": ["inbox/*.csv"] },
             "steps": [ { "id": "count", "do": "Count.", "by": "algorithm", "run": "ls inbox | wc -l" } ] }"#,
    )
    .expect("a plan");
    let inbox = folder.path().join("inbox");
    let writer = std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(600));
        fs::write(inbox.join("a.csv"), "1").expect("a file");
    });
    let output = run(
        folder.path(),
        &["watch.vpf.json", "--runs", "1", "--poll-ms", "100"],
        "",
    );
    writer.join().expect("the writer");
    let out = text(&output.stdout);

    assert!(output.status.success(), "{out}\n{}", text(&output.stderr));
    assert!(out.contains("Waiting"), "{out}");
    assert!(out.contains("Done"), "{out}");
}

#[test]
fn a_person_picks_from_the_choices_and_sends_work_back() {
    let folder = tempfile::tempdir().expect("a folder");
    fs::write(
        folder.path().join("pick.vpf.json"),
        r#"{ "$schema": "vpf/1.1", "wish": "Picked",
             "steps": [
               { "id": "kind", "do": "Which kind?", "by": "person", "choices": ["tea", "coffee"] },
               { "id": "cup", "do": "Pour {{kind}}.", "by": "algorithm", "run": "echo {{kind}} >> cups; echo {{kind}}",
                 "proof": { "by": "person", "ask": "Is it right?", "back_to": ["kind"] } }
             ] }"#,
    )
    .expect("a plan");
    let output = run(
        folder.path(),
        &["pick.vpf.json"],
        "water\ntea\nno\nnot tea\nkind\ncoffee\nyes\n",
    );
    let out = text(&output.stdout);

    assert!(output.status.success(), "{out}\n{}", text(&output.stderr));
    assert!(out.contains("tea, coffee"), "{out}");
    assert!(out.contains("Send it back to"), "{out}");
    assert!(out.contains("Done"), "{out}");
    assert_eq!(
        fs::read_to_string(folder.path().join("cups")).expect("cups"),
        "tea\ncoffee\n"
    );
}
