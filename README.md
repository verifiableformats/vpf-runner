# VPF runner

The reference runner of the [Verifiable Plan Format](https://verifiableplanformat.org) (VPF). `vpf-run` runs a
plan of VPF 1.1 in a folder, step by step: each step is done by an agent, an algorithm, a person or another plan, and
a step starts only when every step it waits for has passed its proofs.

```sh
cargo install --git https://github.com/verifiableplanformat/runner
vpf-run monthly-sales-report.vpf.json --agent "my-agent" --asked "March"
```

## What it does

- Checks the plan first, with the [Rust SDK](https://github.com/verifiableplanformat/rust-sdk), and does not run a
  plan with problems. Tells the person of any date in the plan that has already passed.
- Starts each step when the steps it waits for are done (`after`, or the step before) and its `not_before` has come.
  While no step can start, it waits for the soonest time.
- Fills each reference before the text is used: `{{id}}`, `{{id.field}}` of a JSON answer, `{{asked}}` and
  `{{item}}`. A skipped step and a missing field give an empty text.
- Takes the path a choice gives: an answer must be one of the step's `choices`, and a step whose `when` names another
  answer is skipped.
- Does a step with `for_each` once for each item of the answer it names, each proven and done again on its own, and
  answers with the JSON list of their answers. Asks the person before more than 200 items.
- Gives a person's step, and a person's proof, to the people it names, filling references such as `{{item}}`.
- Asks the proofs of a step in order. The first that refuses sends the work back to who made it, with the points
  against it, and every proof is asked again from the first. A proof with `back_to` may send it back to earlier
  steps instead: the person picks them, an agent names them on a line `Back to:`, and a command writes their ids
  first, one per line. Those steps are done again with the points, then the steps between, then the refused step.
- After `limits.repeats` refused attempts (3 when absent), asks the person whether to go on.
- When a step passes its `deadline`, asks the person whether to wait until a later one, go on without the step, or
  stop.
- Runs an algorithm's command in the folder. With `on_fail: "agent"`, a failed command goes to an agent, and then
  the same command runs again as the first proof of the agent's work.
- Stops a run at `limits.deadline` or `limits.cost`, and does not start a run once the month's runs of the plan reach
  `limits.month`. It tells the person when four fifths of the month are spent.
- Keeps a record of each run in `.vpf/runs/` in the folder: every step, its answers, each proof asked with its result
  and points, where refused work was sent, the items of a step, the steps skipped, and what the person decided.

This version does one step at a time and keeps its process while a step waits. Keeping the run's state to go on
later, people answering from elsewhere, and new versions of a plan during a run are next.

## Starts

| `start.on` | What `vpf-run` does                                                            |
| ---------- | ------------------------------------------------------------------------------ |
| `asked`    | Runs once now. Asks the person what they ask when the plan names `{{asked}}`.  |
| `request`  | Runs once now. A request is another program running `vpf-run`, and `--asked` is what it carries. |
| `schedule` | Waits for each day of the week or of the month and time, in the computer's time zone, and runs. |
| `every`    | Runs now, then every so many minutes.                                          |
| `files`    | Waits until a file that matches one of the paths changes, and runs.            |

`--runs N` stops a waiting plan after N runs.

## Agents

The runner reaches agents through one command line, given with `--agent` or `VPF_AGENT_COMMAND`. The command runs in
the folder with the prompt on its input, and what it writes to its output is the answer. It is told:

| Variable        | What                                                                      |
| --------------- | ------------------------------------------------------------------------- |
| `VPF_ROLE`      | `work` (do a step), `fix` (fix what stands in a command's way) or `judge` (prove another agent's work). |
| `VPF_AGENT`     | The agent the plan names, or empty.                                       |
| `VPF_MODEL`     | The model the plan names, or empty.                                       |
| `VPF_TOOLS`     | The only kinds of tools the agent may use, joined by commas.              |
| `VPF_FOLDER`    | The folder.                                                               |
| `VPF_COST_FILE` | A file where the command may write what the answer cost, one number per line. |

The command must give the agent only the tools `VPF_TOOLS` names. The runner also checks what it can: an agent whose
tools leave out `write`, and every agent that proves, must not change the folder, and the run stops when one does
(the folder's `.git` and `.vpf` are not counted). A proving agent answers `PASS` or `FAIL` on its first line, and
after `FAIL` the points against the work. When an agent does not write its cost, the run's cost is not measured, and
the person is told when the plan has a cost limit.

## The person

The person is whoever runs `vpf-run`: they answer a person's step, approve work (`yes`, or `no`, what is wrong and
which step it goes back to), and decide when work keeps being refused or a deadline passes. A step for named people
is shown with their names, and the answer typed is theirs. Without an answer, the run stops.

## Library

The crate `vpf-runner` holds the same runner as a library: `Runner` runs a plan with any `Agent` and any `Person`.

## Development

```sh
cargo fmt --all --check
cargo clippy --all-targets -- -D warnings
cargo test
```

Commits follow [Conventional Commits](https://www.conventionalcommits.org) and carry a `Signed-off-by` line.

## License

[Apache License 2.0](LICENSE).
