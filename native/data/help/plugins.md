A **plugin** adds something to Frameling: a command (like "Flip every other frame"), a new way to export, a panel of its own, and, if you allow it, tools, kinds of shape and guides on your canvas.

## Install one

1. Get the plugin. It's a **.zip** file.
2. Choose **Edit > Plugins > Install a plugin...** and pick the file.
3. Frameling shows what the plugin asks to do. Read it, then choose **Install**.

Its commands turn up in the **Plugins** menu and the command palette (**Ctrl+K**). Exports go in the **File** menu. Panels open from **View**. Tools join the toolbox.

## What a plugin can and can't do

Every plugin runs in its own **sandbox**, a closed box inside Frameling. It can't see your files, your other drawings or the rest of the app. It can only:

- **See your drawing**, if it asked to.
- **Change your drawing**, if it asked to. Each change is one **Undo** step (Ctrl+Z).
- **Add a way to export**, if it asked to. Frameling draws the frames and asks where to save; the plugin only makes the file.
- **Show a panel**, if it asked to. Frameling draws the panel from a simple list of buttons, sliders and text.
- **Use the internet**, only if it asked for it, named the sites, and you said yes. You can install it **without the internet** instead.
- **Add its own tools**, **draw guides on the canvas** or **add its own kinds of shape**, only if it asked and you switched that on. These have a switch each. See [What a plugin may ask for](help:plugin-permissions).

## Turn plugins on and off

**Edit > Plugins > Manage plugins...** (or **Preferences > Plugins**) lists them. Use the switch to turn one off for a while, or the bin to remove it. Turning one off takes away everything it added.

If a plugin goes wrong, Frameling says so and offers to turn it off. Your drawing is safe.

Frameling also keeps an eye on each plugin. If one **stops responding** (stuck in a loop, or silent for a minute in the middle of a long job that never says how far it has got), Frameling turns it off for you and says so. It stays off, even next time you open Frameling, until you press **Turn it on** in the message or switch it on in **Preferences > Plugins**. Your drawing isn't touched.

**Curious how a plugin is doing?** In **Preferences > Diagnostics**, switch on **Measure plugins' memory and speed**. Each running plugin then shows how quickly it answers and how much it asks Frameling to do. In the desktop app, press **Restart now** beside the switch to see its memory too (see [Restarting Frameling](help:restart)): each plugin then runs on its own, which uses more memory (roughly 90 MB each), and one that grows past 1 GB is turned off. Leave it off, the default, to keep Frameling light.

## Make your own

A plugin is a folder with a **manifest.json** and one script. See [Making a plugin](help:making-plugins).