//! `--pen-debug`: the raw samples and the processed ones drawn over the canvas, with the numbers beside them, for checking a pen
//! by eye. Raw samples are small dots where the pen said it was (their colour is the pressure, from blue light to red hard);
//! processed samples are rings where the brush would go after the pressure curve and the stabiliser, sized by the pressure the tool
//! is told. Draw a slow circle and a fast scribble: the dots should be as many as the pen sent (no gaps on a fast stroke), and
//! with the stabiliser on the rings should trail behind and smooth out.

use super::meter::Meter;
use super::sample::{RawPen, Source, Status, bits};
use fl_pen::stream::Out;
use std::collections::VecDeque;

/// How long a dot stays, in seconds.
const TRAIL_SECS: f64 = 4.0;
const TRAIL_MAX: usize = 4000;
/// The rings and their line: a magenta that shows on the white page and on the dark one.
const RING: egui::Color32 = egui::Color32::from_rgb(230, 40, 170);

#[derive(Default)]
pub struct Trail {
    /// Window points, pressure, and when (our clock).
    raw: VecDeque<([f32; 2], f32, f64)>,
    /// Document pixels, pressure the tool is told, and when.
    processed: VecDeque<([f64; 2], f64, f64)>,
    /// The last sample, for the readout.
    last: Option<RawPen>,
    /// What the tool was last told, for the readout.
    told: Option<(f64, Option<f64>, Option<f64>, Option<f64>)>,
}

impl Trail {
    pub fn update(&mut self, raw: &[RawPen], outs: &[Out], now: f64) {
        for s in raw {
            if let Some(p) = s.pos {
                if self.raw.len() >= TRAIL_MAX {
                    self.raw.pop_front();
                }
                self.raw.push_back((p, s.pressure, now));
            }
            self.last = Some(*s);
        }
        for o in outs {
            let p = match o {
                Out::Down { ptr, .. } | Out::Move { ptr, .. } | Out::Up { ptr, .. } => ptr,
                Out::Hover { ptr, .. } => ptr,
                _ => continue,
            };
            self.told = Some((p.pressure, p.tilt_x, p.tilt_y, p.twist));
            if matches!(o, Out::Hover { .. }) {
                continue;
            }
            if self.processed.len() >= TRAIL_MAX {
                self.processed.pop_front();
            }
            self.processed.push_back(([p.x, p.y], p.pressure, now));
        }
        while self.raw.front().is_some_and(|d| now - d.2 > TRAIL_SECS) {
            self.raw.pop_front();
        }
        while self.processed.front().is_some_and(|d| now - d.2 > TRAIL_SECS) {
            self.processed.pop_front();
        }
    }

    /// Draws the trail and the readout. `to_window` turns a document point into a window point.
    pub fn paint(&self, painter: &egui::Painter, rect: egui::Rect, now: f64, status: &Status, meter: &Meter, to_window: &dyn Fn([f64; 2]) -> egui::Pos2) {
        for (p, pressure, t) in &self.raw {
            let fade = (1.0 - ((now - t) / TRAIL_SECS) as f32).clamp(0.1, 1.0);
            let c = pressure_colour(*pressure);
            painter.circle_filled(egui::pos2(p[0], p[1]), 2.0, c.gamma_multiply(fade));
        }
        let mut prev: Option<egui::Pos2> = None;
        for (p, pressure, t) in &self.processed {
            let at = to_window(*p);
            let fade = (1.0 - ((now - t) / TRAIL_SECS) as f32).clamp(0.1, 1.0);
            let stroke = egui::Stroke::new(1.5, RING.gamma_multiply(fade));
            painter.circle_stroke(at, 3.0 + 7.0 * *pressure as f32, stroke);
            if let Some(q) = prev {
                painter.line_segment([q, at], egui::Stroke::new(1.0, RING.gamma_multiply(fade * 0.6)));
            }
            prev = Some(at);
        }
        let ms = |v: f64| format!("{:.2}", v * 1e3);
        let (l, q, t, d) = (meter.listener(), meter.queue(), meter.total(), meter.device_lag());
        let (typ, most) = meter.per_frame();
        let mut lines = vec![
            format!("Pen debug    dots: what the pen sent    rings: what the brush is told"),
            format!("via {}   device {}   {} levels{}", status.via.unwrap_or("nothing"), status.device.as_deref().unwrap_or("none"), status.levels, status.problem.as_ref().map(|p| format!("   ({p})")).unwrap_or_default()),
            format!("{:.0} samples/s (last stroke {:.0})   {typ} a frame (most {most})   {} in all   {} of {} frames over 20 ms", meter.per_second(now), meter.last_rate(), meter.samples, meter.slow_frames, meter.frames),
            format!("ms median / p95   listener {} / {}   queue {} / {}   total {} / {}   device lag {} / {}", ms(l.median), ms(l.p95), ms(q.median), ms(q.p95), ms(t.median), ms(t.p95), ms(d.median), ms(d.p95)),
        ];
        if let Some(s) = self.last {
            let tilt = s.tilt.map(|t| format!("{:.0}, {:.0} deg", t[0], t[1])).unwrap_or_else(|| "none".into());
            let twist = s.twist.map(|t| format!("{t:.0} deg")).unwrap_or_else(|| "none".into());
            let mut held = Vec::new();
            for (bit, name) in [(bits::TIP, "tip"), (bits::BARREL1, "barrel 1"), (bits::BARREL2, "barrel 2"), (bits::BARREL3, "barrel 3"), (bits::BARREL4, "barrel 4"), (bits::ERASER, "eraser")] {
                if s.buttons & bit != 0 {
                    held.push(name);
                }
            }
            lines.push(format!("{}   raw pressure {:.3}   tilt {tilt}   twist {twist}   down: {}{}", s.source.name(), s.pressure, if held.is_empty() { "nothing".to_string() } else { held.join(", ") }, if s.eraser { "   (eraser end)" } else { "" }));
        }
        if let Some((p, tx, ty, tw)) = self.told {
            let f = |v: Option<f64>| v.map(|v| format!("{v:.0}")).unwrap_or_else(|| "-".into());
            lines.push(format!("the tool is told   pressure {p:.3}   tilt {}, {}   twist {}", f(tx), f(ty), f(tw)));
        }
        let font = egui::FontId::monospace(12.0);
        let galley_h = lines.len() as f32 * 15.0 + 10.0;
        let top = rect.left_top() + egui::vec2(8.0, 8.0);
        painter.rect_filled(egui::Rect::from_min_size(top, egui::vec2(760.0f32.min(rect.width() - 16.0), galley_h)), 4.0, egui::Color32::from_black_alpha(190));
        for (i, line) in lines.iter().enumerate() {
            painter.text(top + egui::vec2(8.0, 6.0 + i as f32 * 15.0), egui::Align2::LEFT_TOP, line, font.clone(), egui::Color32::from_gray(235));
        }
        let _ = Source::X11;
    }
}

/// Blue light for a touch, through green and yellow, to red for a hard press.
pub fn pressure_colour(p: f32) -> egui::Color32 {
    let p = p.clamp(0.0, 1.0);
    let (r, g, b) = if p < 0.5 {
        let k = p * 2.0;
        (80.0 + 120.0 * k, 170.0 + 70.0 * k, 255.0 - 175.0 * k)
    } else {
        let k = (p - 0.5) * 2.0;
        (200.0 + 55.0 * k, 240.0 - 170.0 * k, 80.0 - 40.0 * k)
    };
    egui::Color32::from_rgb(r as u8, g as u8, b as u8)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_colour_runs_from_blue_to_red() {
        let (a, b, c) = (pressure_colour(0.0), pressure_colour(0.5), pressure_colour(1.0));
        assert!(a.b() > a.r() && c.r() > c.b() && b.g() > a.g());
        assert_eq!(pressure_colour(-3.0), a);
        assert_eq!(pressure_colour(9.0), c);
    }

    #[test]
    fn old_dots_go_and_the_newest_stay() {
        let mut t = Trail::default();
        let s = |x: f32| RawPen { pos: Some([x, 0.0]), ..Default::default() };
        t.update(&[s(1.0), s(2.0)], &[], 0.0);
        t.update(&[s(3.0)], &[], TRAIL_SECS + 1.0);
        assert_eq!(t.raw.len(), 1);
        assert_eq!(t.raw[0].0, [3.0, 0.0]);
    }
}
