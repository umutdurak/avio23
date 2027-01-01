# Avio23 -- Integrated Modular Avionics Teaching Platform

Avio23 is an educational IMA (Integrated Modular Avionics) system that demonstrates how multiple avionics domains are hosted on ARINC 653 computing modules and interconnected over a simulated AFDX network. It is the companion project to [OSAVI](https://github.com/umutdurak/osavi), which teaches how the ARINC 653 kernel itself is built.

## Architecture (Option C: Multi-Partition CPM with Network I/O Gateways)

```
                    +--------------------+
                    |  sim_gateway (IOM) |
                    |     172.20.0.2     |
                    +----------+---------+
                               |
             +-----------------+-----------------+
             |                 |                 |
      +------+------+   +------+------+   +------+------+
      |  CPM-L      |   |  CPM-F      |   |  CPM-A      |
      |  172.20.0.3 |   |  172.20.0.4 |   |  172.20.0.5 |
      +------+------+   +------+------+   +------+------+
             |
      +------+------+
      |  CPM-E      |
      |  172.20.0.6 |
      +-------------+

      +-------------+    udp 49010    +-------------------+
      |  FCC        |<--------------->|  the plant        |
      |  172.20.0.7 |                 |  r-sim + avio-hil |
      +------+------+                 |  (the workstation)|
             |                        +-------------------+
             +------ AFDX to the IOM ------> 172.20.0.2:49000
```

Under Option C, the system is deployed as **17 partitions across 6 physical nodes (Docker containers)**. Each container runs a local instance of the `a653rs-linux` hypervisor to schedule local partitions and wire them together via memory-mapped sampling ports. Inter-node communication is bridged using UDP sockets over a virtual AFDX network:

| Node | Domain | DAL | Partitions (Local Hypervisor) | Description |
|------|--------|-----|----------------------------|-------------|
| **sim_gateway** | IOM (sensor bridge) | C | `sim_gateway` | Reads external simulation UDP packets, maps telemetry signals to CPM ports |
| **fcc_node** | Flight Control | A | `hil_link`, `flight_control` | Owns the frame port of the plant on the workstation and runs the altitude-hold law |
| **cpm_l_node** | Landing Gear | B | `cpm_l_gateway`, `extension_retraction`, `braking`, `steering` | Processes gear lever state, wheel speed/pedal braking, and nose-wheel steering |
| **cpm_f_node** | Fuel | C | `cpm_f_gateway`, `fuel_quantity`, `transfer_pump`, `fuel_controller` | Computes fuel level totalizer, balances the wing tanks, and runs the course assignment's controller |
| **cpm_a_node** | ECS / Air Cond | D | `cpm_a_gateway`, `bleed_air`, `temperature_reg` | Regulates bleed air supply and cabin temperatures |
| **cpm_e_node** | Electrical / Energy | B | `cpm_e_gateway`, `generator_control`, `load_shedding` | Monitors generators & manages battery status / load shedding |

All inter-partition communication within the same CPM uses ARINC 653 **sampling ports** with `a653rs-postcard` serialization. The Network I/O Gateways (`cpm_*_gateway`) on each CPM handle UDP networking with `sim_gateway` and distribute the data to/from the local application partitions.

---

## Project Structure

```
Avio23/
  architecture/               SysML v2 architecture document
  configs/                    Per-CPM hypervisor YAML configs
    gateway.yaml              IOM configuration & scheduled ports
    cpm_l.yaml                Landing Gear configuration & schedule
    cpm_f.yaml                Fuel configuration & schedule
    cpm_a.yaml                ECS configuration & schedule
    cpm_e.yaml                Electrical configuration & schedule
    fcc.yaml                  Flight control computer (link + law) configuration
  implementation/             Rust workspace
    sim_gateway/              IOM gateway crate (generates flight telemetry data)
    cpm_l/                    Landing Gear CPM library and binaries
      src/lib.rs              Data structure definitions
      src/bin/                Partition targets (cpm_l_gateway, braking, etc.)
    cpm_f/                    Fuel CPM library and binaries
    cpm_a/                    ECS CPM library and binaries
    cpm_e/                    Electrical CPM library and binaries
    hil/                      The frame of the plant and the altitude-hold law, shared by the FCC
    fcc/                      Flight control computer partitions (hil_link, flight_control)
  platform/
    a653rs-linux/             ARINC 653 type-2 hypervisor for Linux (DLR)
  assignment/                 Course kit (see "For the classroom" below)
    starter/                  Student crate: edit cpm_f.yaml + controller.rs
    solution/                 Reference solution, run by the live fuel_controller
    tutor-presentation/       Intro deck for the session
  tools/
    up.sh                     Start the stack and verify every partition booted
    down.sh                   Stop the stack
    hil.sh                    Fly the stack against the real plant on this workstation
  Dockerfile                  Multi-stage static musl container build
  docker-compose.yml          Orchestrates virtual AFDX network & static IPAM
```

---

## Prerequisites

- **Docker** and **Docker Compose**
- **Rust** 1.80+ (if working on local crate development)

Because `a653rs-linux` hypervisor depends on Linux-specific cgroups, PID/mount namespaces, and procfs, the workspace must be run inside a Linux virtual environment. Using the provided Docker container orchestration is the recommended layout for both macOS and Windows.

---

## Building and Running

The one command that does the whole thing:

```bash
tools/up.sh --build
```

It builds the image, starts the nodes, then reads the boot logs back and
refuses to pretend everything is fine: a partition whose application failed to
start looks healthy to `docker compose ps` but silently stops publishing
telemetry. If a node is missing a partition the script restarts that node once
and re-checks, and exits non-zero if it is still incomplete. `tools/down.sh`
stops the stack.

The manual equivalent:

```bash
docker compose down                                     # stop any running containers
docker compose build builder                            # compile partitions, build the image
docker compose up -d                                    # launch all nodes
```

### Inspecting Telemetry
To monitor the flight telemetry and verify communication flow, view the logs of the simulation gateway:

```bash
docker compose logs -f sim_gateway
```

This output displays the flight variables (airspeed ramp, gear switch) along with status reports returned from the CPM-L, CPM-F, CPM-A, and CPM-E partitions. The CPM-F line is the one to watch during the course demo:

```
CPM-F: Total Fuel = 11946.4 kg, Warning = false, Transfer Pump = false,
       Pump Valve = Left, Fill Valve = Right, Refueling = false
```

`Pump Valve` is the live `fuel_controller` partition's decision, carried on a
sampling port through the CPM-F gateway to the IOM. The plant gives the two
wing tanks a slow, symmetric imbalance (they never burn at exactly the same
rate), so the valve changes sides every ~30 s rather than standing still.

### Closing the loop with a real plant

Everything above runs on synthetic telemetry: the IOM ramps a fictitious airspeed
and the domains react to it. The flight control computer is where that changes.
`tools/hil.sh` starts the module, then runs the plant of the course —
[`avio-hil`](https://github.com/umutdurak/avio-hil) driven by
[`r-sim`](https://github.com/umutdurak/r-sim) — on this workstation, and the
module flies it:

```bash
tools/hil.sh                    # build, start the stack, fly for 120 s
tools/hil.sh --seconds 300      # fly longer
tools/hil.sh --no-stack         # against a stack that is already up
```

```text
==> flying for 120 s at 25 Hz (one exchange per major frame)
run_framework: Timing: 3000 cycles of 40000 µs, 0 missed; lateness mean 2215 µs, ...
==> the loop
  plant: 1000 ft -> 1050.0 ft, elevator -0.00 deg
  law:   2999 frames back at the plant, 0 errors
==> the module's view (docker compose logs fcc_node | grep 'frames in')
fcc_node-1  |  INFO  Partition: hil_link > HIL link: 3000 frames in, 3000 out, 0 errors, 0 gaps, ...
```

The aircraft climbs the fifty feet of the target within half a minute and then
holds them. The `fcc_node` is two partitions:

| Partition | Window | What it does |
|-----------|--------|--------------|
| `hil_link` | 10 ms at 0 | Owns the datagrams of the plant, decodes them, and answers each one with the last command the law published. Forwards the state to the IOM over the AFDX network. |
| `flight_control` | 3 ms at 12 ms | Runs the altitude-hold law of `osavi` and `avio-hil` in a sampling port instead of a shared variable. |

The frame is the frame of `avio-hil/proto`, byte for byte, with its CRC-16 and
its golden reference vector; `implementation/hil` carries the copy that the
module builds, and its tests fail if the two copies ever disagree. The plant
sends a datagram per major frame, the link answers each one, and the two
counters — frames in, frames out — are the evidence that the loop is closed at
the rate of the schedule. The law of frame *n* goes out in frame *n + 1*,
because `hil_link` runs before `flight_control`: one frame of latency that is a
property of the schedule, not an accident of the code.

The module does not need the plant to run. A stack without one logs
`HIL link: no plant yet, waiting for a frame` once, the law reports `mode stale`
and returns the elevator to neutral, and the IOM falls back to its synthetic
airspeed ramp after two seconds of silence — so the classroom demo of the fuel
domain still works on a laptop with no toolchain. With the plant running, the
IOM takes the altitude and the airspeed of the real aircraft, and the wing tanks
burn at a rate that follows the airspeed.

### A warning you will see

Each CPM prints `Deadline miss of periodic process in partition: <name>` a few
times a second. It is the hypervisor noticing that a partition window expired
before its periodic process went back to sleep; under Docker Desktop on a
laptop this is host scheduling jitter, not a lost control frame. Measured, not
assumed: the `fuel_controller` partition logs once per 25 frames and the
timestamps are 1.000 s apart, and the burn rate it derives from consecutive
frames stays at the plant's 2.50 L/s — no frame is skipped. The message comes
from the vendored hypervisor, so it is left as it is rather than patched here.

---

## Schedule

The local partition execution is scheduled around a periodic **40 ms major frame**.
CPM-F, the one the course uses:

```
| 0ms        4ms        8ms        12ms       16ms              40ms |
| gateway    fuel_qty   pump       controller |      idle          |
| 3ms        3ms        3ms        3ms        |      24ms          |
```

*   **cpm_x_gateway** (3 ms): Synchronizes incoming UDP data with local sampling ports.
*   **Applications** (3 ms each): Process avionics application algorithms.
*   **idle** (24 ms): Margin for growth and worst-case execution time variations.

The flight control computer runs the same 40 ms frame, with the link first so the
law always has the newest state:

```
| 0ms        10ms       12ms  15ms                        40ms |
| hil_link   idle       flight_control |        idle        |
| 10ms       2ms        3ms            |        25ms        |
```

*   **hil_link** (10 ms): receives the plant's datagrams, publishes the state, answers each request. The window is wide because a socket may be empty for a whole frame and a non-blocking drain costs nothing.
*   **flight_control** (3 ms): runs the altitude-hold law in a 3 ms window at 12 ms — the same geometry as the `osavi` kernel demonstration (a 6 ms link, a 6 ms law), stretched to the 25 Hz of the module.

Windows are deliberately generous: they cost nothing (the rest of the frame is
idle) and a 1–2 ms window is where a loaded laptop starts dropping partition
activations.

---

## For the classroom

The two-hour session and everything around it live in
[`assignment/`](assignment/). Students work in `assignment/starter/`, a
self-contained Rust crate that needs no Docker: they fill in the
`fuel_controller` window and ports in `cpm_f.yaml`, implement
`select_source_tank`, and grade themselves with `cargo test --release`.

The same decision logic then runs here, on the full stack, in the fourth CPM-F
partition (`implementation/cpm_f/src/bin/fuel_controller.rs`), which depends on
the *solution* crate rather than the starter:

```
assignment/starter/    students edit this        -> cargo test, offline
assignment/solution/   reference solution        -> the live partition
```

The two crates share their data types (`assignment/solution` depends on
`assignment/starter`), so the run on the bench and the run on the module cannot
disagree about the shape of a frame. To demo a student's submission, replace
one file and rebuild:

```bash
cp path/to/student/src/controller.rs assignment/solution/src/controller.rs
tools/up.sh --build
```

`controller.rs` is self-contained by design — it uses only `FuelSensors`,
`FuelActuators`, `FuelIndicators`, `Tank` and the three constants, all
re-exported for it — so a student file compiles in the solution crate
unchanged. The reference solution passes the same three scenarios the grader
uses (`assignment/solution/tests/scenarios.rs`), which is how the demo is kept
honest.

## Relationship to OSAVI

| Concern | OSAVI | Avio23 (Option C) |
|---------|-------|-------------------|
| **What it teaches** | How to build the ARINC 653 kernel | How to design and deploy IMA applications |
| **Platform** | Bare-metal Pi Zero 2 W | Linux containers (Docker) |
| **APEX** | ARINC 653 Part 1 Services in Rust | a653rs binding library |
| **Communication** | Shared-memory ports (single board) | Virtual AFDX network bridged via UDP over Ethernet |
| **Standards** | DO-178C, DO-297 (core software) | DO-297 (platform integration), ARP4754A |
| **The same plant** | `osavi/src/hil`: the plant of the course in a 6 ms link / 6 ms law partition pair | `fcc_node`: the same plant over UDP in a 10 ms link / 3 ms law pair, on a module with fifteen other partitions |

The three teaching repositories — `osavi`, `avio-hil` and `avio23` (with `r-sim`
as the framework and `sophron-rtos` as the safety supervisor) — are one
continuum, not three courses. It has two axes:

*   **Rung** is how deep a student goes: the frame and the law (`avio-hil`), the
    kernel that schedules them (`osavi`), the module that hosts them besides other
    domains (`avio23`), and the executive that contains a faulting task
    (`sophron-rtos`).
*   **Tier** is how it is deployed: a simulation on a laptop (`r-sim`), a real
    board over a serial line (NUCLEO-144 with Sophron), a bare-metal kernel under
    QEMU (`osavi`), and a cabinet of containers (`avio23`).

What stays constant across every rung and tier are four things: one plant
(`avio-hil/plant`), one wire (the `A6 53` frame with its CRC-16), one evidence
format (the telemetry and the run report), and one vocabulary for grading —
correctness, timing, containment, explanation. A student who has closed the loop
at one tier can name exactly what changes at the next one. The OS contracts do
not travel with the plant: the Part 1 services of `osavi`, the typed ports of
`a653rs`, and the budgets of Sophron are different APIs, and pretending otherwise
would teach the wrong lesson.

---

## References

- ARINC 653 Parts 1--4: Application/Executive interface
- DO-297: Integrated Modular Avionics Development
- ARP4754A: Development of Civil Aircraft and Systems
- ARINC 664: Aircraft Data Network (AFDX)
- [a653rs](https://github.com/DLR-FT/a653rs): Rust ARINC 653 library (DLR)
- [a653rs-linux](https://github.com/DLR-FT/a653rs-linux): Linux ARINC 653 hypervisor (DLR)

## License

MIT
