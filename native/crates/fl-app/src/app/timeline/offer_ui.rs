//! The offer of in-betweens, on the timeline (`TweenOfferView` in `Grid.tsx`, `.tl-offer` in `timeline.css`): click a frame that is held
//! after a key, with another key later on, and a small pill appears on that stretch asking **In-betweens?** with **Move** (a classic
//! tween: the drawing becomes a symbol and glides to the next key), **Morph** (when both keys are plain shapes: one melts into the other)
//! and a cross for **No thanks**. What decides the offer is `tween_offer.rs`; what accepting does is `edit/anywhere.rs` (`make_tween`).

use egui::{pos2, vec2, Align2, Rect, Sense, Stroke, StrokeKind, Ui};
use fl_doc::store::Store;
use fl_doc::tl::symbols_make::TweenKind;

use super::grid_edit::Geo;
use super::layout::row_of_layer_in;
use super::style::Env;
use super::tween_offer::TweenOffer;
use super::TimelinePanel;
use crate::app::shell::tip::TipExt;

/// Where the pieces of the pill are, on screen.
#[derive(Clone, Debug)]
pub struct OfferBox {
    pub pill: Rect,
    pub text: egui::Pos2,
    pub label: &'static str,
    pub moves: Rect,
    pub morph: Option<Rect>,
    pub close: Rect,
}

const MAX_H: f32 = 26.0;
const BTN_H: f32 = 20.0;

/// `fl_doc::tl::pixels::has_art` as the offer's question about a drawing.
fn art_in(store: &Store) -> impl Fn(Option<&serde_json::Value>) -> bool + '_ {
    move |d| d.is_some_and(|d| fl_doc::tl::pixels::has_art(d, &store.blobs))
}

/// Where the pill sits for an offer, and how wide each part is (`left: (start + 1) * cw + 2`, centred in its row).
pub fn offer_box(ui: &Ui, env: &Env, store: &Store, layout: &super::layout::Layout, o: &TweenOffer, g: Geo) -> Option<OfferBox> {
    let row = &layout.rows[row_of_layer_in(store.doc(), layout, Some(&o.layer_id))?];
    let h = MAX_H.min(row.h as f32 - 4.0).max(10.0);
    let top = g.oy + row.y as f32 + 2.0f32.max((row.h as f32 - MAX_H) / 2.0);
    let left = g.fx(o.start + 1.0) + 2.0;
    let p = ui.painter();
    let w_of = |t: &str, weight: u16| p.layout_no_wrap(t.to_string(), env.font(weight, env.small()), env.pal.text).size().x;
    let text_w = w_of("In-betweens?", 400);
    let btn_w = |label: &str| 8.0 + 13.0 + 4.0 + w_of(label, 700) + 8.0;
    let mut x = left + 8.0;
    let text = pos2(x, top + h / 2.0);
    x += text_w + 2.0 + 3.0;
    let cy = top + h / 2.0;
    let btn = |x: f32, w: f32| Rect::from_min_size(pos2(x, cy - BTN_H / 2.0), vec2(w, BTN_H));
    let moves = btn(x, btn_w("Move"));
    x = moves.right() + 3.0;
    let morph = o.morph.then(|| {
        let r = btn(x, btn_w("Morph"));
        x = r.right() + 3.0;
        r
    });
    let close = btn(x, 5.0 + 11.0 + 5.0);
    let pill = Rect::from_min_max(pos2(left, top), pos2(close.right() + 3.0, top + h));
    Some(OfferBox { pill, text, label: "In-betweens?", moves, morph, close })
}

impl TimelinePanel {
    /// Where the offer is on screen now, if there is one.
    pub(super) fn offer_now(&self, ui: &Ui, env: &Env, store: &Store, g: Geo) -> Option<OfferBox> {
        let o = self.ge.offer.offer.as_ref()?;
        let cache = self.cache.as_ref()?;
        offer_box(ui, env, store, &cache.layout, o, g)
    }

    /// Every frame: the offer goes when playing starts, the playhead leaves its stretch, or the stretch is not what it was.
    pub(super) fn offer_keep(&mut self, store: &Store) {
        if self.ge.offer.offer.is_none() {
            return;
        }
        let (doc, ui) = (store.doc(), store.ui());
        let art = art_in(store);
        self.ge.offer.keep_if_fits(doc, ui.playing, ui.frame, ui.active_layer_id.as_deref(), &art);
    }

    /// Draws the pill and answers its buttons.
    pub(super) fn offer_ui(&mut self, env: &mut Env, ui: &mut Ui, store: &mut Store, g: Geo) {
        self.offer_keep(store);
        self.ge.shown = None;
        let Some(b) = self.offer_now(ui, env, store, g) else { return };
        let Some(o) = self.ge.offer.offer.clone() else { return };
        let clip = g.rows_grid;
        if !clip.intersects(b.pill) {
            return;
        }
        self.ge.shown = Some(OfferBox { pill: b.pill, text: b.text, label: b.label, moves: b.moves, morph: b.morph, close: b.close });
        let pal = env.pal;
        let p = ui.painter_at(clip);
        let round = b.pill.height() / 2.0;
        p.rect_filled(b.pill.translate(vec2(0.0, 2.0)).expand(1.0), round, egui::Color32::from_black_alpha(56));
        p.rect_filled(b.pill, round, pal.panel);
        p.rect_stroke(b.pill, round, Stroke::new(1.0, pal.line), StrokeKind::Inside);
        let g_text = p.layout_no_wrap(b.label.to_string(), env.font(400, env.small()), pal.muted);
        p.galley(pos2(b.text.x, b.text.y - g_text.size().y / 2.0), g_text, egui::Color32::PLACEHOLDER);

        let mut accepted: Option<TweenKind> = None;
        let mut closed = false;
        let button = |env: &mut Env, ui: &mut Ui, r: Rect, name: &'static str, icon: &str, label: Option<&str>, tip: String, cmd: &str| -> bool {
            let r = r.intersect(clip);
            if r.width() <= 0.0 {
                return false;
            }
            let raw = ui.interact(r, ui.scope_id().with(("tl-offer", name)), Sense::click());
            let resp = if cmd.is_empty() { raw.tip(tip) } else { raw.tip_cmd(cmd, tip) };
            let resp = super::a11y::button(resp, label.unwrap_or("No thanks").to_string());
            let hot = resp.hovered() || resp.has_focus();
            if hot {
                p.rect_filled(r, r.height() / 2.0, pal.chosen_bg);
            }
            let ink = if hot { pal.chosen_fg } else if label.is_some() { pal.text } else { pal.muted };
            match label {
                Some(l) => {
                    env.icon(&p, icon, pos2(r.left() + 8.0 + 6.5, r.center().y), 13.0, ink);
                    p.text(pos2(r.left() + 8.0 + 13.0 + 4.0, r.center().y), Align2::LEFT_CENTER, l, env.font(700, env.small()), ink);
                }
                None => env.icon(&p, icon, r.center(), 11.0, ink),
            }
            resp.clicked()
        };
        let move_tip = "Move it from this drawing to the next (classic tween)".to_string();
        if button(env, ui, b.moves, "move", "tween", Some("Move"), move_tip, "tween.make") {
            accepted = Some(TweenKind::Classic);
        }
        if let Some(m) = b.morph {
            if button(env, ui, m, "morph", "morph", Some("Morph"), "Melt this drawing's shapes into the next one (shape tween)".into(), "") {
                accepted = Some(TweenKind::Shape);
            }
        }
        if button(env, ui, b.close, "close", "close", None, "No thanks (it won't ask again here until something changes)".into(), "") {
            closed = true;
        }
        // Escape says no thanks.
        if ui.ctx().input(|i| i.key_pressed(egui::Key::Escape)) && ui.rect_contains_pointer(b.pill.expand(40.0)) {
            closed = true;
        }
        if let Some(kind) = accepted {
            self.ge.offer.close();
            if let Some(hub) = self.hub.clone() {
                crate::app::timeline::edit::anywhere::make_tween(store, &hub, Some(&o.layer_id), Some(o.start), kind);
            }
        } else if closed {
            let doc = store.doc().clone();
            self.ge.offer.dismiss(&doc);
        }
    }
}
