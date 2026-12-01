# VPF runner

The reference runner of the [Verifiable Plan Format](https://verifiableplanformat.org) (VPF). `vpf-run` runs a
plan in a folder, step by step: each step is done by an agent, an algorithm, a person or another plan, and the next
step starts only when every proof of the one before has passed.

```sh
cargo install --git https://github.com/verifiableplanformat/runner
vpf-run monthly-sales-report.vpf.json --agent "my-agent" --asked "March"
```

## What it does

- Checks the plan first, with the [Rust SDK](https://github.com/verifiableplanformat/rust-sdk), and does not run a
  plan with problems.
- Does the steps in order and fills each reference, `{{id}}` and `{{asked}}`, before the text is used.
- Asks the proofs of a step in order. The first that refuses sends the work back to who made it, with the points
  against it; the work is done again and every proof is asked again from the first.
- After `limits.repeats` refused attempts (3 when absent), asks the person whether to go on.
- Runs an algorithm's command in the folder. With `on_fail: "agent"`, a failed command goes to an agent, and then
  the same command runs again as the first proof of the agent's work.
- Stops a run at `limits.minutes` (60 when absent) or `limits.cost`, and does not start a run once the month's runs
  of the plan reach `limits.month`. It tells the person when four fifths of the month are spent.
- Keeps a record of each run in `.vpf/runs/` in the folder: each step's answers, each proof asked with its result
  and points, and what the person decided.

## Starts

| `start.on` | What `vpf-run` does                                                            |
| ---------- | ------------------------------------------------------------------------------ |
| `asked`    | Runs once now. Asks the person what they ask when the plan names `{{asked}}`.  |
| `request`  | Runs once now. A request is another program running `vpf-run`, and `--asked` is what it carries. |
| `schedule` | Waits for each day and time, in the computer's time zone, and runs.            |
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

The person is whoever runs `vpf-run`: they answer a person's step, approve work (`yes`, or `no` and what is wrong),
and decide whether to go on when work keeps being refused. Without an answer, the run stops.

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
