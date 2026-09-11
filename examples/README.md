# Export goldens

These are not hand-written examples. Each directory is the exact output of the
export code generator for one fixture project, committed verbatim:

| Example | Fixture |
|---|---|
| `export_fixture/` | three screens, navigation, two named events |
| `export_minimal/` | one screen, no events |

They live under `examples/` so that `cargo check --all-targets` compiles them
against the real `lumina-ui`. That is what proves a generated project still
builds, and it is worth stating why it takes this shape:

- `src/export/mod.rs`'s golden tests assert the generator's output equals these
  files, byte for byte.
- The ordinary build compiles these files.

Together those close the loop — output matches the golden, the golden compiles,
so the output compiles. Nothing shells out to a second `cargo`, and the check
costs about a second because it shares the workspace's artifacts. Before this,
the equivalent test built `lumina-ui` into a target directory of its own, took
38 seconds cold, and was `#[ignore]`d — so it was not running when `gap` began
taking a `Space` step and the generator went on emitting `.gap(12.0)`.

**Do not edit these by hand.** They are regenerated:

```sh
BLESS=1 cargo test export   # rewrite the goldens, then read the diff
```

A change here should always be a change you made in `src/export/codegen.rs`.
Because they are also real, runnable apps, `cargo run --example export_minimal`
shows you what an exported project actually looks like.
