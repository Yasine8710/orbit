#!/bin/bash
# End-to-end check of a packaged Orbit on a Mac: installs the .dmg to a scratch folder, starts Orbit with its own settings
# and the mock AI server, then e2e.py uses it like a person. Takes over the keyboard and pointer while it runs.
# Orbit is started from this shell on purpose: it then uses the permissions the shell has (Accessibility, Screen Recording,
# Microphone), which GitHub's runner image grants. On your own Mac, grant them to your terminal first.
# usage: /bin/bash scripts/mac-e2e/run.sh <Orbit.dmg> <results dir>
set -euo pipefail
[ $# = 2 ] || { echo "usage: $0 <Orbit.dmg> <results dir>" >&2; exit 2; }
here=$(cd "$(dirname "$0")" && pwd)
dmg=$1
mkdir -p "$2"; out=$(cd "$2" && pwd)
work=$(mktemp -d)
port=18080
pids=()
cleanup() {
    for p in ${pids[@]+"${pids[@]}"}; do kill "$p" 2>/dev/null || true; done
    hdiutil detach -quiet -force "$work/mnt" 2>/dev/null || true
    cp "$work/data/crash.log" "$out/" 2>/dev/null || true
    rm -rf "$work"
}
trap cleanup EXIT

/usr/bin/python3 -m venv "$work/venv"
"$work/venv/bin/pip" install -q --disable-pip-version-check --only-binary :all: --require-hashes -r "$here/requirements.txt"

mkdir "$work/mnt" "$work/data"
hdiutil attach -quiet -nobrowse -readonly -mountpoint "$work/mnt" "$dmg"
ditto "$work/mnt/Orbit.app" "$work/Orbit.app"
hdiutil detach -quiet "$work/mnt"

# Tour and privacy notice already seen; the card stays open for the slowest step.
printf seen > "$work/data/tutorial-done"
printf seen > "$work/data/first-run-ack"
cat > "$work/data/settings.json" <<EOF
{"shortcut": "Control+Alt+Space", "voiceShortcut": "Control+Alt+M", "voiceCommands": true, "uiLanguage": "en",
 "provider": "custom", "customUrl": "http://127.0.0.1:$port/v1", "model": "mock/fast-model",
 "popupAutoCloseSeconds": 60, "checkUpdates": false, "highlightPointer": false, "menuStyle": "ring"}
EOF

/usr/bin/python3 "$here/../mock_openai_server.py" "$port" > "$out/mock.log" 2>&1 &
pids+=($!)
export ORBIT_RS_DATA="$work/data"
# A made-up key: voice needs one to open the microphone, and it keeps the Keychain out of this check.
export ORBIT_API_KEY=e2e-not-a-key
# https goes nowhere, so the test recording never leaves this Mac.
export HTTPS_PROXY=http://127.0.0.1:9
export RUST_BACKTRACE=1
orbit=$work/Orbit.app/Contents/MacOS/orbit
"$orbit" > "$out/orbit.log" 2>&1 &
pid=$!
pids+=("$pid")

"$work/venv/bin/python" "$here/e2e.py" "$orbit" "$pid" "$port" "$work" "$out"
