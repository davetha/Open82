#!/usr/bin/env bash
set -euo pipefail

GAME_DIR="${1:-.game-data/i82}"
OUT_DIR="${2:-shots/phase1}"
BIN="${3:-target/debug/i82-client}"

mkdir -p "$OUT_DIR"

echo "Capturing Interstate '82 Phase 1 screenshots into $OUT_DIR ..."

"$BIN" --game-dir "$GAME_DIR" --level m10 --size 1280x720 --screenshot "$OUT_DIR/m10_circle_of_death.png"
"$BIN" --game-dir "$GAME_DIR" --level m01 --size 1280x720 --screenshot "$OUT_DIR/m01_area49.png"
"$BIN" --game-dir "$GAME_DIR" --level m05 --size 1280x720 --screenshot "$OUT_DIR/m05_vegas.png"
"$BIN" --game-dir "$GAME_DIR" --vehicle litstock.vdf --size 1280x720 --screenshot "$OUT_DIR/vehicle_lightning.png"

ls -lh "$OUT_DIR"/*.png
