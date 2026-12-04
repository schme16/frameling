The **capture view** is your drawing in a window with nothing else in it: no title bar, no panels, no buttons. OBS (or any streaming program) can capture it as a normal window, so your audience sees the drawing and none of the interface.

**Open it:**
- Press **Ctrl+Alt+Shift+P**, or choose **View > Sharing your screen > Capture view**. Press it again to close it.
- The first time, it asks what colour to put behind the drawing.
- Drag the window to move it, and its edges to resize it.

**In OBS:**
1. Add a **Window Capture** source and pick **Frameling capture**.
2. To drop the background, right-click the source, choose **Filters**, add a **Chroma Key** filter and pick the same colour as the capture view (Green is the usual one).

**Colour.** A window can't be see-through, so the capture view sits on a flat colour OBS can key out. Change it any time with **Capture view background colour** (same menu): **Green**, **Blue** or **Magenta** to key out (pick one your drawing doesn't use), or **Dark**, **Black** or **White** for a plain backdrop. Parts of your page with no background show it too.

**Size.** Leave it any size, or fix it at **1920 x 1080**, **1280 x 720**, **2560 x 1440**, **3840 x 2160**, **1080 x 1080** or a tall **1080 x 1920**. A fixed size stays exactly that many pixels, with the drawing fitted inside.

**Mouse pointer.** Hidden over the capture view by default. Turn **Hide the mouse pointer over the capture view** off to see it.

**Your file stays private.** The window is always called "Frameling capture". It is never told your drawing's name or where the file lives.

**It only watches.** Like the [second window](help:canvas-popout), it follows your drawing as you draw it, a moment behind (so your audience sees a line grow rather than appear when you lift the pen), it plays along, and nothing in it can change your drawing. It shows the picture as an export would: no grid, guides, handles or notes.

**On Linux with Wayland**, OBS can only see windows through **PipeWire**. If Window Capture is empty or black, make sure PipeWire and your desktop's xdg-desktop-portal are installed, then add a **Screen Capture (PipeWire)** source and pick the capture view when asked what to share. Windows, macOS and X11 work as they are.

It needs the Frameling desktop app, and closes when you close your drawing window. To change what is remembered, see [Behaviour](help:behaviour).