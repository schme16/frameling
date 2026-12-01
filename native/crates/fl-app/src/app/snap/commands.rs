//! The Snapping commands (`src/canvas/snapCommands.ts`, `snapOps.ts`): the master switch, a tick for each thing to snap to, the pen's own
//! switch and "all layers", and the options window. They change the View settings (`canvas::overlays::ViewOpts`), which are kept between
//! sessions; the drawing tools read them every frame (`App::draw_frame`).

use super::{SnapContext, SnapTarget, SNAP_TARGETS};
use crate::app::canvas::overlays::{Overlays, ViewOpts};
use crate::app::shell::commands::{CommandTable, Handler};
use fl_doc::doc::{find_layer, layers};
use fl_doc::jv::s;
use fl_doc::store::Store;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// The kind of work the open layer is: pixel layers have their own ticks (`currentSnapContext`).
pub fn current_context(store: &Store) -> SnapContext {
    let l = find_layer(store.doc(), store.ui().active_layer_id.as_deref()).or_else(|| layers(store.doc()).last());
    if l.is_some_and(|l| s(l, "kind") == Some("pixel")) { SnapContext::Pixel } else { SnapContext::Vector }
}

/// The kind of work a target's command is about: where it means something, preferring the layer in hand (`contextFor`).
pub fn context_for(t: SnapTarget, store: &Store) -> SnapContext {
    let here = current_context(store);
    if t.applies_in(here) {
        return here;
    }
    [SnapContext::Vector, SnapContext::Pixel, SnapContext::Artboard].into_iter().find(|c| t.applies_in(*c)).unwrap_or(here)
}

/// `snapCommands.ts`'s words: the label of each tick's command.
pub fn label_of(t: SnapTarget) -> &'static str {
    match t {
        SnapTarget::Page => "Snap to page edges",
        SnapTarget::Centre => "Snap to page middle",
        SnapTarget::Guides => "Snap to guides",
        SnapTarget::Grid => "Snap to the grid",
        SnapTarget::Points => "Snap to line ends and points",
        SnapTarget::Shapes => "Snap to other shapes",
        SnapTarget::Spacing => "Snap to equal gaps",
        SnapTarget::Perspective => "Snap to perspective lines",
        SnapTarget::Plugins => "Snap to plugin guides",
        SnapTarget::Cells => "Snap to pixel cells",
        SnapTarget::Angles => "Snap to angle steps (Shift)",
        SnapTarget::Artboards => "Snap to other artboards",
    }
}

fn picked(o: &ViewOpts, ctx: SnapContext, t: SnapTarget) -> bool {
    o.snap_picks.for_ctx(ctx).get(t)
}

fn pick(o: &mut ViewOpts, ctx: SnapContext, t: SnapTarget, on: bool) {
    if !t.applies_in(ctx) {
        return;
    }
    match ctx {
        SnapContext::Vector => o.snap_picks.vector.set(t, on),
        SnapContext::Pixel => o.snap_picks.pixel.set(t, on),
        SnapContext::Artboard => o.snap_picks.artboard.set(t, on),
    }
}

/// Puts every snapping choice back as it came (`resetSnapPicks`).
pub fn reset(o: &mut ViewOpts) {
    let d = ViewOpts::default();
    o.snap_picks = d.snap_picks;
    o.snap_distance = d.snap_distance;
    o.snap_draw = d.snap_draw;
    o.snap_draw_distance = d.snap_draw_distance;
    o.snap_all_layers = d.snap_all_layers;
}

/// `view.snap`, `view.snap.<target>`, `view.snap.draw`, `view.snap.allLayers` and `view.snapOptions`.
pub fn register(commands: &mut CommandTable, opts: &Rc<Cell<ViewOpts>>, store: &Rc<RefCell<Store>>, show_options: &Rc<Cell<bool>>) {
    let (a, b) = (opts.clone(), opts.clone());
    commands.register("view.snap", Handler::new(move || Overlays::set(&a, |o| o.snap = !o.snap)).checked(move || b.get().snap));
    let (a, b) = (opts.clone(), opts.clone());
    commands.register("view.snap.draw", Handler::new(move || Overlays::set(&a, |o| o.snap_draw = !o.snap_draw)).checked(move || b.get().snap_draw));
    let (a, b) = (opts.clone(), opts.clone());
    commands.register("view.snap.allLayers", Handler::new(move || Overlays::set(&a, |o| o.snap_all_layers = !o.snap_all_layers)).checked(move || b.get().snap_all_layers));
    for t in SNAP_TARGETS {
        let (a, b, st, st2) = (opts.clone(), opts.clone(), store.clone(), store.clone());
        commands.register(
            &format!("view.snap.{}", t.id()),
            Handler::new(move || {
                let Ok(s) = st.try_borrow() else { return };
                let ctx = context_for(t, &s);
                drop(s);
                Overlays::set(&a, |o| {
                    let now = picked(o, ctx, t);
                    pick(o, ctx, t, !now);
                });
            })
            .checked(move || st2.try_borrow().map(|s| picked(&b.get(), context_for(t, &s), t)).unwrap_or(false)),
        );
    }
    let flag = show_options.clone();
    commands.register("view.snapOptions", Handler::new(move || flag.set(true)));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tick_goes_where_it_means_something() {
        let store = Store::new(serde_json::json!({"id": "d", "width": 100, "height": 100, "layers": [{"id": "l", "kind": "pixel", "cels": []}]}));
        assert_eq!(context_for(SnapTarget::Cells, &store), SnapContext::Pixel);
        assert_eq!(context_for(SnapTarget::Shapes, &store), SnapContext::Vector);
        assert_eq!(context_for(SnapTarget::Artboards, &store), SnapContext::Artboard);
        assert_eq!(context_for(SnapTarget::Page, &store), SnapContext::Pixel);
    }

    #[test]
    fn picks_are_kept_and_put_back() {
        let mut o = ViewOpts::default();
        pick(&mut o, SnapContext::Vector, SnapTarget::Shapes, false);
        pick(&mut o, SnapContext::Pixel, SnapTarget::Shapes, true);
        assert!(!picked(&o, SnapContext::Vector, SnapTarget::Shapes));
        assert!(!picked(&o, SnapContext::Pixel, SnapTarget::Shapes), "shapes mean nothing on a pixel layer");
        let saved = ViewOpts::from_json(&o.to_json());
        assert_eq!(saved.snap_picks, o.snap_picks);
        reset(&mut o);
        assert!(picked(&o, SnapContext::Vector, SnapTarget::Shapes));
    }
}
