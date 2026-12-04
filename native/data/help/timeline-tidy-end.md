Stretch a hold to frame 31, then pull it back to 28, and the timeline still says 31. The three frames on the end are empty. **Tidy the end** is Frameling taking them off, so the animation finishes where your last drawing does.

## The first time it happens

Frameling takes them off for you, and a little message at the bottom says so: **Took the empty frames off the end.** Press **Change** on it if you'd rather keep the length you have. Frameling puts the frames back and asks which you want from now on.

- **Take them off** (what it does to start with): the animation ends where its last drawing, marker or clip ends. From then on it happens by itself, in the same step as your edit, so one **Undo** puts it all back.
- **Keep the length I have:** nothing changes. The empty frames wait on the end.

Whichever you pick is remembered. Change it any time in **Preferences > Behaviour**, under **Empty frames at the end**.

## Do it yourself

Open the command palette and run **Tidy the end**, or use **Animation > More frame tools > Tidy the end**. It works whatever you chose above, and you can undo it.

## What it never touches

The end never moves past the furthest of these, so nothing gets lost:

- the last drawing, with its hold
- markers and clips (a clip counts to its last frame)
- the **in** and **out** points of a play range
- animated effect keys and where a sound starts

Each artboard keeps its own length, so tidying one never changes another.

Good to know: opening a file never shortens it. Only an edit that leaves empty frames on the end does it, such as dragging a hold shorter, removing a frame, deleting a drawing or deleting a layer. Setting the length yourself always does exactly what you typed.

Learn more: [Frames, keys and holds](help:timeline-frames), [The timeline](help:timeline).