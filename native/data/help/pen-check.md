If your pen or tablet is not behaving, Quill can check it with you. It takes about a minute.

**When it starts.** The first time Frameling sees a pen, Quill pops up and asks if you want to check it. Say **Not now** and he asks again next time. Say **Don't ask again** and he won't. You can also start it any time from **Preferences, Diagnostics**, or press **Ctrl+K** and type *check my pen*.

## What he asks for

One thing at a time, on a grey pad. He ticks each off when he sees it, then waits: press **Next**, or just carry on with your pen and the next one starts. You can **Skip this one** if your pen can't do it.

1. **Hover** the pen just above the pad.
2. **Press** from very light to very hard in one line.
3. **Lean** the pen left, then right.
4. **Twist** the pen in your fingers (few pens can).
5. **Flip** it and use the eraser end. On some Linux setups Frameling can't see it, and Quill lets you say so and move on.
6. Hold the **button nearest the tip** while you draw.
7. Hold the **other button**, if there is one.
8. **Scribble fast** for a couple of seconds, so he can count how many dots a second the pen gives.
9. Press an **express key**, or spin the **touch ring**, if your tablet has them.

## The live readout

Under the pad, a live readout shows what your pen is doing right now, so you can see for yourself what Frameling hears: whether it is hovering or touching, how hard you press, and how far the pen leans and twists. It starts as *Waiting for your pen* and wakes as soon as the pen comes near. If it says *A mouse, not a pen* or *A finger, not a pen*, Frameling is hearing something else, and Quill can't use that: try your pen again, or see the note at the end.

## The report

At the end Quill shows a Save dialog and writes a small file named like *frameling-tablet-report-2026-11-12.json*. It holds what Frameling heard from your pen (pressure, lean, twist, which button numbers arrived, which of Wayland or X11 it came through, how fast the dots come), the version of Frameling and of your system, and a short trace of the pen's movements. It has no drawings, no file names and nothing about you. Nothing is sent anywhere: you choose whether to share the file.

Once a report is saved, Quill won't offer the check again by himself. You can still run it from Preferences, Diagnostics.

Not working at all? See [Drawing with a pen or tablet](help:pen-tablet) for the Windows Ink setting that most often fixes it.