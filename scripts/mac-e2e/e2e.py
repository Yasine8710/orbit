"""Uses a running Orbit like a person and checks the result. Started by run.sh, on a Mac.
usage: e2e.py <orbit executable> <orbit pid> <mock server port> <scratch dir> <results dir>
Checks: ring over TextEdit, Safari and a full-screen app, a click on an action, the answer card, replace, the source app in
front the whole time, the clipboard kept, the microphone, and a second start opening Settings. Every wait has a deadline.
Exits 1 if a check fails; screenshots land in the results dir."""
import os
import subprocess
import sys
import threading
import time
import traceback
import urllib.request

import ApplicationServices as AX
import Quartz as Q
from AppKit import NSApplicationActivationPolicyAccessory, NSRunningApplication

ORBIT, PID, PORT, WORK, OUT = sys.argv[1], int(sys.argv[2]), int(sys.argv[3]), sys.argv[4], sys.argv[5]
LOG = os.path.join(OUT, "orbit.log")
SOURCE = "The quick brown fox jumps over the lazy dog."
ANSWER = "Mock server says OK."  # what scripts/mock_openai_server.py always answers
RING = (320, 364)  # orbit-core layout.rs: RING, RING + HINT_H
RING_CENTRE, RING_RADIUS = 160, 90  # menu.html: the first action sits straight above the centre
CARD_WIDTH = 448  # orbit-app main.rs: W

KEY = {"a": 0, "v": 9, "m": 46, "space": 49, "escape": 53}
MODS = {
    "command": (55, Q.kCGEventFlagMaskCommand),
    "option": (58, Q.kCGEventFlagMaskAlternate),
    "control": (59, Q.kCGEventFlagMaskControl),
}
SRC = Q.CGEventSourceCreate(Q.kCGEventSourceStateHIDSystemState)


class Failed(Exception):
    pass


def check(ok, what):
    if not ok:
        raise Failed(what)


def wait(what, seconds, probe):
    """Polls until probe() returns something true, and returns it."""
    end = time.monotonic() + seconds
    while True:
        got = probe()
        if got:
            return got
        check(alive(), "Orbit stopped while waiting for: " + what)
        check(time.monotonic() < end, "not within %s s: %s" % (seconds, what))
        time.sleep(0.1)


def run(*cmd, **kw):
    return subprocess.run(cmd, stdout=subprocess.PIPE, timeout=20, check=True, **kw).stdout.decode()


def alive():
    # run.sh is the parent, so a stopped Orbit can stay behind as a zombie that still answers kill(pid, 0).
    p = subprocess.run(["ps", "-o", "stat=", "-p", str(PID)], stdout=subprocess.PIPE, timeout=20)
    stat = p.stdout.decode().strip()
    return bool(stat) and not stat.startswith("Z")


def shot(name):
    subprocess.run(["/usr/sbin/screencapture", "-x", os.path.join(OUT, name + ".png")], timeout=20, check=False)


# ---- keyboard and pointer, as real events ----


def key_event(code, down, flags):
    e = Q.CGEventCreateKeyboardEvent(SRC, code, down)
    Q.CGEventSetFlags(e, flags)
    Q.CGEventPost(Q.kCGHIDEventTap, e)
    time.sleep(0.02)


def press(*names, hold=0.03, during=None):
    """press("control", "option", "space"): modifiers down, key down, hold, all up."""
    flags = 0
    for m in names[:-1]:
        flags |= MODS[m][1]
        key_event(MODS[m][0], True, flags)
    key_event(KEY[names[-1]], True, flags)
    try:
        time.sleep(hold)
        if during:
            during()
    finally:
        key_event(KEY[names[-1]], False, flags)
        for m in reversed(names[:-1]):
            flags &= ~MODS[m][1]
            key_event(MODS[m][0], False, flags)


def mouse(kind, x, y):
    e = Q.CGEventCreateMouseEvent(SRC, kind, (x, y), Q.kCGMouseButtonLeft)
    Q.CGEventSetFlags(e, 0)
    if kind != Q.kCGEventMouseMoved:
        Q.CGEventSetIntegerValueField(e, Q.kCGMouseEventClickState, 1)
    Q.CGEventPost(Q.kCGHIDEventTap, e)


def click(x, y):
    at = Q.CGEventGetLocation(Q.CGEventCreate(None))
    for i in range(1, 11):
        mouse(Q.kCGEventMouseMoved, at.x + (x - at.x) * i / 10, at.y + (y - at.y) * i / 10)
        time.sleep(0.02)
    time.sleep(0.1)
    mouse(Q.kCGEventLeftMouseDown, x, y)
    time.sleep(0.06)
    mouse(Q.kCGEventLeftMouseUp, x, y)


# ---- what is on screen ----


def orbit_windows():
    """(x, y, w, h, layer) of Orbit's visible windows, in points from the top left."""
    found = []
    for w in Q.CGWindowListCopyWindowInfo(Q.kCGWindowListOptionOnScreenOnly, Q.kCGNullWindowID) or []:
        if w["kCGWindowOwnerPID"] == PID and w.get("kCGWindowAlpha", 1) > 0:
            b = w["kCGWindowBounds"]
            found.append((b["X"], b["Y"], b["Width"], b["Height"], w["kCGWindowLayer"]))
    return found


def ring():
    return next((w for w in orbit_windows() if abs(w[2] - RING[0]) <= 2 and abs(w[3] - RING[1]) <= 2), None)


def card():
    return next((w for w in orbit_windows() if abs(w[2] - CARD_WIDTH) <= 2 and w[3] >= 100), None)


def front():
    """Bundle id of the app in front. NSWorkspace needs a run loop to stay current; lsappinfo does not."""
    asn = run("lsappinfo", "front").strip()
    return run("lsappinfo", "info", "-only", "bundleid", asn).strip().split("=")[-1].strip('"')


def attr(element, name):
    if element is None:
        return None
    err, value = AX.AXUIElementCopyAttributeValue(element, name, None)
    return value if err == 0 else None


def app_element(process):
    p = subprocess.run(["pgrep", "-x", process], stdout=subprocess.PIPE, timeout=20)
    pids = p.stdout.split()
    return AX.AXUIElementCreateApplication(int(pids[0])) if pids else None


def keyboard_pid():
    el = attr(AX.AXUIElementCreateSystemWide(), "AXFocusedUIElement")
    if el is None:
        return None
    err, pid = AX.AXUIElementGetPid(el, None)
    return pid if err == 0 else None


class StaysInFront:
    """Samples the front app and the keyboard focus until the block ends; Orbit must never take either."""

    def __init__(self, bundle):
        self.bundle, self.seen, self.samples, self.stop = bundle, set(), 0, threading.Event()
        self.thread = threading.Thread(target=self.sample, daemon=True)

    def sample(self):
        while not self.stop.is_set():
            try:
                now = front()
                if now != self.bundle:
                    self.seen.add(now or "no app")
                if keyboard_pid() == PID:
                    self.seen.add("keyboard focus in Orbit")
                self.samples += 1
            except Exception as e:
                self.seen.add("sampling failed: %r" % e)
            self.stop.wait(0.05)

    def __enter__(self):
        self.thread.start()

    def __exit__(self, kind, *_):
        self.stop.set()
        self.thread.join(30)
        if kind is None:
            check(self.samples > 0, "the front app was never sampled")
            check(not self.seen, "%s lost the front: %s" % (self.bundle, sorted(self.seen)))


def log_since(offset):
    with open(LOG, "rb") as f:
        f.seek(offset)
        return f.read().decode("utf-8", "replace")


# ---- the checks ----


def replace_in(name, bundle, process):
    """Select all, shortcut, click the first action, replace. The app's document must already be open."""
    wait(bundle + " in front", 30, lambda: front() == bundle)
    app = wait(process + " running", 10, lambda: app_element(process))
    window = wait(process + " window", 20, lambda: attr(app, "AXFocusedWindow"))

    def text():
        return attr(attr(app, "AXFocusedUIElement"), "AXValue")

    def centre():
        p, s = attr(window, "AXPosition"), attr(window, "AXSize")
        if p is None or s is None:
            return None
        ok1, p = AX.AXValueGetValue(p, AX.kAXValueCGPointType, None)
        ok2, s = AX.AXValueGetValue(s, AX.kAXValueCGSizeType, None)
        return (p.x + s.width / 2, p.y + s.height / 2) if ok1 and ok2 else None

    click(*wait("window position", 10, centre))
    wait("the test text in " + process, 20, lambda: text() == SOURCE)
    subprocess.run(["pbcopy"], input=b"kept clipboard", timeout=20, check=True)
    press("command", "a")
    wait("the selection", 10, lambda: attr(attr(app, "AXFocusedUIElement"), "AXSelectedText") == SOURCE)

    start = os.path.getsize(LOG)
    with StaysInFront(bundle):
        press("control", "option", "space")
        x, y, _, _, _ = wait("the ring", 10, ring)
        time.sleep(1.5)  # the opening animation, and the capture that may reorder the actions
        shot(name + "-1-ring")
        click(x + RING_CENTRE, y + RING_CENTRE - RING_RADIUS)
        wait("the ring closing after the click", 5, lambda: not ring())
        wait("the answer", 30, lambda: "request done ok=true" in log_since(start))
        wait("the card", 10, card)
        time.sleep(0.5)
        shot(name + "-2-card")
        check(text() == SOURCE, "the text changed before Replace was pressed")
        press("control", "option", "v")
        wait("the replaced text", 10, lambda: text() == ANSWER)
        wait("the card closing", 5, lambda: not card())
        shot(name + "-3-replaced")
    wanted = "source=selection chars=%d\n" % len(SOURCE)
    check(wanted in log_since(start), "Orbit did not read the selection: no '%s' in its log" % wanted.strip())
    wait("the clipboard restored", 10, lambda: run("pbpaste") == "kept clipboard")


def open_text(file_name):
    path = os.path.join(WORK, file_name)
    with open(path, "w") as f:
        f.write(SOURCE)
    run("open", "-a", "TextEdit", path)
    wait(file_name + " open", 30, lambda: file_name.split(".")[0] in str(
        attr(attr(app_element("TextEdit"), "AXFocusedWindow"), "AXTitle")))


def starts():
    app = NSRunningApplication.runningApplicationWithProcessIdentifier_(PID)
    check(app is not None, "macOS does not list Orbit as an app")
    check(app.activationPolicy() == NSApplicationActivationPolicyAccessory, "Orbit has a Dock icon")
    # The first press can come before Orbit is ready; nothing on screen says when it is.
    for _ in range(4):
        press("control", "option", "space")
        try:
            wait("the first ring", 8, ring)
            break
        except Failed:
            check(alive(), "Orbit stopped at start")
    check(ring(), "the shortcut never opened the ring")
    press("escape")
    wait("Esc closing the ring", 5, lambda: not ring())


def textedit():
    open_text("orbit-window.txt")
    replace_in("textedit", "com.apple.TextEdit", "TextEdit")


def safari():
    path = os.path.join(WORK, "page.html")
    with open(path, "w") as f:
        f.write("<!doctype html><meta charset=utf-8><title>Orbit test</title><textarea autofocus "
                "style='position:fixed;inset:0;width:100%%;height:100%%;font-size:24px'>%s</textarea>" % SOURCE)
    run("open", "-a", "Safari", path)
    wait("the page in Safari", 60, lambda: "Orbit test" in str(
        attr(attr(app_element("Safari"), "AXFocusedWindow"), "AXTitle")))
    replace_in("safari", "com.apple.Safari", "Safari")


def full_screen():
    open_text("orbit-full.txt")
    window = attr(app_element("TextEdit"), "AXFocusedWindow")
    check(AX.AXUIElementSetAttributeValue(window, "AXFullScreen", True) == 0, "TextEdit refused full screen")
    try:
        wait("full screen", 10, lambda: attr(window, "AXFullScreen"))
        time.sleep(2)  # the switch to the new space is animated
        replace_in("fullscreen", "com.apple.TextEdit", "TextEdit")
    finally:
        AX.AXUIElementSetAttributeValue(window, "AXFullScreen", False)
        time.sleep(2)


def microphone():
    """Hold to talk. "voice transcribe_ms" is logged only after a valid recording reached Orbit; sending it then fails, as
    run.sh wants."""
    start = os.path.getsize(LOG)
    # Orbit gives the microphone 4.5 s to open, so 6.5 s always leaves a real recording.
    press("control", "option", "m", hold=6.5, during=lambda: shot("microphone-1-listening"))
    try:
        wait("a recording from the microphone", 30, lambda: "voice transcribe_ms=" in log_since(start))
    finally:
        shot("microphone-2-after")
        press("escape")


def second_start():
    subprocess.run([ORBIT], timeout=15, check=True)  # must hand over to the running Orbit and exit
    wait("the Settings window", 20, lambda: any(w[2] > 500 and w[3] > 400 and w[4] == 0 for w in orbit_windows()))
    time.sleep(1.5)
    shot("settings")


def main():
    AX.AXUIElementSetMessagingTimeout(AX.AXUIElementCreateSystemWide(), 3.0)
    print("Accessibility:", bool(AX.AXIsProcessTrusted()), " Screen Recording:", bool(Q.CGPreflightScreenCaptureAccess()))
    if not AX.AXIsProcessTrusted():
        sys.exit("mac-e2e: fail (this shell has no Accessibility permission, so no key or click would arrive)")
    urllib.request.urlopen("http://127.0.0.1:%d/v1/models" % PORT, timeout=10).close()
    failed = []
    for test in (starts, textedit, safari, full_screen, microphone, second_start):
        t = time.monotonic()
        try:
            test()
            check(alive(), "Orbit stopped")
            check(not os.path.exists(os.path.join(WORK, "data", "crash.log")), "Orbit wrote crash.log")
            print("ok    %-13s %.1f s" % (test.__name__, time.monotonic() - t), flush=True)
        except Exception as e:  # one failed check must not hide the others
            failed.append(test.__name__)
            print("FAIL  %-13s %s" % (test.__name__, e), flush=True)
            if not isinstance(e, Failed):
                traceback.print_exc()
            shot("fail-" + test.__name__)
            press("escape")
            if not alive():
                break
    print("mac-e2e: " + ("fail (%s)" % ", ".join(failed) if failed else "ok"))
    sys.exit(1 if failed else 0)


if __name__ == "__main__":
    main()
