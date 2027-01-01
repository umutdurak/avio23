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
```

Under Option C, the system is deployed as **15 partitions across 5 physical nodes (Docker containers)**. Each container runs a local instance of the `a653rs-linux` hypervisor to schedule local partitions and wire them together via memory-mapped sampling ports. Inter-node communication is bridged using UDP sockets over a virtual AFDX network:

| Node | Domain | DAL | Partitions (Local Hypervisor) | Description |
|------|--------|-----|----------------------------|-------------|
| **sim_gateway** | IOM (sensor bridge) | C | `sim_gateway` | Reads external simulation UDP packets, maps telemetry signals to CPM ports |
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
  implementation/             Rust workspace
    sim_gateway/              IOM gateway crate (generates flight telemetry data)
    cpm_l/                    Landing Gear CPM library and binaries
      src/lib.rs              Data structure definitions
      src/bin/                Partition targets (cpm_l_gateway, braking, etc.)
    cpm_f/                    Fuel CPM library and binaries
    cpm_a/                    ECS CPM library and binaries
    cpm_e/                    Electrical CPM library and binaries
  platform/
    a653rs-linux/             ARINC 653 type-2 hypervisor for Linux (DLR)
  assignment/                 Course kit (see "For the classroom" below)
    starter/                  Student crate: edit cpm_f.yaml + controller.rs
    solution/                 Reference solution, run by the live fuel_controller
    tutor-presentation/       Intro deck for the session
  tools/
    up.sh                     Start the stack and verify every partition booted
    down.sh                   Stop the stack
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
