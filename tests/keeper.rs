//! A host that keeps runs in its own store is handed each thing a run is given as soon as it is kept, so that a
//! run that stops in the middle, the computer going down with it, goes on from that store without asking any of it
//! again.

mod common;

use vpf_runner::{Entry, Keeper, Outcome, Record, Runner};

use common::{Scripted, agent, plan, said};

/// A host's store: the record of each run as it began, and each entry as it was kept.
#[derive(Default)]
struct Store {
    begun: Vec<Record>,
    entries: Vec<Entry>,
}

impl Keeper for Store {
    fn begin(&mut self, record: &Record) {
        self.begun.push(record.clone());
    }

    fn kept(&mut self, entry: &Entry) {
        self.entries.push(entry.clone());
    }
}

const TWO_STEPS: &str = r#"{ "$schema": "vpf/1.1", "wish": "A short text",
     "steps": [
       { "id": "outline", "do": "Outline it.", "by": "agent", "proof": [ { "by": "algorithm", "run": "true" } ] },
       { "id": "text", "do": "Write it from {{outline}}.", "by": "agent", "proof": [ { "by": "algorithm", "run": "true" } ] }
     ] }"#;

fn keys(entries: &[Entry]) -> Vec<&str> {
    entries.iter().map(|entry| entry.key.as_str()).collect()
}

#[test]
fn each_entry_is_handed_out_once_as_it_is_kept() {
    let folder = tempfile::tempdir().expect("a folder");
    let plan = plan(TWO_STEPS);
    let (agent, _) = agent(|request, _| said(&format!("did {}", request.step)));
    let mut person = Scripted::default();
    let mut store = Store::default();
    let record = Runner::new(folder.path(), &agent, &mut person)
        .keeper(&mut store)
        .run(&plan, "");

    assert_eq!(record.outcome, Outcome::Done);
    assert_eq!(store.begun.len(), 1);
    assert_eq!(store.begun[0].id, record.id);
    assert_eq!(store.begun[0].journal, []);
    assert_eq!(store.begun[0].versions.len(), 1);
    assert_eq!(keys(&store.entries), keys(&record.journal));
    assert_eq!(store.entries, record.journal);
}

#[test]
fn a_run_rebuilt_from_its_store_asks_nothing_it_was_given_again() {
    let folder = tempfile::tempdir().expect("a folder");
    let plan = plan(TWO_STEPS);
    let (agent, _) = agent(|request, _| said(&format!("did {}", request.step)));
    let mut person = Scripted::default();
    let mut store = Store::default();
    Runner::new(folder.path(), &agent, &mut person)
        .keeper(&mut store)
        .run(&plan, "");

    // The computer went down right after the agent's outline was kept, before its proof was asked.
    let outline = store
        .entries
        .iter()
        .position(|entry| entry.key == "outline/0/work")
        .expect("the outline was kept");
    let mut rebuilt = store.begun[0].clone();
    rebuilt.add_entries(store.entries[..=outline].iter().cloned());

    let (again, requests) =
        common::agent(|request, _| said(&format!("did {} again", request.step)));
    let mut later = Store::default();
    let record = Runner::new(folder.path(), &again, &mut person)
        .keeper(&mut later)
        .resume(&rebuilt);

    assert_eq!(record.outcome, Outcome::Done);
    let asked: Vec<String> = requests
        .borrow()
        .iter()
        .map(|request| request.step.clone())
        .collect();
    assert_eq!(asked, ["text"], "the outline is not asked again");
    assert_eq!(record.steps[0].answer.as_deref(), Some("did outline"));
    assert_eq!(record.steps[1].answer.as_deref(), Some("did text again"));
    assert_eq!(later.begun.len(), 1);
    assert_eq!(later.begun[0].journal, store.entries[..=outline]);
    let had = keys(&store.entries[..=outline]);
    assert!(
        later
            .entries
            .iter()
            .all(|entry| !had.contains(&entry.key.as_str())),
        "what the store has is not handed out again: {:?}",
        keys(&later.entries)
    );
    assert!(
        later
            .entries
            .iter()
            .any(|entry| entry.key.starts_with("outline/0/proof")),
        "the outline's proof is asked after the run goes on"
    );
}

#[test]
fn the_last_entry_under_a_key_is_the_one_kept() {
    let folder = tempfile::tempdir().expect("a folder");
    let (agent, _) = agent(|_, _| said("done"));
    let mut person = Scripted::default();
    let mut record = Runner::new(folder.path(), &agent, &mut person).run(&plan(TWO_STEPS), "");
    record.journal.clear();
    let at = "2027-03-01T10:00:00Z".parse().expect("a time");
    let entry = |key: &str, value: &str| Entry {
        key: key.to_owned(),
        at,
        by: None,
        value: serde_json::Value::from(value),
    };
    record.add_entries([entry("a/0/work", "first"), entry("b/0/work", "other")]);
    record.add_entries([entry("a/0/work", "second")]);

    assert_eq!(keys(&record.journal), ["a/0/work", "b/0/work"]);
    assert_eq!(record.journal[0].value, "second");
}

#[test]
fn a_closure_can_keep_the_entries() {
    let folder = tempfile::tempdir().expect("a folder");
    let plan = plan(TWO_STEPS);
    let (agent, _) = agent(|_, _| said("done"));
    let mut person = Scripted::default();
    let mut seen = Vec::new();
    let mut keeper = |entry: &Entry| seen.push(entry.key.clone());
    let record = Runner::new(folder.path(), &agent, &mut person)
        .keeper(&mut keeper)
        .run(&plan, "");

    assert_eq!(seen, keys(&record.journal));
}
