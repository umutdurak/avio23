#!/usr/bin/env bash
# Bring Avio23 up and prove that every partition actually started.
#
# A partition whose application never starts looks alive from `docker compose
# ps` but silently stops publishing telemetry, so a classroom demo can show a
# frozen domain without any error. This script checks the boot log for each
# node and restarts the node if a partition is missing (a restart has always
# been enough to recover it).
#
# The plant of the workstation is not part of this check: the module flies
# without it (the flight control law says that it is stale). `tools/hil.sh`
# closes that loop.
#
#   tools/up.sh              # build if needed, start, verify
#   tools/up.sh --build      # force a rebuild first
#   tools/up.sh --timeout 60 # wait longer for a slow laptop
#   tools/up.sh --logs       # print the boot log of any node that stays broken
#   tools/down.sh            # stop everything
#
# Runs on the bash 3.2 that ships with macOS: no associative arrays.
set -euo pipefail

cd "$(dirname "$0")/.."

TIMEOUT=40
BUILD=0
LOGS=0
while [ $# -gt 0 ]; do
    case "$1" in
        --build) BUILD=1; shift ;;
        --logs) LOGS=1; shift ;;
        --timeout) TIMEOUT="${2:?--timeout needs a number of seconds}"; shift 2 ;;
        -h|--help) sed -n '2,/^set -euo/p' "$0" | sed '$d' | sed 's/^# \{0,1\}//'; exit 0 ;;
        *) echo "unknown argument: $1" >&2; exit 2 ;;
    esac
done

NODES="cpm_l_node cpm_f_node cpm_a_node cpm_e_node fcc_node sim_gateway"

# How many application loops each node must report. The gateways log
# "Started ... Gateway Loop", the applications log "Started ... App".
expected_apps() {
    case "$1" in
        cpm_l_node) echo 3 ;;  # extension_retraction, braking, steering
        cpm_f_node) echo 3 ;;  # fuel_quantity, transfer_pump, fuel_controller
        cpm_a_node) echo 2 ;;  # bleed_air, temperature_reg
        cpm_e_node) echo 2 ;;  # generator_control, load_shedding
        fcc_node) echo 2 ;;    # hil_link, flight_control
        *) echo 0 ;;
    esac
}

apps_started() { # node -> number of application loops logged so far
    case "$1" in
        # The flight control computer has no gateway and names its loops
        # "HIL Link Loop" and "Flight Control Loop".
        fcc_node) docker compose logs "$1" 2>/dev/null | grep -c 'Started .* Loop' || true ;;
        *) docker compose logs "$1" 2>/dev/null | grep -c 'Started .* App' || true ;;
    esac
}

gateway_started() { # node -> 1 if its gateway loop is running
    if docker compose logs "$1" 2>/dev/null | grep -q 'Started .*Gateway Loop'; then
        echo 1
    else
        echo 0
    fi
}

missing_nodes() { # prints the nodes that are not fully up yet; exit 1 if any
    local node apps want missing=0
    for node in $NODES; do
        apps=$(apps_started "$node")
        want=$(expected_apps "$node")
        if [ "$apps" -lt "$want" ]; then
            echo "$node $apps/$want applications"
            missing=1
            continue
        fi
        # Every node with applications behind a gateway needs the gateway too.
        # The FCC has no gateway: it is two partitions and no network of its own.
        if [ "$node" != "fcc_node" ] && [ "$(gateway_started "$node")" != "1" ]; then
            echo "$node without its gateway loop"
            missing=1
        fi
    done
    return $missing
}

wait_for_boot() { # seconds
    local deadline=$((SECONDS + $1))
    while [ $SECONDS -lt $deadline ]; do
        if ! missing_nodes >/dev/null; then
            return 0
        fi
        sleep 2
    done
    return 1
}

if [ "$BUILD" = "1" ]; then
    echo "==> building the image"
    docker compose build builder
elif ! docker image inspect avio23-builder:latest >/dev/null 2>&1; then
    echo "==> no image yet, building it first"
    docker compose build builder
fi

echo "==> starting Avio23"
docker compose up -d --remove-orphans >/dev/null

echo "==> waiting for every partition to report in"
if wait_for_boot "$TIMEOUT"; then
    echo "    all partitions running"
else
    echo "    not fully up after ${TIMEOUT}s, restarting the affected nodes:"
    missing_nodes | while read -r line; do
        node=${line%% *}
        echo "      - $line"
        docker compose restart "$node" >/dev/null
    done
    if wait_for_boot "$TIMEOUT"; then
        echo "    all partitions running after restart"
    else
        echo "    still incomplete — run: docker compose logs <node>" >&2
        missing_nodes >&2
        if [ "$LOGS" = "1" ]; then
            for node in $(missing_nodes | cut -d' ' -f1); do
                echo "--- $node" >&2
                docker compose logs --tail=40 "$node" >&2 || true
            done
        fi
        exit 1
    fi
fi

echo
echo "==> telemetry (Ctrl-C leaves the stack running; tools/down.sh stops it)"
exec docker compose logs -f --tail=20 sim_gateway
