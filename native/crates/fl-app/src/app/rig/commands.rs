//! The rig's commands (`src/rig/commands.ts`) and its tools' `tools.<id>` commands, in the shell's table with today's ids. Their keys,
//! labels and words come from the registry; this is what each one does.

use std::rc::Rc;

use fl_doc::rig_tool::PoseGrab;

use super::actions::{has_bones, Acts};
use crate::app::shell::commands::{CommandTable, Handler};
use fl_doc::store::UiPatch;

/// Registers every `rig.*` command and the five tools' own commands. Registered after the drawing tools', so Delete can be wrapped.
pub fn register(table: &mut CommandTable, acts: &Rc<Acts>) {
    let sto = acts.store.clone();
    let on = {
        let sto = sto.clone();
        move |f: Rc<dyn Fn(&fl_doc::store::Store) -> bool>| {
            let sto = sto.clone();
            move || sto.try_borrow().map(|s| f(&s)).unwrap_or(true)
        }
    };
    let mut add = |id: &str, h: Handler| table.register(id, h);
    let a = |acts: &Rc<Acts>, f: fn(&Acts)| {
        let acts = acts.clone();
        Handler::new(move || f(&acts))
    };

    // The tools on the rail: a key or a click picks one.
    for id in fl_doc::rig_tool::TOOL_IDS {
        let (st, st2, tool, tool2) = (sto.clone(), sto.clone(), id.to_string(), id.to_string());
        let h = Handler::new(move || {
            if let Ok(mut s) = st.try_borrow_mut() {
                s.set_ui(UiPatch { tool: Some(tool.clone()), ..Default::default() });
            }
        })
        .checked(move || st2.try_borrow().map(|s| s.ui().tool == tool2).unwrap_or(false));
        add(&format!("tools.{id}"), h);
    }

    add("rig.addBones", a(acts, Acts::add_bones));
    add("rig.autoAttach", a(acts, Acts::auto_attach).enabled(on(Rc::new(has_bones))));
    add("rig.bendLayer", a(acts, Acts::bend_layer).enabled(on(Rc::new(Acts::can_bend))));
    add("rig.paintWeights", a(acts, Acts::paint_weights).enabled({
        let acts = acts.clone();
        move || acts.weight_target()
    }));
    for (id, f) in [("rig.smoothWeights", Acts::smooth_weights as fn(&Acts)), ("rig.normaliseWeights", Acts::normalise_weights)] {
        let acts2 = acts.clone();
        add(id, a(acts, f).enabled(move || acts2.weight_target()));
    }
    add(
        "rig.detachLayer",
        a(acts, Acts::detach_layer).enabled(on(Rc::new(|s: &fl_doc::store::Store| fl_doc::doc::find_layer(s.doc(), s.ui().active_layer_id.as_deref()).is_some_and(|l| fl_doc::jv::has(l, "bind"))))),
    );
    add("rig.savePose", a(acts, Acts::save_pose).enabled(on(Rc::new(has_bones))));
    add("rig.mirrorPose", a(acts, Acts::mirror_pose).enabled(on(Rc::new(has_bones))));
    add("rig.swapSides", a(acts, Acts::swap_sides).enabled(on(Rc::new(has_bones))));
    add("rig.resetPose", a(acts, Acts::reset_pose).enabled(on(Rc::new(has_bones))));
    let picked = |f: fn(&Acts) -> bool| {
        let acts = acts.clone();
        move || f(&acts)
    };
    add("rig.togglePin", a(acts, Acts::toggle_pin).enabled(picked(Acts::selected_bone_exists)));
    add("rig.deleteBone", a(acts, Acts::delete_bone).enabled(picked(Acts::selected_bone_exists)));
    add("rig.deleteBranch", a(acts, Acts::delete_branch).enabled(picked(Acts::selected_bone_exists)));
    add("rig.addChildBone", a(acts, Acts::add_child_bone).enabled(picked(Acts::selected_bone_exists)));
    add("rig.renameBone", a(acts, Acts::rename_picked).enabled(picked(Acts::selected_bone_exists)));
    add("rig.pickParent", {
        let acts2 = acts.clone();
        Handler::new(move || acts2.pick_step(true)).enabled(picked(Acts::picked_has_parent))
    });
    add("rig.pickChild", {
        let acts2 = acts.clone();
        Handler::new(move || acts2.pick_step(false)).enabled(picked(Acts::picked_has_child))
    });
    for (id, g) in [("turn", PoseGrab::Turn), ("stretch", PoseGrab::Stretch), ("pin", PoseGrab::Pin)] {
        let (acts1, acts2) = (acts.clone(), acts.clone());
        add(&format!("rig.grab.{id}"), Handler::new(move || acts1.set_grab(g)).checked(move || acts2.tools.try_borrow().map(|t| t.ui.grab == g).unwrap_or(false)));
    }
    let (acts1, acts2) = (acts.clone(), acts.clone());
    add("rig.boneLook", Handler::new(move || acts1.toggle_look()).checked(move || acts2.tools.try_borrow().map(|t| t.ui.look == fl_doc::rig_tool::BoneLook::Capsule).unwrap_or(false)));

    // While a bone tool is out with a bone picked, Delete takes the bone away (not the shapes on the layer).
    if let Some(crate::app::shell::commands::Action::Handler(del)) = table.get("edit.delete").cloned() {
        let (acts1, acts2, del1, del2) = (acts.clone(), acts.clone(), del.clone(), del.clone());
        let run = Handler::new(move || if acts1.delete_is_bone() { acts1.delete_bone() } else { (del1.run)() }).enabled(move || acts2.delete_is_bone() || del2.enabled.as_ref().is_none_or(|e| e()));
        let mut run = run;
        run.checked = del.checked.clone();
        run.reason = del.reason.clone();
        run.label = del.label.clone();
        run.repeats = del.repeats;
        table.unregister("edit.delete");
        table.register("edit.delete", run);
    }
}
