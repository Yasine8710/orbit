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

grant() {
    local now db client service
    now=$(date +%s)
    for db in "/Library/Application Support/com.apple.TCC/TCC.db" "$HOME/Library/Application Support/com.apple.TCC/TCC.db"; do
        for client in "${clients[@]}"; do
            for service in Accessibility PostEvent ListenEvent ScreenCapture Microphone SystemPolicyAllFiles; do
                sudo sqlite3 -cmd ".timeout 5000" "$db" "replace into access (service, client, client_type, auth_value, auth_reason, auth_version, indirect_object_identifier, flags, last_modified) values ('kTCCService$service', '$client', 1, 2, 0, 1, 'UNUSED', 0, $now)"
            done
            echo "granted: $client"
        done
    done
    sudo killall tccd 2>/dev/null || true # it reads the lists again when it starts
}
# What macOS answers this shell, which is what it will answer the test and Orbit.
granted() {
    /usr/bin/python3 -c "
import ctypes, sys
ax = ctypes.CDLL('/System/Library/Frameworks/ApplicationServices.framework/ApplicationServices')
ax.AXIsProcessTrusted.restype = ax.CGPreflightScreenCaptureAccess.restype = ax.CGPreflightPostEventAccess.restype = ctypes.c_bool
sys.exit(0 if ax.AXIsProcessTrusted() and ax.CGPreflightScreenCaptureAccess() and ax.CGPreflightPostEventAccess() else 1)"
}
# macOS 15 also asks again and again about apps that take screenshots, and that window takes the focus: answered until 3024.
approvals="$HOME/Library/Group Containers/group.com.apple.replayd/ScreenCaptureApprovals.plist"
mkdir -p "$(dirname "$approvals")"
for client in "${clients[@]}"; do
    defaults write "$approvals" "$client" -date "3024-01-01 00:00:00 +0000"
done
killall cfprefsd 2>/dev/null || true
# Once, on macOS 15, the new rows had no effect; the cause is not known. So the answer is checked, and they are set again.
for try in 1 2 3 4 5; do
    grant
    sleep 2
    if granted; then echo "permissions: ok (try $try)"; exit 0; fi
done
echo "permissions: macOS does not take them" >&2
exit 1
