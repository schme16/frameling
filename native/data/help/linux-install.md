The Linux download is one file ending in **.AppImage**. There is nothing to install: you make it runnable and open it.

## Get it going

1. Save the file somewhere you will remember, like a folder called *Applications* in your home folder.
2. Make it runnable. Right-click the file, choose **Properties**, then **Permissions**, and turn on **Allow executing file as program**. (Or in a terminal: *chmod +x Frameling-*.AppImage*.)
3. Double-click it.

## "AppImages require FUSE to run"

If double-clicking shows a message about **FUSE**, your computer is missing a small helper that AppImage files use. Ubuntu 24.04 and systems built on it (Zorin OS 18 too) don't have it. Paste this into a terminal once, then try again:

*sudo apt install libfuse2t64*

(On older systems, like Ubuntu 22.04, the name is *libfuse2*.) Still stuck? *./Frameling-*.AppImage --appimage-extract-and-run* starts it without FUSE at all.

## "Frameling can't use its safety layer"

Frameling's engine fences its pages in a safety layer. Plain Ubuntu 24.04 and newer block that layer for apps that haven't been allowed. Then Frameling stops and asks you, and never switches the layer off by itself. You can:

- **Start this time.** Frameling only opens its own pages and your files, so the risk is small.
- **Show me the fix.** Two short commands you paste into a terminal, once. After that Frameling starts with the layer on and doesn't ask again. You can print them any time with *./Frameling-*.AppImage --show-linux-fix*.
- **Start, and don't ask again.** Remembered in *~/.config/Frameling/no-sandbox-ok*. Delete that file to be asked again.

If your system doesn't block it, you won't see this question at all.

## Pens and tablets (Huion, Wacom and the rest)

Plug the tablet in, open Frameling and draw. Most tablets need nothing else, because the Linux kernel already knows them. A few things worth knowing:

- **Use the kernel's driver first.** Huion tablets work with the driver that comes with Linux (*hid-uclogic*). Huion's own Linux driver can clash with it. Only if the pen moves the pointer but sends no pressure, try Huion's (and take it out if things get worse).
- **Wayland or X11.** You pick one at login (the gear on the login screen). Frameling follows your session. If the pen is missing pressure or leaning on one, log in with the other, or start Frameling as *FRAMELING_OZONE=x11 ./Frameling-*.AppImage* (X11 on a Wayland desktop is called XWayland).
- **The eraser end** sometimes arrives as a normal pen. Frameling spots it when the system lists it as a second device. If not, set a barrel button to **Erase** in Pen and tablet.
- **Express keys** act like keyboard keys, so they work as shortcuts in Frameling. Set what they press with Huion's driver or the desktop's tablet settings.
- **Check it with Quill.** [Quill can check your pen](help:pen-check) and save a report. The report says which of Wayland or X11 your pen came through, which is what whoever is helping needs to know.