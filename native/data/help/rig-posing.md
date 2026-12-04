Pick the **Pose tool** (**Shift+K**), go to a frame, and drag:

- **A bone** to turn it around its joint. Everything hanging from it comes along. (Animators call this *FK*.)
- **A tip** (the small dot) to pull the limb along, the way you'd move a puppet's hand: the arm bends at the elbow by itself. (This is *IK*, inverse kinematics.)
- **The first joint** (usually the hips) to move the whole character.

**Pins:** click **Pin** in Tool options with a bone picked, set **Dragging a bone does** to **Pin**, or **Alt+click** a bone (or use the pin in the Rig panel). A pinned bone stays where it is while you move the rest: pin both feet, then drag the hips down, and the knees bend. Great for walks and sits.

**Every drag makes a key.** Posing on a frame with no pose of its own adds a key on the Bones layer. Frameling asks the first time whether the frames in between should **glide** from the last pose (smooth, with easing) or **jump** (stepped). Change it any time in **Preferences > Behaviour**. Glides use the same [easing](help:easing) as other in-betweens, so you can change the feel in the Symbol and motion panel.

**Squash and stretch:** set **Dragging a bone does** to **Stretch** (or hold **Shift** and drag) to make a bone longer or shorter on this frame. See [squash and stretch](help:rig-stretch).

**Rigging > Reset pose** puts every bone back where it was drawn, on this frame.