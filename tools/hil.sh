#!/usr/bin/env bash
# Close the loop between the plant on this workstation and the IMA module.
#
# The plant is the plant of the course (`avio-hil`), driven by `r-sim`; the
# target is the two partitions of `fcc_node` (the wire and the law). The frame
# crosses a published UDP port, so what flies is the same aircraft that flies
# against the `osavi` kernel and the NUCLEO board.
#
#   tools/hil.sh                  # build, start the stack, fly for 120 s
#   tools/hil.sh --seconds 300    # fly longer
#   tools/hil.sh --no-stack       # fly against the stack that is already up
#   tools/hil.sh --rt             # ask the kernel for real-time service (Linux)
#
# `avio-hil` and `r-sim` are separate checkouts. Point the script at them with
# AVIO_HIL and R_SIM when they are not next to this repository.
set -euo pipefail

cd "$(dirname "$0")/.."

AVIO_HIL=${AVIO_HIL:-$HOME/Code/avio-hil}
R_SIM=${R_SIM:-$HOME/Code/r-sim}
SECONDS_TO_RUN=120
STACK=1
RT=""

while [ $# -gt 0 ]; do
    case "$1" in
        --seconds) SECONDS_TO_RUN="${2:?--seconds needs a number}"; shift 2 ;;
        --no-stack) STACK=0; shift ;;
        --rt) RT="--rt"; shift ;;
        -h|--help) sed -n '2,/^set -euo/p' "$0" | sed '$d' | sed 's/^# \{0,1\}//'; exit 0 ;;
        *) echo "unknown argument: $1" >&2; exit 2 ;;
    esac
done

for dir in "$AVIO_HIL/plant" "$R_SIM/framework"; do
    if [ ! -d "$dir" ]; then
        echo "missing $dir" >&2
        echo "the plant and the framework are separate checkouts:" >&2
        echo "  AVIO_HIL=~/Code/avio-hil R_SIM=~/Code/r-sim tools/hil.sh" >&2
        exit 1
    fi
done

case "$(uname -s)" in
    Darwin) PLANT_NAME="libplant.dylib" ;;
    *) PLANT_NAME="libplant.so" ;;
esac

echo "==> building the plant and the framework"
(cd "$AVIO_HIL" && cargo build --release -p plant -q)
(cd "$R_SIM" && cargo build --release -q)

RUN_DIR="runs/hil"
mkdir -p "$RUN_DIR"
PLANT="$AVIO_HIL/target/release/$PLANT_NAME"
cat > "$RUN_DIR/hil.toml" <<EOF
# Written by tools/hil.sh: the plant of the course against the IMA module.
# The reference of this loop is avio-hil/sim/avio23.toml; the paths and the
# log of a run belong to the run, not to the repository.

[[tasks]]
type = "Fmu"
name = "Plant"
path = "$PLANT"

[[tasks]]
type = "Udp"
name = "Link"
# The workstation side of the frame. The module publishes 49010 to this host,
# so the plant sends to the loopback address of the published port.
local_addr = "0.0.0.0:49011"
remote_addr = "127.0.0.1:49010"
signals = ["altitude_ft", "vs_fpm", "pitch_deg", "ias_kt"]
read_signals = ["elevator_deg", "throttle", "mode"]
# The plant asks, the module answers: it is the broadcast end of the link.
solicited = false

[[dependencies]]
from = "Plant"
to = "Link"
type = "direct"
data_flow = "output_to_input"

[[dependencies]]
from = "Link"
to = "Plant"
type = "memory_block"
data_flow = "output_to_input"

[logging]
log_file = "$RUN_DIR/telemetry.csv"
log_interval_millis = 40
logged_outputs = { Plant = ["altitude_ft", "vs_fpm", "pitch_deg", "ias_kt"], Link = ["elevator_deg", "mode", "age_ms", "rx_frames", "rx_errors"] }
EOF

if [ "$STACK" = "1" ]; then
    if ! docker image inspect avio23-builder:latest >/dev/null 2>&1; then
        echo "==> no image yet, building it first"
        docker compose build builder
    fi
    echo "==> starting the module"
    docker compose up -d --remove-orphans >/dev/null
    sleep 3
fi

echo "==> flying for ${SECONDS_TO_RUN} s at 25 Hz (one exchange per major frame)"
# shellcheck disable=SC2086
"$R_SIM/target/release/r-sim" run -c "$RUN_DIR/hil.toml" -s "$SECONDS_TO_RUN" -t 40 --quiet $RT \
    > "$RUN_DIR/run.log" 2>&1 || true

grep "Timing" "$RUN_DIR/run.log" || true
echo
echo "==> the loop"
# LC_ALL=C: a laptop in a comma-decimal locale must still print the numbers of
# the frame to the student the way the frame carries them.
LC_ALL=C awk -F, '
    NR == 1 {
        for (i = 1; i <= NF; i++) {
            if ($i == "Plant.altitude_ft") altitude = i
            if ($i == "Link.elevator_deg") elevator = i
            if ($i == "Link.rx_frames") frames = i
            if ($i == "Link.rx_errors") errors = i
        }
        next
    }
    altitude && $altitude != "" {
        if (first == "") first = $altitude
        last = $altitude
    }
    elevator && $elevator != "" { stick = $elevator }
    frames && $frames != "" { heard = $frames }
    errors && $errors != "" { faults = $errors }
    END {
        if (first == "") {
            print "  the run wrote no telemetry; see " FILENAME
            exit
        }
        printf "  plant: %.0f ft -> %.1f ft, elevator %.2f deg\n", first, last, stick
        printf "  law:   %d frames back at the plant, %d errors\n", heard, faults
    }
' "$RUN_DIR/telemetry.csv"
echo
echo "==> the module's view (docker compose logs fcc_node | grep 'frames in')"
docker compose logs fcc_node 2>/dev/null | grep "frames in" | tail -1 || true
