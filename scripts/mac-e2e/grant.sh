#!/bin/bash
# Gives a throwaway test Mac's shell the permissions run.sh needs, the way GitHub's runner image does. CircleCI's Macs allow
# writing them (System Integrity Protection is off there). Never for a person's own Mac: use System Settings.
# usage: /bin/bash scripts/mac-e2e/grant.sh
set -euo pipefail
[ "${CI:-}" = true ] || { echo "only on a throwaway CI Mac" >&2; exit 2; }
grep -q disabled <<< "$(csrutil status)" || { echo "System Integrity Protection is on: permissions cannot be set" >&2; exit 1; }

# macOS asks about the process that started everything, not about this shell: name both.
clients=(/bin/bash /usr/sbin/sshd /usr/libexec/sshd-keygen-wrapper)
info=$(sudo launchctl procinfo $$ 2>&1 || true)
responsible=$(sed -n 's/^responsible path = //p' <<< "$info" | head -1)
[ -z "$responsible" ] || clients+=("$responsible")
pid=$$
while [ "$pid" -gt 1 ]; do
    path=$(ps -o comm= -p "$pid" || true)
    case $path in /*) clients+=("$path") ;; esac
    pid=$(ps -o ppid= -p "$pid" | tr -d ' ')
done
echo "responsible: ${responsible:-unknown}"

now=$(date +%s)
for db in "/Library/Application Support/com.apple.TCC/TCC.db" "$HOME/Library/Application Support/com.apple.TCC/TCC.db"; do
    for client in "${clients[@]}"; do
        for service in Accessibility PostEvent ListenEvent ScreenCapture Microphone SystemPolicyAllFiles; do
            sudo sqlite3 "$db" "replace into access (service, client, client_type, auth_value, auth_reason, auth_version, indirect_object_identifier, flags, last_modified) values ('kTCCService$service', '$client', 1, 2, 0, 1, 'UNUSED', 0, $now)"
        done
        echo "granted: $client"
    done
done
# macOS 15 also asks again and again about apps that take screenshots, and that window takes the focus: answered until 3024.
approvals="$HOME/Library/Group Containers/group.com.apple.replayd/ScreenCaptureApprovals.plist"
mkdir -p "$(dirname "$approvals")"
for client in "${clients[@]}"; do
    defaults write "$approvals" "$client" -date "3024-01-01 00:00:00 +0000"
done
killall cfprefsd 2>/dev/null || true
sudo killall tccd 2>/dev/null || true # it reads the lists again when it starts
