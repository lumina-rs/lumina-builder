# docs/

Every document lives in a folder that says what kind of document it is — the
same taxonomy as lumina's and lumina-ui's `docs/`. The root holds only this
index; when adding a doc, file it at creation:

| Folder | What lives here | Examples |
|---|---|---|
| `reference/` | Evergreen descriptions of **shipped** systems and standing guidance — written in present tense, amended as the system evolves | `workflow.md`, `DESIGN_SYSTEM.md` |
| `implementation_plans/` | Designs and plans for work **not yet done** (or still in progress), including the living roadmap and long-term vision | `IMPLEMENTATION_PLAN.md`, `VISION.md`, `live-connect.md` |
| `completed/` | Plans whose work has fully landed — moved here verbatim from `implementation_plans/` as a record of what was decided and why | `export-navigation-codegen.md` |
| `analyses/` | Point-in-time studies and audits — dated, not maintained | `SECURITY_AUDIT.md` |

(`investigations/` — bug-diagnosis write-ups, as in lumina — appears when the
first one is written.)

Lifecycle rules:

- A plan starts in `implementation_plans/` and moves to `completed/` when the
  work has merged — move, don't rewrite; the plan is a historical record.
- If a completed feature deserves living documentation, that is a **new** doc
  in `reference/` describing the system as built, not the old plan.
- Analyses don't move; they are snapshots of when they were taken.
