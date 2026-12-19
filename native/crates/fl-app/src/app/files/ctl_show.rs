//! Drawing what the file side is asking (the question, the sheets, the lists) and doing what the person answers.

use super::*;

impl Files {
    /// Draws whatever is asking something, and does what the person answers. Returns what the window has to do.
    pub fn show(&mut self, ctx: &egui::Context, shell: &mut Shell) -> Vec<HostAction> {
        let mut acts = Vec::new();
        if self.ask.is_none() {
            self.ask = self.shared.ask.borrow_mut().take();
        }
        let pal = shell.palette().clone();
        let look = shell.look();
        let now = now_ms();
        let tz = self.tz.clone();
        // Quill: his words show whenever he is on; he is drawn on one screen at a time, the start screen first, then a question,
        // then an empty list (`claims.ts`).
        self.quill.ensure(ctx);
        let on = shell.prefs.show_quill;
        let sheet_open = matches!(self.modal, Modal::Sheet(_));
        let unsaved_open = self.unsaved.is_some();
        let ask_open = self.ask.is_some();
        // The top of the pile first, so it takes the keys.
        if let Some(q) = self.unsaved.take() {
            let mut cx = Cx { pal: &pal, look, icons: shell.icons_mut() };
            match dialogs::unsaved(ctx, &mut cx, &q, Qx { on, here: on && !sheet_open, q: &self.quill }) {
                Some(choice) => {
                    if let Some(after) = q.after {
                        self.answered(choice, after, shell, &mut acts);
                    }
                }
                None => self.unsaved = Some(q),
            }
        }
        if let Some(mut q) = self.quit_sheet.take() {
            let mut cx = Cx { pal: &pal, look, icons: shell.icons_mut() };
            match dialogs::quit_sheet(ctx, &mut cx, &mut q) {
                None => self.quit_sheet = Some(q),
                Some(dialogs::QuitAnswer::Cancel) => {}
                Some(dialogs::QuitAnswer::Go(list)) => {
                    self.quit_run = Some(list);
                    ctx.request_repaint();
                }
            }
        }
        self.tabs_list_show(ctx, shell);
        if let Some(mut a) = self.ask.take() {
            let mut cx = Cx { pal: &pal, look, icons: shell.icons_mut() };
            match dialogs::ask_choice(ctx, &mut cx, &mut a, Qx { on, here: on && !sheet_open && !unsaved_open, q: &self.quill }, self.choices.current_choice(crate::app::ask::sheet::BACKDROP_CHOICE).as_deref()) {
                dialogs::AskOut::Open => self.ask = Some(a),
                dialogs::AskOut::Closed => a.reply(None),
                dialogs::AskOut::Answered(ans) => a.reply(Some(ans)),
            }
        }
        if let Some(q) = self.remove_template.take() {
            let mut cx = Cx { pal: &pal, look, icons: shell.icons_mut() };
            match dialogs::remove_template(ctx, &mut cx, &q) {
                None => self.remove_template = Some(q),
                Some(false) => {}
                Some(true) => {
                    if let Ok(bytes) = std::fs::read(&q.path) {
                        let _ = std::fs::remove_file(&q.path);
                        crate::app::files::yours::bump();
                        let (name, path) = (q.name.clone(), q.path.clone());
                        let undo = Action::new("Undo", move || {
                            let _ = crate::app::files::disk::write_atomic(&path, &bytes);
                            crate::app::files::yours::bump();
                        });
                        shell.asks.toast(&format!("Removed \"{name}\" from your templates."), ToastOpts { action: Some(undo), ..Default::default() });
                    }
                }
            }
        }
        let blocked = self.unsaved.is_some() || self.quit_sheet.is_some() || self.ask.is_some() || self.remove_template.is_some();
        self.modal_closed = false;
        let mut modal = std::mem::replace(&mut self.modal, Modal::None);
        match &mut modal {
            Modal::None => {}
            Modal::Sheet(sheet) => {
                sheet.units = shell.prefs.units.clone();
                sheet.fonts = shell.registry.get_command("font.new").is_some();
                let mut cx = Cx { pal: &pal, look, icons: shell.icons_mut() };
                let found = self.found.as_ref();
                match sheet::show(ctx, &mut cx, sheet, found, &tz, now, Qx { on, here: on, q: &self.quill }) {
                    SheetOut::Open => {}
                    SheetOut::Close => modal = Modal::None,
                    SheetOut::Make { doc, blobs, label } => self.guard(After::Make { doc, blobs, label }, shell, &mut acts),
                    SheetOut::OpenFile(p) => {
                        modal = Modal::None;
                        acts.push(HostAction::Open(PathBuf::from(p)));
                    }
                    SheetOut::OpenDialog => {
                        modal = Modal::None;
                        acts.push(HostAction::OpenDialog);
                    }
                    SheetOut::Restore => {
                        modal = Modal::None;
                        self.restore_found(&mut acts);
                    }
                    SheetOut::NotNow => self.dismiss_found(),
                    SheetOut::PixelChooser => modal = Modal::Pixel(Box::new(PixelChooser::new())),
                    SheetOut::FontChooser => modal = Modal::Font(Box::new(FontChooser::new())),
                    SheetOut::Say { msg, warn } => {
                        shell.asks.toast(&msg, ToastOpts { kind: Some(if warn { AskKind::Warn } else { AskKind::Success }), ..Default::default() });
                    }
                    SheetOut::AskRemove { name, path } => self.remove_template = Some(dialogs::RemoveTemplate { name, path }),
                    SheetOut::Removed { fav, at } => {
                        let msg = format!("Removed {} from your favourites.", fav.name);
                        let undo = Action::new("Undo", move || favourites::save(&favourites::restore(&favourites::load(), &fav, at)));
                        shell.asks.toast(&msg, ToastOpts { action: Some(undo), ..Default::default() });
                    }
                    SheetOut::ShowWelcome(v) => {
                        shell.prefs.show_welcome = v;
                        shell.prefs_changed();
                    }
                }
            }
            Modal::Pixel(c) => {
                let mut cx = Cx { pal: &pal, look, icons: shell.icons_mut() };
                match pixel_chooser::show(ctx, &mut cx, c, Qx { on, here: on && !unsaved_open && !ask_open, q: &self.quill }) {
                    PixelOut::Open => {}
                    PixelOut::Close => modal = Modal::None,
                    PixelOut::Back => modal = Modal::Sheet(Box::new(Sheet::new(SheetMode::New, false, &self.recent_for_cards()))),
                    PixelOut::Start { doc, blobs, label } => self.guard(After::Make { doc, blobs, label }, shell, &mut acts),
                }
            }
            Modal::Font(c) => {
                let mut cx = Cx { pal: &pal, look, icons: shell.icons_mut() };
                match font_chooser::show(ctx, &mut cx, c) {
                    PixelOut::Open => {}
                    PixelOut::Close => modal = Modal::None,
                    PixelOut::Back => modal = Modal::Sheet(Box::new(Sheet::new(SheetMode::New, false, &self.recent_for_cards()))),
                    PixelOut::Start { doc, blobs, label } => self.guard(After::Make { doc, blobs, label }, shell, &mut acts),
                }
            }
            Modal::Recent(l) => {
                let mut cx = Cx { pal: &pal, look, icons: shell.icons_mut() };
                match dialogs::recent(ctx, &mut cx, l, &tz, now, Qx { on, here: on && !unsaved_open && !ask_open, q: &self.quill }) {
                    dialogs::RecentOut::Open => {}
                    dialogs::RecentOut::Close => modal = Modal::None,
                    dialogs::RecentOut::OpenFile(p) => {
                        modal = Modal::None;
                        acts.push(HostAction::Open(PathBuf::from(p)));
                    }
                    dialogs::RecentOut::Remove(p) => {
                        self.recent.remove(&p);
                        l.rows.retain(|r| r.path != p);
                    }
                    dialogs::RecentOut::Clear => {
                        self.recent.clear();
                        l.rows.clear();
                    }
                }
            }
            Modal::Recover(l) => {
                let mut cx = Cx { pal: &pal, look, icons: shell.icons_mut() };
                match dialogs::recover(ctx, &mut cx, l, &tz, now, Qx { on, here: on && !unsaved_open && !ask_open, q: &self.quill }) {
                    dialogs::RecoverOut::Open => {}
                    dialogs::RecoverOut::Close => modal = Modal::None,
                    dialogs::RecoverOut::Delete(i) => {
                        let row = l.rows[i].clone();
                        self.remove_kept(&row);
                        l.remove(i);
                    }
                    dialogs::RecoverOut::OpenRow(i) => {
                        let row = l.rows[i].clone();
                        match self.open_kept(&row) {
                            Ok(loaded) => self.guard(After::Load { path: None, loaded, dirty: true, recent: false, hint: Some("Your work is back. It is still unsaved.".into()) }, shell, &mut acts),
                            Err(m) => shell.say(m),
                        }
                    }
                }
            }
        }
        // A drawing that was put in (a card, a file, a recovery) puts the window away.
        if std::mem::take(&mut self.modal_closed) {
            modal = Modal::None;
        }
        self.modal = modal;
        let _ = blocked;
        acts
    }
}
