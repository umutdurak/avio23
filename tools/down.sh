#!/usr/bin/env bash
# Stop the Avio23 stack and leave the machine clean.
set -euo pipefail
cd "$(dirname "$0")/.."
exec docker compose down --remove-orphans
