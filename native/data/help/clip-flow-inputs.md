**Inputs** are values your game sets while it plays: **speed**, **grounded**, **health**. Arrows in the [clip flow](help:clip-flow) can check them, so a character reacts instead of just following a script. Game makers call these *parameters* and *conditions*.

**Add an input:** in the Clip flow panel, under **Inputs**, press **Add on/off** (a switch, like grounded) or **Add number** (like speed). Give it a name. It also sits in the command palette as **Add a clip flow input**.

**Check it on an arrow:** click an arrow, press **Add a check**, and pick the input and what to compare it with: *speed is above 0.5*, *grounded is on*. Every check has to hold for the arrow to go.
- **As soon as** goes the moment its checks hold. Idle to run when speed is above 0.5.
- **At the end** and **On a trigger** wait for their moment, then also need their checks. Jump on a trigger, but only if grounded is on.

**Play a clip from any clip:** pick a clip, press **Play this from any clip** (or use the command of the same name). An **Any clip** box appears, and its arrow works whichever clip is playing. That's how hurt cuts in on run, jump or idle. An Any clip arrow skips itself while its own clip is already playing, so a check that stays true doesn't restart it.

If an Any clip arrow and a clip's own arrow are ready together, Frameling asks once which goes first, then remembers (**Preferences > Behaviour**). Click the Any clip box to change it for one file.

**Fade between clips:** click an arrow and set **Fade (seconds)**. 0 is a straight cut.

**Try it** shows a switch or a number box for every input, so you can change speed and watch the clip change. Try it cuts rather than fades.

**Where it goes:**
- **Godot** gets all of it in the flow script: `set_flow_input("speed", 0.7)` sets an input, and `fire("jump")` still works. Godot sprites can't mix two clips, so a fade is a cross fade from a still copy of the old clip.
- Other exports have no clip flow. The Export window says so when your flow uses any of this.

**Good to know:** an arrow that checks an input you've since removed never goes, and the panel and the Export window both say so. Renaming an input renames it in every check.