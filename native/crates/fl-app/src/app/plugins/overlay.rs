//! A plugin's guide on the canvas (`drawDrawList` in `src/plugins/drawlist.ts`): the lines, boxes, ellipses, paths and text it sent, drawn over the
//! page in page coordinates. Never part of the drawing, never in a file.

use egui::{pos2, Color32, Painter, Pos2, Shape, Stroke};
use serde_json::Value;

use crate::app::canvas::CanvasView;

fn colour(s: Option<&str>, a: f64) -> Option<Color32> {
    let s = s?;
    let b = s.trim_start_matches('#');
    let n = |i: usize| u8::from_str_radix(b.get(i..i + 2)?, 16).ok();
    let (r, g, bl) = (n(0)?, n(2)?, n(4)?);
    let alpha = n(6).unwrap_or(255) as f64 * a;
    Some(Color32::from_rgba_unmultiplied(r, g, bl, alpha.round().clamp(0.0, 255.0) as u8))
}

fn f(v: &Value, k: &str) -> f64 {
    v.get(k).and_then(Value::as_f64).unwrap_or(0.0)
}

/// Draws a cleaned draw list. `to_win` turns page coordinates into window ones; `zoom` keeps `screen` widths the same size on screen.
pub fn draw(p: &Painter, list: &[Value], zoom: f64, to_win: &dyn Fn(f64, f64) -> Pos2, hot: Option<&str>) {
    let z = if zoom > 0.0 { zoom } else { 1.0 };
    for item in list {
        let alpha = item.get("opacity").and_then(Value::as_f64).unwrap_or(1.0);
        let unit = if item.get("screen") == Some(&Value::Bool(true)) { 1.0 / z } else { 1.0 };
        let kind = item["type"].as_str().unwrap_or("");
        if kind == "handle" {
            let is_hot = hot.is_some() && item.get("id").and_then(Value::as_str) == hot;
            let r = (item.get("size").and_then(Value::as_f64).unwrap_or(10.0) / 2.0) as f32 * if is_hot { 1.25 } else { 1.0 };
            let c = to_win(f(item, "x"), f(item, "y"));
            let fill = colour(item["fill"].as_str(), alpha).unwrap_or(Color32::WHITE);
            let line = colour(item["stroke"].as_str(), alpha).unwrap_or(Color32::from_rgb(0x1a, 0x73, 0xe8));
            match item["shape"].as_str() {
                Some("circle") => {
                    p.circle(c, r, fill, Stroke::new(2.0, line));
                }
                Some("diamond") => {
                    let k = r * 1.2;
                    p.add(Shape::convex_polygon(vec![pos2(c.x, c.y - k), pos2(c.x + k, c.y), pos2(c.x, c.y + k), pos2(c.x - k, c.y)], fill, Stroke::new(2.0, line)));
                }
                _ => {
                    p.rect(egui::Rect::from_center_size(c, egui::vec2(r * 2.0, r * 2.0)), 0.0, fill, Stroke::new(2.0, line), egui::StrokeKind::Middle);
                }
            }
            continue;
        }
        let width = (item.get("width").and_then(Value::as_f64).unwrap_or(1.0) * unit * z).max(0.5) as f32;
        let fill = colour(item["fill"].as_str(), alpha);
        let line = colour(item["stroke"].as_str(), alpha);
        if kind == "text" {
            let size = (item.get("size").and_then(Value::as_f64).unwrap_or(12.0) * unit * z) as f32;
            let anchor = match item["align"].as_str() {
                Some("center") => egui::Align2::CENTER_BOTTOM,
                Some("right") => egui::Align2::RIGHT_BOTTOM,
                _ => egui::Align2::LEFT_BOTTOM,
            };
            let col = fill.or(line).unwrap_or(Color32::BLACK);
            p.text(to_win(f(item, "x"), f(item, "y")), anchor, item["text"].as_str().unwrap_or(""), egui::FontId::proportional(size), col);
            continue;
        }
        let open = kind == "line" || kind == "polyline";
        let stroke = if line.is_some() || open || fill.is_none() { Stroke::new(width, line.unwrap_or(Color32::from_rgba_unmultiplied(0, 0, 0, (alpha * 255.0) as u8))) } else { Stroke::NONE };
        let fill_col = if open { None } else { fill };
        let pts = |l: &[(f64, f64)]| -> Vec<Pos2> { l.iter().map(|(x, y)| to_win(*x, *y)).collect() };
        match kind {
            "line" => {
                p.line_segment([to_win(f(item, "x1"), f(item, "y1")), to_win(f(item, "x2"), f(item, "y2"))], stroke);
            }
            "rect" => {
                let (x, y, w, h) = (f(item, "x"), f(item, "y"), f(item, "w"), f(item, "h"));
                let r = egui::Rect::from_two_pos(to_win(x, y), to_win(x + w, y + h));
                let radius = (f(item, "r") * z) as f32;
                if let Some(fc) = fill_col {
                    p.rect_filled(r, radius, fc);
                }
                if stroke.width > 0.0 && stroke.color != Color32::TRANSPARENT {
                    p.rect_stroke(r, radius, stroke, egui::StrokeKind::Middle);
                }
            }
            "ellipse" => {
                let (cx, cy, rx, ry) = (f(item, "cx"), f(item, "cy"), f(item, "rx"), f(item, "ry"));
                let n = 64;
                let l: Vec<(f64, f64)> = (0..n).map(|i| {
                    let a = i as f64 / n as f64 * std::f64::consts::TAU;
                    (cx + rx * a.cos(), cy + ry * a.sin())
                }).collect();
                let v = pts(&l);
                p.add(Shape::Path(egui::epaint::PathShape { points: v, closed: true, fill: fill_col.unwrap_or(Color32::TRANSPARENT), stroke: stroke.into() }));
            }
            "polygon" | "polyline" => {
                let l: Vec<(f64, f64)> = item["points"].as_array().map(|a| a.iter().map(|q| (q[0].as_f64().unwrap_or(0.0), q[1].as_f64().unwrap_or(0.0))).collect()).unwrap_or_default();
                p.add(Shape::Path(egui::epaint::PathShape { points: pts(&l), closed: kind == "polygon", fill: fill_col.unwrap_or(Color32::TRANSPARENT), stroke: stroke.into() }));
            }
            "path" => {
                let mut cur: Vec<Pos2> = Vec::new();
                let mut at = (0.0, 0.0);
                let flush = |cur: &mut Vec<Pos2>, closed: bool| {
                    if cur.len() > 1 {
                        p.add(Shape::Path(egui::epaint::PathShape { points: std::mem::take(cur), closed, fill: if closed { fill_col.unwrap_or(Color32::TRANSPARENT) } else { Color32::TRANSPARENT }, stroke: stroke.into() }));
                    }
                    cur.clear();
                };
                for c in item["d"].as_array().into_iter().flatten() {
                    let a = c.as_array().cloned().unwrap_or_default();
                    let nth = |i: usize| a.get(i).and_then(Value::as_f64).unwrap_or(0.0);
                    match a.first().and_then(Value::as_str).unwrap_or("") {
                        "M" => {
                            flush(&mut cur, false);
                            at = (nth(1), nth(2));
                            cur.push(to_win(at.0, at.1));
                        }
                        "L" => {
                            at = (nth(1), nth(2));
                            cur.push(to_win(at.0, at.1));
                        }
                        "Q" => {
                            let (c1, e) = ((nth(1), nth(2)), (nth(3), nth(4)));
                            for k in 1..=12 {
                                let t = k as f64 / 12.0;
                                let u = 1.0 - t;
                                cur.push(to_win(u * u * at.0 + 2.0 * u * t * c1.0 + t * t * e.0, u * u * at.1 + 2.0 * u * t * c1.1 + t * t * e.1));
                            }
                            at = e;
                        }
                        "C" => {
                            let (c1, c2, e) = ((nth(1), nth(2)), (nth(3), nth(4)), (nth(5), nth(6)));
                            for k in 1..=16 {
                                let t = k as f64 / 16.0;
                                let u = 1.0 - t;
                                let b = |a0: f64, a1: f64, a2: f64, a3: f64| u * u * u * a0 + 3.0 * u * u * t * a1 + 3.0 * u * t * t * a2 + t * t * t * a3;
                                cur.push(to_win(b(at.0, c1.0, c2.0, e.0), b(at.1, c1.1, c2.1, e.1)));
                            }
                            at = e;
                        }
                        _ => flush(&mut cur, true),
                    }
                }
                flush(&mut cur, false);
            }
            _ => {}
        }
    }
}

/// Draws every plugin's guide over the canvas `rect`. A tool's own picture shows only while that tool is picked (`current` is the tool), with the
/// handle the pointer is over (or dragging) a little bigger.
pub fn paint_all(p: &Painter, canvas: &CanvasView, rect: egui::Rect, overlays: &std::collections::HashMap<String, std::collections::HashMap<String, Vec<Value>>>, current: &str, hot: Option<&str>) {
    let zoom = canvas.zoom();
    let to_win = |x: f64, y: f64| canvas.art_to_window((x, y), rect);
    for (pid, per) in overlays {
        for (target, list) in per {
            if target == "canvas" {
                draw(p, list, zoom, &to_win, None);
            } else if let Some(tool) = target.strip_prefix("tool:") {
                if super::tools::tool_id(pid, tool) == current {
                    draw(p, list, zoom, &to_win, hot);
                }
            }
        }
    }
}
