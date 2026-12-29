"""Uses a running Orbit like a person and checks the result. Started by run.sh, on a Mac.
usage: e2e.py <orbit executable> <orbit pid> <mock server port> <scratch dir> <results dir>
Checks: ring over TextEdit, Safari and a full-screen app, a click on an action, the answer card, replace, the source app in
front the whole time, the clipboard kept, hover, modifiers released late, Chat's keyboard, the microphone, a second start
opening Settings, and the mouse after the Accessibility permission is taken away. Every wait has a deadline.
Exits 1 if a check fails; screenshots land in the results dir."""
import os
import shutil
import subprocess
import sys
import threading
import time
import traceback
import urllib.request

import ApplicationServices as AX
import objc
import Quartz as Q
from AppKit import NSApplicationActivationPolicyAccessory, NSBitmapImageRep, NSRunningApplication

ORBIT, PID, PORT, WORK, OUT = sys.argv[1], int(sys.argv[2]), int(sys.argv[3]), sys.argv[4], sys.argv[5]
LOG = os.path.join(OUT, "orbit.log")
SOURCE = "The quick brown fox jumps over the lazy dog."
ANSWER = "Mock server says OK."  # what scripts/mock_openai_server.py always answers
RING = (320, 364)  # orbit-core layout.rs: RING, RING + HINT_H
RING_CENTRE, RING_RADIUS = 160, 90  # menu.html: the first action sits straight above the centre
CARD_WIDTH = 448  # orbit-app main.rs: W

ORBIT_ID = "com.yasine8710.orbit"
KEY = {"a": 0, "v": 9, "q": 12, "m": 46, "space": 49, "escape": 53}
MODS = {
    "command": (55, Q.kCGEventFlagMaskCommand),
    "option": (58, Q.kCGEventFlagMaskAlternate),
    "control": (59, Q.kCGEventFlagMaskControl),
}
SRC = Q.CGEventSourceCreate(Q.kCGEventSourceStateHIDSystemState)


class Failed(Exception):
    pass


class Skipped(Exception):
    """The check cannot be made here. Printed, never counted as passed."""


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
        if time.monotonic() > end:
            stacks()
        check(time.monotonic() < end, "not within %s s: %s" % (seconds, what))
        time.sleep(0.1)


def stacks():
    """What Orbit's threads are doing, taken while a wait fails: a frozen main thread shows here and nowhere else."""
    subprocess.run(["sample", str(PID), "1", "-file", os.path.join(OUT, "sample-%d.txt" % time.time())],
                   stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, timeout=30)


def run(*cmd, **kw):
    return subprocess.run(cmd, stdout=subprocess.PIPE, timeout=20, check=True, **kw).stdout.decode()


def run_ok(*cmd):
    return subprocess.run(cmd, timeout=20).returncode == 0


def alive():
    # run.sh is the parent, so a stopped Orbit can stay behind as a zombie that still answers kill(pid, 0).
    p = subprocess.run(["ps", "-o", "stat=", "-p", str(PID)], stdout=subprocess.PIPE, timeout=20)
    stat = p.stdout.decode().strip()
    return bool(stat) and not stat.startswith("Z")


def shot(name, *options):
    """A missing picture never fails or hides a check."""
    path = os.path.join(OUT, name + ".png")
    try:
        subprocess.run(["/usr/sbin/screencapture", "-x", *options, path], timeout=20, check=False)
    except subprocess.TimeoutExpired:
        print("      no screenshot " + name, flush=True)
    return path


# ---- keyboard and pointer, as real events ----


def key_event(code, down, flags):
    e = Q.CGEventCreateKeyboardEvent(SRC, code, down)
    Q.CGEventSetFlags(e, flags)
    Q.CGEventPost(Q.kCGHIDEventTap, e)
    time.sleep(0.02)


def press(*names, hold=0.03, during=None, linger=0):
    """press("control", "option", "space"): modifiers down, key down, hold, key up, linger, modifiers up."""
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
        time.sleep(linger)
        for m in reversed(names[:-1]):
            flags &= ~MODS[m][1]
            key_event(MODS[m][0], False, flags)


def mouse(kind, x, y):
    e = Q.CGEventCreateMouseEvent(SRC, kind, (x, y), Q.kCGMouseButtonLeft)
    Q.CGEventSetFlags(e, 0)
    if kind != Q.kCGEventMouseMoved:
        Q.CGEventSetIntegerValueField(e, Q.kCGMouseEventClickState, 1)
    Q.CGEventPost(Q.kCGHIDEventTap, e)


def move(x, y):
    at = Q.CGEventGetLocation(Q.CGEventCreate(None))
    for i in range(1, 11):
        mouse(Q.kCGEventMouseMoved, at.x + (x - at.x) * i / 10, at.y + (y - at.y) * i / 10)
        time.sleep(0.02)


def click(x, y):
    move(x, y)
    time.sleep(0.1)
    mouse(Q.kCGEventLeftMouseDown, x, y)
    time.sleep(0.06)
    mouse(Q.kCGEventLeftMouseUp, x, y)


# ---- what is on screen ----


def on_screen():
    return Q.CGWindowListCopyWindowInfo(Q.kCGWindowListOptionOnScreenOnly, Q.kCGNullWindowID) or []


def windows(pid):
    """(x, y, w, h, layer, window number) of a process's visible windows, in points from the top left."""
    found = []
    for w in on_screen():
        if w["kCGWindowOwnerPID"] == pid and w.get("kCGWindowAlpha", 1) > 0:
            b = w["kCGWindowBounds"]
            found.append((b["X"], b["Y"], b["Width"], b["Height"], w["kCGWindowLayer"], w["kCGWindowNumber"]))
    return found


def orbit_windows():
    return windows(PID)


def ring():
    return next((w for w in orbit_windows() if abs(w[2] - RING[0]) <= 2 and abs(w[3] - RING[1]) <= 2), None)


def card():
    return next((w for w in orbit_windows() if abs(w[2] - CARD_WIDTH) <= 2 and w[3] >= 100), None)


def front(what="bundleid"):
    """Bundle id (or "pid") of the app in front, "" if none. NSWorkspace needs a run loop to stay current; lsappinfo does not."""
    try:
        asn = run("lsappinfo", "front").strip()
        return run("lsappinfo", "info", "-only", what, asn).strip().split("=")[-1].strip('"')
    except subprocess.CalledProcessError:
        return ""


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


def centre(window):
    p, s = attr(window, "AXPosition"), attr(window, "AXSize")
    if p is None or s is None:
        return None
    ok1, p = AX.AXValueGetValue(p, AX.kAXValueCGPointType, None)
    ok2, s = AX.AXValueGetValue(s, AX.kAXValueCGSizeType, None)
    return (p.x + s.width / 2, p.y + s.height / 2) if ok1 and ok2 else None


def orbit_says():
    """The texts in Orbit's windows: fixed messages and the mock answer. At most about 5 s."""
    todo, said, end = [AX.AXUIElementCreateApplication(PID)], [], time.monotonic() + 5
    while todo and time.monotonic() < end:
        element = todo.pop(0)
        if attr(element, "AXRole") == "AXStaticText":
            said.append(str(attr(element, "AXValue")))
        todo += attr(element, "AXChildren") or []
    return said


def microphone_permission():
    """Of this process. macOS answers for the responsible process, which is the same one for Orbit (see system.txt)."""
    try:
        objc.loadBundle("AVFoundation", {}, "/System/Library/Frameworks/AVFoundation.framework")
        state = objc.lookUpClass("AVCaptureDevice").authorizationStatusForMediaType_("soun")
    except Exception as e:  # only told, never checked
        return "unknown (%r)" % e
    return {0: "not asked yet", 1: "restricted", 2: "denied", 3: "granted"}.get(state, state)


def orbit_taps():
    """Orbit's running event taps. While one runs without the permission, macOS holds back every click."""
    err, taps, _ = Q.CGGetEventTapList(64, None, None)
    check(err == 0, "CGGetEventTapList failed: %s" % err)
    return [t for t in taps if t.tappingProcess == PID and t.enabled]


def explain():
    """What was on screen when a check failed."""
    print("      front: %s, keyboard: pid %s, Orbit: pid %s" % (front() or "no app", keyboard_pid(), PID))
    for w in on_screen():
        b = w["kCGWindowBounds"]
        if b["Width"] >= 100 and b["Height"] >= 50:
            print("      window: %s layer %s, %d,%d %dx%d" % (
                w.get("kCGWindowOwnerName"), w["kCGWindowLayer"], b["X"], b["Y"], b["Width"], b["Height"]))
    print("      Orbit says: %s" % orbit_says())
    print("      orbit.log ends: %s" % log_since(0).splitlines()[-8:], flush=True)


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
        if kind is not None:
            print("      meanwhile %s lost the front to: %s" % (self.bundle, sorted(self.seen) or "nothing"), flush=True)
        else:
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

    click(*wait("window position", 10, lambda: centre(window)))
    wait("the test text in " + process, 20, lambda: text() == SOURCE)
    subprocess.run(["pbcopy"], input=b"kept clipboard", timeout=20, check=True)
    press("command", "a")
    wait("the selection", 10, lambda: attr(attr(app, "AXFocusedUIElement"), "AXSelectedText") == SOURCE)

    start = os.path.getsize(LOG)
    with StaysInFront(bundle):
        press("control", "option", "space")
        x, y = wait("the ring", 10, ring)[:2]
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


def ready():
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


def starts():
    ready()
    app = NSRunningApplication.runningApplicationWithProcessIdentifier_(PID)
    check(app is not None, "macOS does not list Orbit as an app")
    check(app.activationPolicy() == NSApplicationActivationPolicyAccessory, "Orbit has a Dock icon")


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


def hover():
    """Orbit is never the active app, and WebKit drops pointer moves there unless the panel claims to be key."""
    press("control", "option", "space")
    x, y, _, _, _, number = wait("the ring", 10, ring)
    time.sleep(1.5)

    def picture(name, dx, dy):
        move(x + RING_CENTRE + dx, y + RING_CENTRE + dy)
        time.sleep(1)
        rep = NSBitmapImageRep.imageRepWithContentsOfFile_(shot(name, "-o", "-l", str(number)))
        check(rep is not None, "no picture of the ring window")
        return bytes(Q.CGDataProviderCopyData(Q.CGImageGetDataProvider(rep.CGImage())))

    top = picture("hover-1-top", 0, -RING_RADIUS)
    still = picture("hover-2-top-again", 2, -RING_RADIUS)
    right = picture("hover-3-right", RING_RADIUS, 0)
    press("escape")
    wait("Esc closing the ring", 5, lambda: not ring())
    check(top == still, "the ring's picture changes without a new action, so hover cannot be judged")
    check(top != right, "moving from the top action to the right one changed nothing: the ring gets no hover")


def copy_only_window():
    """An app that tells Accessibility nothing; what reaches it is in copier.log."""
    with open(os.path.join(OUT, "copier.log"), "ab") as out:
        script = os.path.join(os.path.dirname(os.path.abspath(__file__)), "copier.py")
        app = subprocess.Popen([sys.executable, script, SOURCE], stdout=out, stderr=out)
    try:
        x, y, w, h = wait("the copy-only window", 30, lambda: next((w for w in windows(app.pid) if w[2] >= 800), None))[:4]
        click(x + w / 2, y + h / 2)
        wait("the copy-only window in front", 10, lambda: front("pid") == str(app.pid))
    except BaseException:
        app.kill()
        raise
    return app, x, y, w, h


def held_keys():
    """People let go of Control and Option late. Orbit waits for that up to 1 s before Cmd+C, then sends the releases itself."""
    app = copy_only_window()[0]
    try:
        for linger in (0.5, 1.5):
            subprocess.run(["pbcopy"], input=b"kept clipboard", timeout=20, check=True)
            start = os.path.getsize(LOG)
            press("control", "option", "space", linger=linger)
            x, y = wait("the ring with the modifiers held %s s" % linger, 10, ring)[:2]
            time.sleep(1)
            click(x + RING_CENTRE, y + RING_CENTRE - RING_RADIUS)
            wait("the answer with the modifiers held %s s (no answer: nothing was copied, see copier.log)" % linger, 15,
                 lambda: "request done ok=true" in log_since(start))
            wanted = "source=selection chars=%d\n" % len(SOURCE)
            check(wanted in log_since(start), "wrong text copied with the modifiers held %s s" % linger)
            wait("the clipboard restored", 10, lambda: run("pbpaste") == "kept clipboard")
            press("escape")
            wait("Esc closing the card", 5, lambda: not card())
    finally:
        app.kill()


def chat():
    """Chat is a normal window: it must get the keyboard, and give it back. macOS 14 may refuse that to a menu bar app."""
    open_text("orbit-chat.txt")
    source = app_element("TextEdit")
    click(*wait("window position", 10, lambda: centre(attr(source, "AXFocusedWindow"))))

    def chat_window():
        return next((w for w in orbit_windows() if w[2] >= 520 and w[3] >= 420 and w[4] == 0), None)

    def field(name):
        return attr(attr(AX.AXUIElementCreateApplication(PID), "AXFocusedUIElement"), name)

    try:
        press("option", "q")
        wait("the Chat window", 20, chat_window)
        wait("Orbit in front with Chat open", 5, lambda: front() == ORBIT_ID)
        wait("the keyboard in Chat's text box", 10, lambda: field("AXRole") == "AXTextArea")
        for letter in "mama":
            press(letter)
        time.sleep(0.5)
        shot("chat-1-typed")
        wait("the typed text in Chat", 5, lambda: field("AXValue") == "mama")
        press("option", "q")
        wait("Chat closing", 5, lambda: not chat_window())
        wait("TextEdit in front again", 5, lambda: front() == "com.apple.TextEdit")
        check(attr(attr(source, "AXFocusedUIElement"), "AXValue") == SOURCE, "what was typed in Chat reached TextEdit")
    finally:
        for _ in range(2):  # the shortcut brings an open Chat to the front first, then closes it
            if chat_window():
                press("option", "q")
                time.sleep(1)


def microphone():
    """Hold to talk. "voice transcribe_ms" is logged only after a valid recording reached Orbit; sending it then fails, as
    run.sh wants."""
    start, said = os.path.getsize(LOG), set()

    # Orbit gives the microphone 4.5 s to open, so 6.5 s always leaves a real recording.
    def listen():
        end = time.monotonic() + 6.5
        time.sleep(3)
        shot("microphone-1-listening")
        while time.monotonic() < end:
            said.update(orbit_says())  # an error is shown only for a moment
            time.sleep(0.2)

    press("control", "option", "m", during=listen)
    try:
        wait("a recording from the microphone", 15, lambda: "voice transcribe_ms=" in log_since(start))
    except Failed as e:
        said.update(orbit_says())
        raise Failed("%s; permission: %s; Orbit said: %s. Granted and \"The microphone was not ready\" means WebKit never "
                     "started recording; no input device is in system.txt" % (e, microphone_permission(), sorted(said)))
    finally:
        shot("microphone-2-after")
        press("escape")


def second_start():
    subprocess.run([ORBIT], timeout=15, check=True)  # must hand over to the running Orbit and exit
    wait("the Settings window", 20, lambda: any(w[2] > 500 and w[3] > 400 and w[4] == 0 for w in orbit_windows()))
    time.sleep(1.5)
    shot("settings")


def revoked():
    """Last, because no other check works after it: the ring is open and the permission goes away. A mouse tap left behind
    would then hold back every click of the user."""
    if "true" not in (os.environ.get("GITHUB_ACTIONS"), os.environ.get("CIRCLECI")):
        raise Skipped("it takes Accessibility away from every app, so only on a throwaway runner")
    log = os.path.join(OUT, "copier.log")
    app, x, y, w, h = copy_only_window()
    try:
        move(x + 170, y + h / 2)
        press("control", "option", "space")
        wait("the ring", 10, ring)
        wait("Orbit's mouse tap", 5, orbit_taps)
        # Orbit and this script share one responsible process, so there is no permission of Orbit's own to take away.
        # Test Macs hold it twice, for the system and for the user.
        for reset in (["sudo", "-n", "tccutil"], ["tccutil"]):
            subprocess.run(reset + ["reset", "Accessibility"], timeout=20, check=True)
        # Asked in a new process: in a running one the answer stays "yes" after the permission is gone.
        ask = "import sys, ApplicationServices as AX; sys.exit(1 if AX.AXIsProcessTrusted() else 0)"
        wait("macOS taking the permission away", 10, lambda: run_ok(sys.executable, "-c", ask))
        wait("Orbit's mouse tap gone", 5, lambda: not orbit_taps())
        if not Q.CGPreflightPostEventAccess():
            raise Skipped("the tap is gone; this script lost the right to click too, so a click was not tried")
        before = os.path.getsize(log)

        def clicked():
            click(x + w - 60, y + h - 60)  # away from the ring
            time.sleep(0.3)
            return os.path.getsize(log) > before

        wait("a click reaching the app below", 5, clicked)
    finally:
        app.kill()


def crashed():
    """Orbit's own note of a panic, moved to the results so the next check starts clean."""
    path = os.path.join(WORK, "data", "crash.log")
    if not os.path.exists(path):
        return ""
    with open(path, encoding="utf-8", errors="replace") as f:
        note = f.read().strip()
    shutil.move(path, os.path.join(OUT, "crash-%d.log" % time.time()))
    return note


def restart():
    """A crash in one check must not hide the next ones."""
    global PID
    with open(LOG, "ab") as out:
        app = subprocess.Popen([ORBIT], stdout=out, stderr=out)
    PID = app.pid
    print("      Orbit started again, pid %d" % PID, flush=True)
    ready()
    return app


def give_up():
    print("FAIL  the last check never came back\nmac-e2e: fail", flush=True)
    os._exit(1)


def main():
    AX.AXUIElementSetMessagingTimeout(AX.AXUIElementCreateSystemWide(), 3.0)
    print("Accessibility:", bool(AX.AXIsProcessTrusted()), " Screen Recording:", bool(Q.CGPreflightScreenCaptureAccess()),
          " Microphone:", microphone_permission())
    size = Q.CGDisplayBounds(Q.CGMainDisplayID()).size
    print("Screen: %d x %d points" % (size.width, size.height), flush=True)
    if not AX.AXIsProcessTrusted():
        sys.exit("mac-e2e: fail (this shell has no Accessibility permission, so no key or click would arrive)")
    for left in range(20, -1, -1):  # the mock server starts at the same time as this script
        try:
            urllib.request.urlopen("http://127.0.0.1:%d/v1/models" % PORT, timeout=10).close()
            break
        except OSError:
            if not left:
                raise
            time.sleep(0.5)
    failed, skipped, again = [], [], None
    for test in (starts, textedit, hover, safari, full_screen, held_keys, chat, microphone, second_start, revoked):
        t, name = time.monotonic(), test.__name__
        if test is revoked:
            deadline = threading.Timer(120, give_up)
            deadline.daemon = True
            deadline.start()
        try:
            if not alive():
                again = restart()
            test()
            check(alive(), "Orbit stopped")
            note = crashed()
            check(not note, "Orbit wrote crash.log: " + note)
            print("ok    %-13s %.1f s" % (name, time.monotonic() - t), flush=True)
        except Skipped as e:
            skipped.append(name)
            print("SKIP  %-13s %s" % (name, e), flush=True)
        except Exception as e:  # one failed check must not hide the others
            failed.append(name)
            print("FAIL  %-13s %s" % (name, e), flush=True)
            if not isinstance(e, Failed):
                traceback.print_exc()
            shot("fail-" + name)
            try:
                print("      crash.log: %s" % (crashed() or "none"))
                explain()
                press("escape")
            except Exception:
                traceback.print_exc()
    if again:
        again.terminate()
    print("mac-e2e: %s%s" % ("fail (%s)" % ", ".join(failed) if failed else "ok",
                             ", not checked: " + ", ".join(skipped) if skipped else ""), flush=True)
    sys.exit(1 if failed else 0)


if __name__ == "__main__":
    main()
