#!/bin/sh
# Builds EsyPilot offline in release and runs the Milestone 2 automation test. Usage: sh scripts/m2.sh <run name> [real]
# ("real" adds the step 9 checks that open the test's own File Explorer window and Excel instance)
export RUSTUP_HOME="D:/AI Projects/Tools/rust/rustup" CARGO_HOME="D:/AI Projects/Tools/rust/cargo" CARGO_TARGET_DIR="D:/AI Projects/Tools/esypilot/target"
export PATH="$CARGO_HOME/bin:$PATH"
cd "$(dirname "$0")/.." || exit 1
npm run build >/dev/null 2>&1 || { echo "frontend build failed"; exit 1; }
out=$(cd src-tauri && cargo build --offline --release --features tauri/custom-protocol 2>&1)
echo "$out" | grep -E "^(warning|error)|-->|Finished" | head -40
echo "$out" | grep -q "Finished" || exit 1
# The speech files, kept out of git, sit beside the program (src-tauri/src/speech/mod.rs).
mkdir -p "$CARGO_TARGET_DIR/release/models" && cp -u src-tauri/models/*.bin "$CARGO_TARGET_DIR/release/models/" || echo "no speech files: EsyPilot will take typed requests only"
[ -n "$1" ] || exit 0
powershell -NoProfile -ExecutionPolicy Bypass -File scripts/measure.ps1 -Exe "D:\AI Projects\Tools\esypilot\target\release\esypilot.exe" -Out "D:\AI Projects\Tools\esypilot\runs\\$1" -Mode automation-test $([ "$2" = real ] && echo -RealApps) >/dev/null 2>&1
python -I scripts/summarise.py "D:/AI Projects/Tools/esypilot/runs/$1" | grep -E "^(PASS|FAIL|SKIP|INFO)"
