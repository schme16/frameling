//! The clone stamp's options (`src/retouch/Options.tsx`): where it copies from, what lifting the pen does, and its own size, hardness,
//! spacing and flow. The brush is the clone stamp's own, apart from the pixel brush's.
//!
//! Left for later: the pen's dynamics rows and the mirror lines (the stroke does not take mirror drawing yet).

use super::{fmt, ToolOptionsPanel, GAP};
use crate::app::controls::{self, slider, Skin, SliderSpec};
use crate::app::dock::panel::PanelCx;
use egui::Ui;
use fl_dab::retouch::CloneSample;
use fl_dab::spec::{FLOW_RANGE, SIZE_RANGE, SIZE_SLIDER_MAX, SPACING_RANGE};

impl ToolOptionsPanel {
    pub(super) fn clone_stamp(&mut self, ui: &mut Ui, _cx: &mut PanelCx<'_>, s: Skin, pixel: bool) {
        if !pixel {
            controls::tip(ui, s, "The clone stamp copies pixels, so it needs a pixel layer. Pick one in the timeline first.");
            return;
        }
        let (source, c) = {
            let st = self.state.borrow();
            (st.clone_source, st.clone_stamp.clone())
        };
        match source {
            Some((x, y)) => {
                controls::tip(ui, s, &format!("Copying from {}, {}. Alt-click anywhere to choose a new spot.", fmt(x), fmt(y)));
                ui.add_space(4.0);
                if controls::button(ui, s, "clone-forget", "Choose a new source", true, true).clicked() {
                    self.state.borrow_mut().clone_forget = true;
                }
            }
            None => controls::tip(ui, s, "Alt-click (or Ctrl-click) the part of the picture you want to copy, then paint where you want the copy to go. Your first click does the same."),
        }
        ui.add_space(GAP);
        let at = usize::from(c.sample == CloneSample::Visible);
        if let Some(i) = controls::choice(ui, s, "clone-sample", "Copy from", &["This layer", "Everything you see"], at, true) {
            self.state.borrow_mut().set_clone(|c| c.sample = if i == 1 { CloneSample::Visible } else { CloneSample::Layer });
        }
        ui.add_space(4.0);
        controls::tip(ui, s, if at == 0 { "Copies only what is on the layer you paint on, so a clone never brings in the colour layer under your line art." } else { "Copies the picture as it looks, every layer together, and paints the copy onto this layer." });
        ui.add_space(GAP);
        let restart = self.choices.current_choice(crate::app::draw::dab::retouch::ALIGN_CHOICE).as_deref() == Some("restart");
        if let Some(i) = controls::choice(ui, s, "clone-align", "When you lift the pen", &["Carry on", "Start again"], usize::from(restart), true) {
            self.choices.set_choice(crate::app::draw::dab::retouch::ALIGN_CHOICE, Some(if i == 1 { "restart" } else { "aligned" }));
        }
        ui.add_space(4.0);
        controls::tip(ui, s, if restart { "Every stroke begins by copying the spot you chose." } else { "The copy keeps the same gap from your hand, so the next stroke carries on in step with the last." });
        ui.add_space(GAP);
        let r = slider(ui, s, "clone-size", "Size", c.size, &SliderSpec::new(SIZE_RANGE.0, 120.0).curved(SIZE_SLIDER_MAX), &format!("{} pixel{} across", fmt(c.size), if c.size == 1.0 { "" } else { "s" }), true);
        if let Some(v) = r.value {
            self.state.borrow_mut().set_clone(|c| c.size = v.round());
        }
        ui.add_space(GAP);
        let hard = (c.hardness * 100.0).round();
        let words = match hard as u32 {
            0 => "Soft all through".to_string(),
            100 => "Hard edge".to_string(),
            v => format!("{v}%"),
        };
        let r = slider(ui, s, "clone-hardness", "Hardness", hard, &SliderSpec::new(0.0, 100.0), &words, true);
        if let Some(v) = r.value {
            self.state.borrow_mut().set_clone(|c| c.hardness = v / 100.0);
        }
        ui.add_space(GAP);
        let sp = (c.spacing * 100.0).round();
        let words = if sp < 50.0 { format!("{}%: a smooth line", fmt(sp)) } else if sp < 100.0 { format!("{}%: a beaded line", fmt(sp)) } else { format!("{}%", fmt(sp)) };
        let r = slider(ui, s, "clone-spacing", "Spacing", sp, &SliderSpec::new((SPACING_RANGE.0 * 100.0).round(), (SPACING_RANGE.1 * 100.0).round()).curved((SPACING_RANGE.1 * 100.0).round()), &words, true);
        if let Some(v) = r.value {
            self.state.borrow_mut().set_clone(|c| c.spacing = v / 100.0);
        }
        ui.add_space(GAP);
        let flow = (c.flow * 100.0).round();
        let r = slider(ui, s, "clone-flow", "Flow", flow, &SliderSpec::new((FLOW_RANGE.0 * 100.0).round(), 100.0), &format!("{}%", fmt(flow)), true);
        if let Some(v) = r.value {
            self.state.borrow_mut().set_clone(|c| c.flow = v / 100.0);
        }
        ui.add_space(4.0);
        controls::tip(ui, s, "Painting copies the picture from the source onto this layer. Pen pressure and the rest are under Pen, speed and fade. A mouse paints at full strength.");
    }

    /// The blur and sharpen brushes' options (`src/retouch/Options.tsx`): their own size, hardness and spacing, and how strong each is.
    pub(super) fn soften_options(&mut self, ui: &mut Ui, s: Skin, kind: fl_dab::retouch::RetouchKind, pixel: bool) {
        use fl_dab::retouch::{RetouchKind, AMOUNT_RANGE};
        let name = if kind == RetouchKind::Blur { "blur brush" } else { "sharpen brush" };
        if !pixel {
            controls::tip(ui, s, &format!("The {name} works on pixels, so it needs a pixel layer. Pick one in the timeline first."));
            return;
        }
        let c = {
            let st = self.state.borrow();
            if kind == RetouchKind::Blur { st.blur.clone() } else { st.sharpen.clone() }
        };
        let id = |n: &str| format!("{}-{n}", kind.tool());
        let r = slider(ui, s, id("size"), "Size", c.brush.size, &SliderSpec::new(SIZE_RANGE.0, 120.0).curved(SIZE_SLIDER_MAX), &format!("{} pixel{} across", fmt(c.brush.size), if c.brush.size == 1.0 { "" } else { "s" }), true);
        if let Some(v) = r.value {
            self.state.borrow_mut().set_amount(kind, |c| c.brush.size = v.round());
        }
        ui.add_space(GAP);
        let hard = (c.brush.hardness * 100.0).round();
        let words = match hard as u32 {
            0 => "Soft all through".to_string(),
            100 => "Hard edge".to_string(),
            v => format!("{v}%"),
        };
        let r = slider(ui, s, id("hardness"), "Hardness", hard, &SliderSpec::new(0.0, 100.0), &words, true);
        if let Some(v) = r.value {
            self.state.borrow_mut().set_amount(kind, |c| c.brush.hardness = v / 100.0);
        }
        ui.add_space(GAP);
        let amount = (c.amount * 100.0).round();
        let words = if kind == RetouchKind::Blur {
            if amount < 30.0 { format!("{}%: a gentle smear", fmt(amount)) } else if amount < 70.0 { format!("{}%: soft", fmt(amount)) } else { format!("{}%: very soft", fmt(amount)) }
        } else if amount < 30.0 {
            format!("{}%: a little crisper", fmt(amount))
        } else if amount < 70.0 {
            format!("{}%: crisp", fmt(amount))
        } else {
            format!("{}%: very crisp", fmt(amount))
        };
        let r = slider(ui, s, id("amount"), "Amount", amount, &SliderSpec::new((AMOUNT_RANGE.0 * 100.0).round(), 100.0), &words, true);
        if let Some(v) = r.value {
            self.state.borrow_mut().set_amount(kind, |c| c.amount = v / 100.0);
        }
        controls::tip(ui, s, if kind == RetouchKind::Blur { "How far each pixel is spread into its neighbours. Go over a spot again to soften it more." } else { "How hard edges are pushed apart. Too much makes harsh halos, so go over a spot again instead." });
        ui.add_space(GAP);
        let sp = (c.brush.spacing * 100.0).round();
        let words = if sp < 50.0 { format!("{}%: a smooth line", fmt(sp)) } else if sp < 100.0 { format!("{}%: a beaded line", fmt(sp)) } else { format!("{}%", fmt(sp)) };
        let r = slider(ui, s, id("spacing"), "Spacing", sp, &SliderSpec::new((SPACING_RANGE.0 * 100.0).round(), (SPACING_RANGE.1 * 100.0).round()).curved((SPACING_RANGE.1 * 100.0).round()), &words, true);
        if let Some(v) = r.value {
            self.state.borrow_mut().set_amount(kind, |c| c.brush.spacing = v / 100.0);
        }
        ui.add_space(GAP);
        let flow = (c.brush.flow * 100.0).round();
        let r = slider(ui, s, id("flow"), "Flow", flow, &SliderSpec::new((FLOW_RANGE.0 * 100.0).round(), 100.0), &format!("{}%", fmt(flow)), true);
        if let Some(v) = r.value {
            self.state.borrow_mut().set_amount(kind, |c| c.brush.flow = v / 100.0);
        }
        ui.add_space(4.0);
        controls::tip(ui, s, if kind == RetouchKind::Blur { "Paint over an edge to soften it. A selection keeps the blur inside it. Pen pressure sets how strong each dab is; a mouse paints at full strength." } else { "Paint over a soft edge to crisp it up. A selection keeps it inside. Pen pressure sets how strong each dab is; a mouse paints at full strength." });
    }

    /// The Slice tool's options (`SliceOptions.tsx`): what dragging does, the switch for drawing slices over the picture, and the list.
    pub(super) fn slice_options(&mut self, ui: &mut Ui, cx: &mut PanelCx<'_>, s: Skin, pixel: bool) {
        if !pixel {
            controls::tip(ui, s, "Slices go on a pixel layer. Pick one in the timeline first.");
            return;
        }
        controls::tip(ui, s, "Drag on the layer to cut out a slice. Drag a slice to move it, its edges to resize it. Delete removes the picked one.");
        ui.add_space(GAP);
        let show = self.state.borrow().pixel.show_slices;
        if controls::toggle(ui, s, "slice-show", "Show slices on the canvas", show, true) {
            self.state.borrow_mut().set_pixel(|p| p.show_slices = !show);
        }
        ui.add_space(GAP);
        if controls::button(ui, s, "slice-open-list", "Open the Slices list", true, true).clicked() {
            cx.shell.request("view.panel.slices");
        }
    }
}
