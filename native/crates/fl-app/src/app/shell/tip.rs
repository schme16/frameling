//! Tooltips (`Tooltips.tsx`, `tipPlace.ts` and the `.ui-tip` rules of `ui.css`), for the whole app: a name, what it does, the key, on
//! the surface the theme gives tips, with a small arrow towards the thing. A tip waits a moment before it shows (a touch longer the
//! first time, none when another was just up), sits above the thing and drops below only when there is no room, and a small thing at
//! the left edge (a tool on the rail) gets its tip on its right.
//!
//! A part says what it is over with `tip::tip(&resp, "Name", Some("What it does"), &keys)`, one line, and the app draws the tip that is
//! wanted once a frame with `tip::draw`. What is wanted is kept in the egui context, so any part can ask, in any panel or window.

use std::time::{Duration, Instant};

use egui::{Area, Color32, Context, Id, Order, Rect, Response, Stroke, StrokeKind, pos2, vec2};

use super::theme::{Look, Palette, font};
use super::widgets::{CapLook, caps_width, paint_caps, shadow_shape};

fn cr(r: f32) -> egui::CornerRadius {
    egui::CornerRadius::same(r.round().clamp(0.0, 255.0) as u8)
}

/// Space between the thing and the tip, enough for the arrow's point.
pub const TIP_GAP: f32 = 12.0;
/// The tip never gets nearer the window edge than this.
pub const TIP_MARGIN: f32 = 8.0;
/// The arrow keeps this far from the tip's corners, so it never rides over the rounding.
pub const ARROW_INSET: f32 = 14.0;
/// How far the middle of the thing may be past the arrow's reach before the arrow is left off.
pub const ARROW_REACH: f32 = 14.0;
/// How long a tip waits, and how soon after another one it shows at once.
pub const SHOW_AFTER: Duration = Duration::from_millis(550);
pub const QUICK_WITHIN: Duration = Duration::from_millis(400);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TipSide {
    Above,
    Below,
    Right,
    Left,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placement {
    pub left: f32,
    pub top: f32,
    pub side: TipSide,
    /// Where the arrow's middle sits along the tip's edge, from the tip's left (above, below) or top (right, left). None: no arrow.
    pub arrow: Option<f32>,
}

/// The arrow's offset along the tip's edge for a target at `target`, or None if out of reach.
pub fn arrow_offset(target: f32, edge_start: f32, edge_length: f32) -> Option<f32> {
    let raw = target - edge_start;
    let lo = ARROW_INSET.min(edge_length / 2.0);
    let hi = (edge_length - ARROW_INSET).max(edge_length / 2.0);
    let at = raw.clamp(lo, hi);
    ((raw - at).abs() <= ARROW_REACH).then_some(at)
}

fn overlaps(a: Rect, b: Rect) -> bool {
    a.left() < b.right() && a.right() > b.left() && a.top() < b.bottom() && a.bottom() > b.top()
}

/// A thing at the left edge and small: a tool in the rail. Its tip goes to its right, not over the canvas edge.
pub fn is_rail_thing(r: Rect) -> bool {
    r.width() < 60.0 && r.left() < 70.0 && r.height() < 60.0
}

/// Where a tip of this size goes for a thing, in a window of this size.
pub fn place_tip(thing: Rect, tip: egui::Vec2, view: egui::Vec2) -> Placement {
    let (w, h) = (tip.x, tip.y);
    let (cx, cy) = (thing.center().x, thing.center().y);
    let finish = |left: f32, top: f32, side: TipSide| {
        let b = Rect::from_min_size(pos2(left, top), vec2(w, h));
        let horizontal = matches!(side, TipSide::Above | TipSide::Below);
        let arrow = if overlaps(b, thing) { None } else if horizontal { arrow_offset(cx, left, w) } else { arrow_offset(cy, top, h) };
        Placement { left, top, side, arrow }
    };
    if is_rail_thing(thing) {
        let left = (view.x - w - TIP_MARGIN).min(thing.right() + TIP_GAP);
        return finish(left.max(TIP_MARGIN), (cy - h / 2.0).clamp(TIP_MARGIN, (view.y - h - TIP_MARGIN).max(TIP_MARGIN)), TipSide::Right);
    }
    let left = (cx - w / 2.0).clamp(TIP_MARGIN, (view.x - w - TIP_MARGIN).max(TIP_MARGIN));
    let room_above = thing.top() - TIP_GAP - TIP_MARGIN - h;
    let room_below = view.y - TIP_MARGIN - (thing.bottom() + TIP_GAP) - h;
    if room_above >= 0.0 {
        return finish(left, thing.top() - TIP_GAP - h, TipSide::Above);
    }
    if room_below >= 0.0 {
        return finish(left, thing.bottom() + TIP_GAP, TipSide::Below);
    }
    let up = room_above >= room_below;
    let top = (if up { thing.top() - TIP_GAP - h } else { thing.bottom() + TIP_GAP }).clamp(TIP_MARGIN, (view.y - h - TIP_MARGIN).max(TIP_MARGIN));
    finish(left, top, if up { TipSide::Above } else { TipSide::Below })
}

/// What a tip says.
#[derive(Clone, Debug, PartialEq)]
pub struct TipContent {
    pub title: String,
    pub desc: Option<String>,
    pub keys: Vec<String>,
}

/// Which tip is wanted, which is up, and when the last one was.
#[derive(Default, Clone)]
pub struct TipState {
    /// What the pointer is over this frame, if it has a tip.
    pub seen: Option<(Id, Rect, TipContent)>,
    /// What it was over, and since when.
    pub over: Option<(Id, Instant)>,
    pub last_shown: Option<Instant>,
}

fn state_id() -> Id {
    Id::NULL.with("shared-tip-state")
}

fn with_state<R>(ctx: &Context, f: impl FnOnce(&mut TipState) -> R) -> R {
    ctx.data_mut(|d| f(d.get_temp_mut_or_default::<TipState>(state_id())))
}

/// Says what the pointer is over, so the tip for it shows once the pointer has stayed a moment. Nothing shows while a button is down
/// (a press or a drag has begun). `resp` is the thing the tip is about.
pub fn tip(resp: &Response, title: &str, desc: Option<&str>, keys: &[String]) -> Response {
    if resp.hovered() && !resp.ctx.input(|i| i.pointer.any_down()) && !menu_open(&resp.ctx) {
        let seen = (resp.id, resp.rect, TipContent { title: title.to_string(), desc: desc.map(str::to_string), keys: keys.to_vec() });
        with_state(&resp.ctx, |s| s.seen = Some(seen));
    }
    resp.clone()
}

fn menu_id() -> Id {
    Id::NULL.with("menu-open-at")
}

/// A menu is showing this frame: tips keep out of its way (a tip over its first rows hides what you came to pick).
pub fn menu_shown(ctx: &Context) {
    let n = ctx.cumulative_pass_nr();
    ctx.data_mut(|d| d.insert_temp(menu_id(), n));
}

/// Was a menu showing this frame or the last?
pub fn menu_open(ctx: &Context) -> bool {
    let n = ctx.cumulative_pass_nr();
    ctx.data(|d| d.get_temp::<u64>(menu_id())).is_some_and(|at| at + 1 >= n)
}

/// The same, as a call on the response: `ui.interact(..).tip("Back one frame")`.
pub trait TipExt {
    /// A one-line tip, the way a plain `title` is in today's app.
    fn tip(self, title: impl AsRef<str>) -> Response;
    /// A one-line tip for a button that runs this command: the words, with its key in brackets.
    fn tip_cmd(self, command: &str, title: impl AsRef<str>) -> Response;
    /// A tip with a description and key caps.
    fn tip_full(self, title: &str, desc: Option<&str>, keys: &[String]) -> Response;
}

impl TipExt for Response {
    fn tip(self, title: impl AsRef<str>) -> Response {
        tip(&self, title.as_ref(), None, &[])
    }
    fn tip_cmd(self, command: &str, title: impl AsRef<str>) -> Response {
        // A quest step can point at the button.
        crate::app::quests::targets::note(&self.ctx, &format!("cmd:{command}"), self.rect);
        tip(&self, &command_text(command, title.as_ref()), None, &[])
    }
    fn tip_full(self, title: &str, desc: Option<&str>, keys: &[String]) -> Response {
        tip(&self, title, desc, keys)
    }
}

/// A tip that is one line, the way a plain `title` is in today's app.
pub fn tip_line(resp: &Response, title: &str) -> Response {
    tip(resp, title, None, &[])
}

/// A tip for a button that runs a command: its name, with the keys it has in brackets, as `tip(id, text)` in `timeline/cmd.ts` makes.
pub fn tip_command(resp: &Response, command: &str, text: &str) -> Response {
    tip_line(resp, &command_text(command, text))
}

/// `text`, with the first key of the command after it in brackets (`Back one frame (Left)`).
pub fn command_text(command: &str, text: &str) -> String {
    match command_keys::label(command) {
        Some(k) => format!("{text} ({k})"),
        None => text.to_string(),
    }
}

/// The first key each command has now (its default, or what the person set), so any part can show it without asking the shell.
pub mod command_keys {
    use std::cell::RefCell;
    use std::collections::HashMap;

    thread_local! {
        static KEYS: RefCell<(HashMap<String, String>, bool)> = RefCell::new((HashMap::new(), false));
    }

    /// The shell hands over every command's first key whenever the keymap changes.
    pub fn publish(keys: HashMap<String, String>, mac: bool) {
        KEYS.with(|k| *k.borrow_mut() = (keys, mac));
    }

    /// The key as people read it (`Ctrl+Z`), or None for a command with none.
    pub fn label(command: &str) -> Option<String> {
        KEYS.with(|k| {
            let k = k.borrow();
            k.0.get(command).map(|c| fl_doc::keys::combo_label(c, k.1))
        })
    }

    /// The key as separate caps (`["Ctrl", "Z"]`).
    pub fn caps(command: &str) -> Vec<String> {
        KEYS.with(|k| {
            let k = k.borrow();
            k.0.get(command).map(|c| fl_doc::keys::combo_parts(c, k.1)).unwrap_or_default()
        })
    }
}

/// Draws the tip that is wanted, once it has waited long enough. Called once a frame, after everything that asks for one.
pub fn draw(ctx: &Context, pal: &Palette, look: Look) {
    let seen = with_state(ctx, |s| s.seen.take());
    let Some((id, thing, content)) = seen else {
        with_state(ctx, |s| s.over = None);
        return;
    };
    let now = Instant::now();
    let (since, quick) = with_state(ctx, |s| {
        let since = match s.over {
            Some((i, t)) if i == id => t,
            _ => {
                s.over = Some((id, now));
                now
            }
        };
        (since, s.last_shown.is_some_and(|t| now.duration_since(t) < QUICK_WITHIN))
    });
    let waited = now.duration_since(since);
    if !quick && waited < SHOW_AFTER {
        ctx.request_repaint_after(SHOW_AFTER - waited + Duration::from_millis(10));
        return;
    }
    with_state(ctx, |s| s.last_shown = Some(now));
    let m = &look.metrics();
    let view = ctx.content_rect().size();
    let p = ctx.layer_painter(egui::LayerId::new(Order::Tooltip, Id::NULL.with("tip-measure")));
    let keys_w = if content.keys.is_empty() { 0.0 } else { caps_width(&p, &content.keys) + 12.0 };
    let max_inner = 280.0 - 22.0;
    // A long name wraps at the tip's width, as it does in the page.
    let title_g = p.layout_job(egui::text::LayoutJob::simple(content.title.clone(), font(look, 800, m.fs), pal.tip_fg, (max_inner - keys_w).max(80.0)));
    let desc_g = content.desc.as_ref().map(|d| {
        let mut job = egui::text::LayoutJob::simple(d.clone(), font(look, 400, m.fs_small), pal.tip_soft, max_inner);
        job.wrap.max_width = max_inner;
        p.layout_job(job)
    });
    let inner_w = (title_g.size().x + keys_w).max(desc_g.as_ref().map_or(0.0, |d| d.size().x)).min(max_inner);
    let head_h = title_g.size().y.max(if keys_w > 0.0 { 22.0 } else { 0.0 });
    let h = 16.0 + head_h + desc_g.as_ref().map_or(0.0, |d| 3.0 + d.size().y);
    let size = vec2(inner_w + 22.0 + 2.0, h + 2.0);
    let pl = place_tip(thing, size, view);
    let rect = Rect::from_min_size(pos2(pl.left, pl.top), size);
    Area::new(Id::NULL.with("shared-tip")).order(Order::Tooltip).fixed_pos(rect.min).interactable(false).show(ctx, |ui| {
        let (r, _) = ui.allocate_exact_size(size, egui::Sense::hover());
        let p = ui.painter();
        p.add(shadow_shape(r, m.radius_small, &pal.shadow_small));
        if let Some(a) = pl.arrow {
            let s = 5.5;
            let (tip_pt, b1, b2, e1, e2) = match pl.side {
                TipSide::Above => {
                    let x = r.left() + a;
                    (pos2(x, r.bottom() + s), pos2(x - s, r.bottom()), pos2(x + s, r.bottom()), pos2(x - s, r.bottom()), pos2(x + s, r.bottom()))
                }
                TipSide::Below => {
                    let x = r.left() + a;
                    (pos2(x, r.top() - s), pos2(x - s, r.top()), pos2(x + s, r.top()), pos2(x - s, r.top()), pos2(x + s, r.top()))
                }
                TipSide::Right => {
                    let y = r.top() + a;
                    (pos2(r.left() - s, y), pos2(r.left(), y - s), pos2(r.left(), y + s), pos2(r.left(), y - s), pos2(r.left(), y + s))
                }
                TipSide::Left => {
                    let y = r.top() + a;
                    (pos2(r.right() + s, y), pos2(r.right(), y - s), pos2(r.right(), y + s), pos2(r.right(), y - s), pos2(r.right(), y + s))
                }
            };
            p.add(egui::Shape::convex_polygon(vec![tip_pt, b1, b2], pal.tip_bg, Stroke::NONE));
            p.line_segment([e1, tip_pt], Stroke::new(1.0, pal.tip_line));
            p.line_segment([tip_pt, e2], Stroke::new(1.0, pal.tip_line));
        }
        p.rect_filled(r, cr(m.radius_small), pal.tip_bg);
        p.rect_stroke(r, cr(m.radius_small), Stroke::new(1.0, pal.tip_line), StrokeKind::Inside);
        // The arrow's base sits over the border, so the two read as one shape.
        if let Some(a) = pl.arrow {
            let s = 5.0;
            let base = match pl.side {
                TipSide::Above => Rect::from_min_max(pos2(r.left() + a - s, r.bottom() - 1.0), pos2(r.left() + a + s, r.bottom())),
                TipSide::Below => Rect::from_min_max(pos2(r.left() + a - s, r.top()), pos2(r.left() + a + s, r.top() + 1.0)),
                TipSide::Right => Rect::from_min_max(pos2(r.left(), r.top() + a - s), pos2(r.left() + 1.0, r.top() + a + s)),
                TipSide::Left => Rect::from_min_max(pos2(r.right() - 1.0, r.top() + a - s), pos2(r.right(), r.top() + a + s)),
            };
            p.rect_filled(base, 0.0, pal.tip_bg);
        }
        let x = r.left() + 12.0;
        let mut y = r.top() + 9.0;
        p.galley(pos2(x, y + (head_h - title_g.size().y) / 2.0), title_g, Color32::PLACEHOLDER);
        if !content.keys.is_empty() {
            let cl = CapLook { fill: Color32::TRANSPARENT, border: pal.tip_line, text: pal.tip_fg };
            paint_caps(p, &content.keys, r.right() - 11.0, y + head_h / 2.0, look, cl);
        }
        y += head_h + 3.0;
        if let Some(d) = desc_g {
            p.galley(pos2(x, y), d, Color32::PLACEHOLDER);
        }
    });
}
