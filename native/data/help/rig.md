A **skeleton** (animators call it a **rig**) turns a drawing into a puppet: you draw **bones** over it, then pose them. Instead of redrawing an arm on every frame, you drag it into a new pose and Frameling moves it smoothly from the last pose to this one.

**The three steps:**
1. **Draw each part on its own layer**: head, body, upper arm, lower arm and so on. (Or draw it all on one layer and let it [bend](help:rig-bend).)
2. **Draw bones** over it with the [Bone tool](help:rig-bones) (**K**). Start at the hips, then draw from each bone's tip to make chains for the spine, arms and legs.
3. **Attach the parts** with **Rigging > Attach parts to bones** (**Shift+A**). Each layer follows the bone nearest it. Fix any in the **Rig panel**.

Now pick the [Pose tool](help:rig-posing) (**Shift+K**), go to another frame and drag the bones. That's animation!

The skeleton lives on its own **Bones** layer in the timeline. Each key on it is a pose. Hide it and the bones still move your character; it never shows in exports.

Want to see one working first? **File > New drawing...** and pick **Paper doll puppet**: it has a rig and a walk ready to play with.