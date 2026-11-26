# Issue tracker: Local Markdown

Issues and the spec for this repo live as markdown files in `.scratch/`. There is no GitHub issue tracker and no pull request for this work.

## Conventions

- One feature per directory: `.scratch/<feature-slug>/`
- The delivery spec is `.scratch/delivery/spec.md`
- Implementation issues are one file per ticket at `.scratch/delivery/issues/<NN>-<slug>.md`, numbered from `01`
- Triage state is the `Status:` line near the top of each issue file
- Comments append under a `## Comments` heading at the bottom of the file

Status values:

| Status | Meaning |
| --- | --- |
| `ready-for-agent` | Specified, and not yet claimed |
| `claimed` | An agent is implementing it |
| `resolved` | The behavior is on `edition-delivery` and the comment says how it was proved |
| `needs-info` | Blocked on a missing decision |
| `wontfix` | Will not be done |

## When a skill says "publish to the issue tracker"

Create a new file under `.scratch/<feature-slug>/`.

## When a skill says "fetch the relevant ticket"

Read the file at the referenced path.

## Blocking

A ticket lists `Blocked by:` with the numbers of the tickets that gate it, or `None`. It is unblocked when every listed ticket has `Status: resolved`.

## Resolve

Set `Status:` to `resolved`. Append a `## Comments` entry that names the commit on `edition-delivery` and the command that proved the acceptance criteria. Do not open a pull request.
