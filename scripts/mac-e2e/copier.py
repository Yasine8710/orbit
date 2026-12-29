"""A window whose text only Cmd+C can read, as in apps that tell Accessibility nothing. usage: copier.py <text>
Prints each key combination and click that reaches it, so the log shows which modifiers arrived."""
import sys

import AppKit as A


class Pad(A.NSView):
    def acceptsFirstResponder(self):
        return True

    def performKeyEquivalent_(self, event):
        held = event.modifierFlags() & A.NSEventModifierFlagDeviceIndependentFlagsMask
        key = event.charactersIgnoringModifiers()
        print("key %r modifiers %#x" % (key, held), flush=True)
        if (key, held) != ("c", A.NSEventModifierFlagCommand):
            return False
        board = A.NSPasteboard.generalPasteboard()
        board.clearContents()
        board.setString_forType_(sys.argv[1], A.NSPasteboardTypeString)
        return True

    def keyDown_(self, event):
        print("key %r" % event.charactersIgnoringModifiers(), flush=True)

    def mouseDown_(self, event):
        print("click", flush=True)


app = A.NSApplication.sharedApplication()
app.setActivationPolicy_(A.NSApplicationActivationPolicyRegular)
window = A.NSWindow.alloc().initWithContentRect_styleMask_backing_defer_(
    ((60, 120), (800, 500)), A.NSWindowStyleMaskTitled, A.NSBackingStoreBuffered, False)
window.setTitle_("Orbit test: copy only")
window.setContentView_(Pad.alloc().init())
window.makeFirstResponder_(window.contentView())
window.orderFrontRegardless()
app.run()
