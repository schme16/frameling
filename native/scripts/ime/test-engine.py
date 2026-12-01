#!/usr/bin/env python3
"""A tiny input method for testing composing text, on ibus: letters a to z build a word that shows underlined (the preedit), Space
turns a known word into Japanese (nihon, sushi, kaki) or upper case, Backspace edits it, Escape drops it. Registered as the engine
`frameling-test`."""
import os
import time
import gi

gi.require_version("IBus", "1.0")
from gi.repository import GObject, IBus

LOG = os.environ.get("FRAMELING_IME_LOG")


def log(*a):
    if LOG:
        with open(LOG, "a") as f:
            f.write("%.3f " % (time.time() % 1000) + " ".join(str(x) for x in a) + "\n")


WORDS = {"nihon": "日本", "sushi": "寿司", "kaki": "柿"}


class Engine(IBus.Engine):
    __gtype_name__ = "FramelingTestEngine"

    def __init__(self):
        super().__init__()
        self.buf = ""

    def show(self):
        if not self.buf:
            self.hide_preedit_text()
            return
        t = IBus.Text.new_from_string(self.buf)
        t.append_attribute(IBus.AttrType.UNDERLINE, IBus.AttrUnderline.SINGLE, 0, len(self.buf))
        self.update_preedit_text(t, len(self.buf), True)

    def do_process_key_event(self, keyval, keycode, state):
        log("key", keyval, state, repr(self.buf))
        if state & IBus.ModifierType.RELEASE_MASK:
            return False
        if state & (IBus.ModifierType.CONTROL_MASK | IBus.ModifierType.MOD1_MASK):
            return False
        if 97 <= keyval <= 122:
            self.buf += chr(keyval)
            self.show()
            return True
        if not self.buf:
            return False
        if keyval == IBus.KEY_BackSpace:
            self.buf = self.buf[:-1]
            self.show()
            return True
        if keyval == IBus.KEY_Escape:
            self.buf = ""
            self.show()
            return True
        if keyval in (IBus.KEY_space, IBus.KEY_Return):
            out = WORDS.get(self.buf, self.buf.upper())
            self.buf = ""
            self.hide_preedit_text()
            log("commit", out)
            self.commit_text(IBus.Text.new_from_string(out))
            return True
        return False

    def do_focus_in(self):
        log("focus in")

    def do_enable(self):
        log("enable")

    def do_disable(self):
        log("disable")

    def do_reset(self):
        log("reset")

    def do_focus_out(self):
        log("focus out", repr(self.buf))
        self.buf = ""
        self.hide_preedit_text()


IBus.init()
bus = IBus.Bus()
factory = IBus.Factory.new(bus.get_connection())
factory.add_engine("frameling-test", GObject.type_from_name("FramelingTestEngine"))
comp = IBus.Component.new("org.frameling.TestEngine", "Frameling test engine", "1.0", "MIT", "Frameling", "", "", "frameling")
comp.add_engine(IBus.EngineDesc.new("frameling-test", "Frameling test", "Composes words for testing", "ja", "MIT", "Frameling", "", "default"))
bus.register_component(comp)
bus.request_name("org.frameling.TestEngine", 0)
IBus.main()
