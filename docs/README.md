# docs/

Every document lives in a folder that says what kind of document it is — the
same taxonomy as lumina's and lumina-ui's `docs/`. The root holds only this
index; when adding a doc, file it at creation:

| Folder | What lives here | Examples |
|---|---|---|
| `reference/` | Evergreen descriptions of **shipped** systems and standing guidance — written in present tense, amended as the system evolves | `workflow.md`, `DESIGN_SYSTEM.md` |
| `implementation_plans/` | Designs and plans for work **not yet done** (or still in progress), including the living roadmap and long-term vision | `IMPLEMENTATION_PLAN.md`, `VISION.md` |
| `completed/` | Plans whose work has fully landed — moved here from `implementation_plans/` when the work lands, and kept accurate as a record of what was decided and why | `export-navigation-codegen.md`, `live-connect.md` |
| `analyses/` | Point-in-time studies and audits — dated, not maintained | `SECURITY_AUDIT.md` |

(`investigations/` — bug-diagnosis write-ups, as in lumina — appears when the
first one is written.)

Lifecycle rules:

- A plan starts in `implementation_plans/` and moves to `completed/` when the
  work has merged.
- A completed plan is kept true. When later work makes a statement in it wrong,
  correct the statement in place; git history keeps the earlier text. A
  decision that was withdrawn or superseded is not erased: mark it where it
  stands with a dated note saying what replaced it and why, so a reader learns
  it no longer holds without reading the log — and does not propose it again.
- If a completed feature deserves living documentation, that is a **new** doc
  in `reference/` describing the system as built, not the old plan.
- Analyses don't move; they are snapshots of when they were taken.
