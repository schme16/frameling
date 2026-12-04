Native dock beside the Electron dock, dark and light (cosy look). Native: native/scripts/dock-ab.sh. Electron: scripts/shoot.cjs with the right side set to tabs
(prefs rightSide) and steps files that call __frameling.dock (the Electron app shows its real panels; the native one shows "Not in the native app yet" for those
it has no body for).

default-<theme>-native / -electron      the default Draw layout: tabs across the top of the right side, a timeline along the bottom.
split-<theme>-native / -electron        Layers stacked over Colours on the right side, two groups with a line between them.
float-<theme>-native / -electron        Layers floating. Electron: inside the window. Native: a window of its own on the desktop (it sits over the canvas here, but can go anywhere).
drag-<theme>-native / -electron         the Timeline tab carried over the right side's tab bar: drop bands on the canvas edges, dashed outlines on the groups, the mark where the tab would go, the label.
float-second-screen-<theme>-native      native only: a floating panel on the second screen of two (a display twice as wide), the main window on the first. The Electron app can't do this.
