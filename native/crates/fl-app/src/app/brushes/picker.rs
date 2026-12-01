//! The brush picker (`src/brushes/BrushPicker.tsx`): one button in the brush options that drops a list of every brush by group, with
//! your favourites and the ones you used lately on top. Pick one and it goes in the brush in use.

use super::{starter_groups, Library, Side};
use crate::app::controls::Skin;
use crate::app::dock::panel::PanelCx;
use crate::app::shell::menu_ui::{self, Node};
use crate::app::shell::theme::font;
use crate::app::shell::tip::TipExt;
use crate::app::shell::widgets::{layout, select_height};
use egui::{pos2, vec2, Color32, CornerRadius, Rect, Sense, Stroke, StrokeKind, Ui};
use fl_doc::brush_library as lib;
use std::collections::BTreeMap;
use std::rc::Rc;

#[derive(Default)]
pub struct State {
    pub open: Option<(Rect, menu_ui::State)>,
    /// The tip's list, when it is open.
    pub tip: Option<(Rect, menu_ui::State)>,
    /// A command asked for the picker: it opens the next time the button is drawn.
    /// How many more frames to keep asking (the options may not be on screen the first frame).
    pub wanted: u8,
}

const RECENT_SHOWN: usize = 5;

/// The rows of the list: favourites, recent, then every group. `lit` is the brush in use.
pub fn rows(lib_: &Library, lit: Option<&str>) -> Vec<Node> {
    // Only the brushes this kind of layer can draw: a vector brush has no pixel version here yet, and the other way round.
    let side = lib_.side();
    let all: Vec<super::Listed> = lib_.every().into_iter().filter(|p| if side == Side::Vector { p.vector.is_some() } else { p.pixel.is_some() }).collect();
    let row = |p: &super::Listed| Node::Command { id: p.id.clone(), label: p.name.clone(), caps: vec![], enabled: true, checked: lit == Some(p.id.as_str()), why: None };
    let mut out: Vec<Node> = Vec::new();
    let fav: Vec<Node> = lib_.favourites().iter().filter_map(|id| all.iter().find(|p| p.id == *id)).map(row).collect();
    if !fav.is_empty() {
        out.push(Node::Submenu { label: "Favourites".into(), rows: fav });
    }
    let recent: Vec<Node> = lib_.recent().iter().filter_map(|id| all.iter().find(|p| p.id == *id)).take(RECENT_SHOWN).map(row).collect();
    if !recent.is_empty() {
        out.push(Node::Submenu { label: "Recent".into(), rows: recent });
    }
    for g in starter_groups() {
        let inner: Vec<Node> = all.iter().filter(|p| p.builtin && p.group == g).map(row).collect();
        if !inner.is_empty() {
            out.push(Node::Submenu { label: g, rows: inner });
        }
    }
    // Yours: by group, "My brushes" first.
    let mut mine: BTreeMap<String, Vec<Node>> = BTreeMap::new();
    for p in all.iter().filter(|p| !p.builtin) {
        mine.entry(p.group.clone()).or_default().push(row(p));
    }
    if let Some(rows) = mine.remove(lib::MY_GROUP) {
        out.push(Node::Submenu { label: lib::MY_GROUP.into(), rows });
    }
    for (label, rows) in mine {
        out.push(Node::Submenu { label, rows });
    }
    out
}

/// The button, and the list when it is open. Returns true when a brush was picked.
pub fn button(lib_: &Rc<Library>, ui: &mut Ui, cx: &mut PanelCx<'_>, s: Skin) -> bool {
    let side = lib_.side();
    let (lit, changed) = lib_.state(side);
    let current = lit.as_deref().and_then(|id| lib_.find(id)).map(|p| p.name).unwrap_or_else(|| "Your own brush".to_string());
    let current = if changed { format!("{current} (changed)") } else { current };
    let w = ui.available_width();
    let (r, resp) = ui.allocate_exact_size(vec2(w, select_height(s.look)), Sense::click());
    crate::app::shell::pointer::hand(&resp);
    let rad = CornerRadius::same(s.look.metrics().radius_small.round() as u8);
    let wanted = {
        let mut p = lib_.picker.borrow_mut();
        let w = p.wanted > 0;
        p.wanted = p.wanted.saturating_sub(1);
        w
    };
    let open = lib_.picker.borrow().open.is_some();
    let p = ui.painter();
    p.rect_filled(r, rad, s.pal.panel_2);
    p.rect_stroke(r, rad, Stroke::new(1.0, if open || resp.hovered() { s.pal.accent } else { s.pal.line }), StrokeKind::Inside);
    let g = layout(p, &current, font(s.look, 400, s.look.metrics().fs), s.pal.text);
    p.galley(pos2(r.left() + 14.0, r.center().y - g.size().y / 2.0), g, Color32::PLACEHOLDER);
    let c = pos2(r.right() - 14.0, r.center().y);
    p.add(egui::Shape::convex_polygon(vec![pos2(c.x - 4.0, c.y - 2.0), pos2(c.x + 4.0, c.y - 2.0), pos2(c.x, c.y + 3.0)], s.pal.muted, Stroke::NONE));
    let clicked = resp.clicked();
    resp.tip("Pick one of the ready-made brushes, or one you saved. Change any slider below and it becomes your own.");
    if wanted {
        // Asked for by a command: bring the button into view, since the options may sit scrolled away.
        ui.scroll_to_rect(r, Some(egui::Align::Center));
    }
    if clicked || (wanted && !open) {
        lib_.picker.borrow_mut().open = if open && clicked { None } else { Some((r, menu_ui::State { open: Some(0), ..Default::default() })) };
    }
    let Some((anchor, mut st)) = lib_.picker.borrow_mut().open.take() else { return false };
    let nodes = rows(lib_, lit.as_deref());
    let look = cx.look;
    let res = menu_ui::dropdown(ui.ctx(), &mut st, anchor, &nodes, &cx.pal, look, cx.shell.icons_mut(), &[anchor]);
    if let Some(id) = res.run {
        lib_.picker.borrow_mut().wanted = 0;
        lib_.pick(&id);
        return true;
    }
    if st.open.is_some() {
        lib_.picker.borrow_mut().open = Some((anchor, st));
    } else {
        lib_.picker.borrow_mut().wanted = 0;
    }
    false
}

/// The tip: a select that says which tip the brush draws with, and drops the list of them (plain, chalk, charcoal...).
pub fn tip_button(lib_: &Rc<Library>, ui: &mut Ui, cx: &mut PanelCx<'_>, s: Skin) {
    let now = lib_.tip_kind();
    let label = now.as_deref().and_then(|k| fl_geom::tip::TIPS.iter().find(|t| t.id == k)).map_or("Plain", |t| t.label);
    let w = ui.available_width();
    let (r, resp) = ui.allocate_exact_size(vec2(w, select_height(s.look)), Sense::click());
    crate::app::shell::pointer::hand(&resp);
    let rad = CornerRadius::same(s.look.metrics().radius_small.round() as u8);
    let open = lib_.picker.borrow().tip.is_some();
    let p = ui.painter();
    p.rect_filled(r, rad, s.pal.panel_2);
    p.rect_stroke(r, rad, Stroke::new(1.0, if open || resp.hovered() { s.pal.accent } else { s.pal.line }), StrokeKind::Inside);
    let g = layout(p, &format!("Tip: {label}"), font(s.look, 400, s.look.metrics().fs), s.pal.text);
    p.galley(pos2(r.left() + 14.0, r.center().y - g.size().y / 2.0), g, Color32::PLACEHOLDER);
    let c = pos2(r.right() - 14.0, r.center().y);
    p.add(egui::Shape::convex_polygon(vec![pos2(c.x - 4.0, c.y - 2.0), pos2(c.x + 4.0, c.y - 2.0), pos2(c.x, c.y + 3.0)], s.pal.muted, Stroke::NONE));
    let clicked = resp.clicked();
    resp.tip("What the line is made of: a smooth solid line, chalk, charcoal, watercolour, a stamp, a pen nib, your own drawing, or bristles.");
    if clicked {
        lib_.picker.borrow_mut().tip = if open { None } else { Some((r, menu_ui::State { open: Some(0), ..Default::default() })) };
    }
    let Some((anchor, mut st)) = lib_.picker.borrow_mut().tip.take() else { return };
    let mut nodes = vec![Node::Command { id: "plain".into(), label: "Plain".into(), caps: vec![], enabled: true, checked: now.is_none(), why: None }];
    nodes.extend(fl_geom::tip::TIPS.iter().map(|t| Node::Command { id: t.id.into(), label: t.label.into(), caps: vec![], enabled: true, checked: now.as_deref() == Some(t.id), why: None }));
    let look = cx.look;
    let res = menu_ui::dropdown(ui.ctx(), &mut st, anchor, &nodes, &cx.pal, look, cx.shell.icons_mut(), &[anchor]);
    if let Some(id) = res.run {
        lib_.set_tip_kind(if id == "plain" { None } else { Some(id.as_str()) });
        return;
    }
    if st.open.is_some() {
        lib_.picker.borrow_mut().tip = Some((anchor, st));
    }
}
