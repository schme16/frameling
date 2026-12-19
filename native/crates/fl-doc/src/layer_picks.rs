//! Picking several layers at once (Ctrl or Shift and a click in the layer list), and what the list's buttons and commands then act on.
//!
//! The active layer is still the one you draw on; the others are picked along with it. The picks only count while they hold the active
//! layer, so picking a layer any other way (a click on the canvas, a new layer, a command) leaves just that one picked without anything
//! having to clear them. Pure functions, so the tests need no window.

use crate::doc::layers;
use crate::jv::s;
use crate::store::UiState;
use serde_json::Value;

/// The layers picked now, in the document's order (bottom first): the picks when they hold the active layer, else just the active layer.
/// Layers that are gone are left out.
pub fn picked(doc: &Value, ui: &UiState) -> Vec<String> {
    let active = ui.active_layer_id.as_deref();
    let multi = ui.layer_picks.len() > 1 && active.is_some_and(|a| ui.layer_picks.iter().any(|p| p == a));
    layers(doc)
        .iter()
        .filter_map(|l| s(l, "id"))
        .filter(|id| if multi { ui.layer_picks.iter().any(|p| p == id) } else { Some(*id) == active })
        .map(str::to_string)
        .collect()
}

/// Are several layers picked?
pub fn several(doc: &Value, ui: &UiState) -> bool {
    picked(doc, ui).len() > 1
}

/// What a click on a row of the layer list does to the picks. `order` is every layer id as the list shows them, top first (both halves of
/// a pair, next to each other), `row` the ids the clicked row stands for (two for a pair), `now` what is picked and `active` the layer you
/// draw on. Returns the new picks (empty when it is just one) and the layer to draw on.
///
/// - A plain click picks just that row.
/// - Ctrl+click adds the row to the picks, or takes it out (the layer to draw on moves to one still picked).
/// - Shift+click picks every row from the layer you draw on to the clicked one; Ctrl+Shift adds that run to what is picked.
pub fn click(order: &[String], row: &[String], now: &[String], active: Option<&str>, ctrl: bool, shift: bool) -> (Vec<String>, Option<String>) {
    let Some(first) = row.first().cloned() else { return (Vec::new(), active.map(str::to_string)) };
    let mut set: Vec<String> = if now.is_empty() { active.map(|a| vec![a.to_string()]).unwrap_or_default() } else { now.to_vec() };
    if shift {
        let anchor = active.and_then(|a| order.iter().position(|x| x == a));
        let at = order.iter().position(|x| *x == first);
        let (Some(a), Some(b)) = (anchor, at) else { return (Vec::new(), Some(first)) };
        let run: Vec<String> = order[a.min(b)..=a.max(b)].to_vec();
        if !ctrl {
            set = run;
        } else {
            for id in run {
                if !set.contains(&id) {
                    set.push(id);
                }
            }
        }
        // A pair's other half comes along when the run ends on it.
        for id in row {
            if !set.contains(id) {
                set.push(id.clone());
            }
        }
        return (tidy(order, set), active.map(str::to_string));
    }
    if !ctrl {
        return (Vec::new(), Some(first));
    }
    let picked = row.iter().all(|id| set.contains(id));
    if picked {
        set.retain(|id| !row.contains(id));
        if set.is_empty() {
            // The last one stays picked: there is always a layer to draw on.
            return (Vec::new(), Some(first));
        }
        let draw_on = match active {
            Some(a) if set.iter().any(|x| x == a) => a.to_string(),
            _ => order.iter().find(|x| set.contains(x)).cloned().unwrap_or_else(|| set[0].clone()),
        };
        return (tidy(order, set), Some(draw_on));
    }
    for id in row {
        if !set.contains(id) {
            set.push(id.clone());
        }
    }
    (tidy(order, set), Some(first))
}

/// The picks in the list's order, or none when it comes down to one layer.
fn tidy(order: &[String], set: Vec<String>) -> Vec<String> {
    let out: Vec<String> = order.iter().filter(|x| set.contains(x)).cloned().collect();
    if out.len() > 1 { out } else { Vec::new() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::initial_ui;
    use serde_json::json;

    fn ids(v: &[&str]) -> Vec<String> {
        v.iter().map(|x| x.to_string()).collect()
    }

    /// Rows top first: a, b, c, d.
    fn order() -> Vec<String> {
        ids(&["a", "b", "c", "d"])
    }

    #[test]
    fn a_plain_click_picks_just_that_row() {
        assert_eq!(click(&order(), &ids(&["c"]), &ids(&["a", "b"]), Some("a"), false, false), (vec![], Some("c".into())));
    }

    #[test]
    fn ctrl_click_adds_and_takes_away() {
        let (p, a) = click(&order(), &ids(&["c"]), &[], Some("a"), true, false);
        assert_eq!((p.clone(), a.clone()), (ids(&["a", "c"]), Some("c".into())));
        // Taking out the one you draw on moves drawing to one still picked.
        let (p, a) = click(&order(), &ids(&["c"]), &p, a.as_deref(), true, false);
        assert_eq!((p, a), (vec![], Some("a".into())));
        // Ctrl+click on the only one picked keeps it.
        assert_eq!(click(&order(), &ids(&["a"]), &[], Some("a"), true, false), (vec![], Some("a".into())));
    }

    #[test]
    fn shift_click_picks_the_run_from_the_layer_you_draw_on() {
        assert_eq!(click(&order(), &ids(&["d"]), &[], Some("b"), false, true), (ids(&["b", "c", "d"]), Some("b".into())));
        assert_eq!(click(&order(), &ids(&["a"]), &ids(&["b", "c", "d"]), Some("b"), false, true), (ids(&["a", "b"]), Some("b".into())));
        // Ctrl+Shift adds the run to what is picked.
        assert_eq!(click(&order(), &ids(&["b"]), &ids(&["c", "d"]), Some("d"), true, true).0, ids(&["b", "c", "d"]));
        assert_eq!(click(&order(), &ids(&["a"]), &ids(&["c", "d"]), Some("c"), true, true).0, ids(&["a", "b", "c", "d"]));
    }

    #[test]
    fn a_pair_row_brings_both_halves() {
        let order = ids(&["a", "p1", "p2", "d"]);
        assert_eq!(click(&order, &ids(&["p1", "p2"]), &[], Some("a"), true, false).0, ids(&["a", "p1", "p2"]));
        assert_eq!(click(&order, &ids(&["p1", "p2"]), &[], Some("a"), false, true).0, ids(&["a", "p1", "p2"]));
    }

    #[test]
    fn the_picks_count_only_while_they_hold_the_layer_you_draw_on() {
        let doc = json!({"layers": [{"id": "d"}, {"id": "c"}, {"id": "b"}, {"id": "a"}]});
        let mut ui = initial_ui(&doc);
        ui.active_layer_id = Some("b".into());
        ui.layer_picks = ids(&["a", "b", "gone"]);
        assert_eq!(picked(&doc, &ui), ids(&["b", "a"]), "document order, bottom first; gone ones left out");
        assert!(several(&doc, &ui));
        ui.active_layer_id = Some("d".into());
        assert_eq!(picked(&doc, &ui), ids(&["d"]));
        assert!(!several(&doc, &ui));
    }
}
