# Avio23 Assignment — Fuel Management System

Everything needed for the **Aeronautical Informatics** 2-hour hands-on session lives in this directory.

## Contents

| File / dir | Audience | Purpose |
|------------|----------|---------|
| [`student-manual.md`](student-manual.md) | Students | Reference manual: what Avio23 is, how the starter kit works, how to build & run, how grading works. Print or PDF for handouts. |
| [`assignment.md`](assignment.md) | Students | The actual assignment task — spec, deliverables, rubric, bonuses. |
| [`tutor-presentation/`](tutor-presentation/) | Tutor | 20-minute Avio23 intro deck (`.pptx`) plus a Markdown outline that mirrors it slide-for-slide. |
| [`starter/`](starter/) | Students | Self-contained Rust crate they edit. Pure Rust, no Docker. Two files to touch: `cpm_f.yaml` and `src/controller.rs`. |

## The 2-hour session at a glance

| Time | Activity | Material |
|------|----------|----------|
| 0:00 – 0:20 | Tutor introduces Avio23 | `tutor-presentation/avio23-intro.pptx` |
| 0:20 – 0:30 | Tutor introduces the assignment | `assignment.md` (project on screen) |
| 0:30 – 0:45 | Students: Part 1 — configuration | `starter/cpm_f.yaml` |
| 0:45 – 1:25 | Students: Part 2 — controller logic | `starter/src/controller.rs` |
| 1:25 – 1:50 | Grading + live demo on the full Docker stack | `cargo test --release` per student |
| 1:50 – 2:00 | Wrap-up, grades, leave | — |

## Reference solution for the tutor

A passing reference implementation lives in [`solution/`](solution/), a sibling
of the starter so the starter folder can still be handed out as-is. It is what
the live `fuel_controller` partition runs:

```
starter/     students edit this     cargo test, offline, 5/100 until they work
solution/    reference solution     runs in the CPM-F partition on the stack
```

`solution/` holds only `src/controller.rs` plus a re-export of the starter's
types, and its `tests/scenarios.rs` replays the same three scenarios the grader
uses. Keep it passing: `cd assignment/solution && cargo test --release`.

### Demo a student's submission on the full stack

The live partition depends on the solution crate, so a submission is one file
copy away:

```bash
cp path/to/student/src/controller.rs assignment/solution/src/controller.rs
tools/up.sh --build
```

`controller.rs` is self-contained by design (it uses only `FuelSensors`,
`FuelActuators`, `FuelIndicators`, `Tank` and the three constants, all
re-exported for it by `solution/src/lib.rs`), so a student file compiles there
unchanged. The IOM telemetry line then shows that student's valve decisions:

```
CPM-F: Total Fuel = 11946.4 kg, Warning = false, Transfer Pump = false,
       Pump Valve = Left, Fill Valve = Right, Refueling = false
```

Before the session, run `tools/up.sh` once: it verifies that every partition
actually started and restarts any node that did not, so a frozen domain does
not surprise you in front of the room. `tools/down.sh` stops the stack.
