//! Preferences > Streaming (`src/features/StreamingPage.tsx` and the rows of each streaming part): one switch for the lot, the audience
//! switch and its interrupt switch, each tool on its own, the actions door and the stream overlay (address, key, test), Twitch (the sign-in
//! code, what to hear about, the links), dares and pen modifiers one by one, and your usual answers. Then the sharing settings: Stream-safe
//! mode and Going live with OBS (its address, password and status, in `obs_box`).

use super::saved::STREAM_FEATURES;
use crate::app::shell::prefs::Prefs;
use super::twitch::{Cmd, RewardsAnswer};
use super::{Stream, now};
use crate::app::prefs::behaviour;
use crate::app::prefs::index::tables;
use crate::app::prefs::page::PageCx;
use crate::app::prefs::widgets::{Btn, Change, Control, Opt};
use fl_doc::choices::{ChoiceDef, Choices};
use fl_stream::dares;
use fl_stream::obs;
use fl_stream::penmods;
use fl_stream::twitch::{self, AppKind, Kind, KINDS, Listening, Problem, SignState, Rule};
use std::rc::Rc;

fn switch(on: bool) -> Option<Control> {
    Some(Control::Switch { on })
}


/// The page. True when it changed a preference (Stream-safe, or going live with OBS), so the shell saves them.
pub fn show(pc: &mut PageCx, s: &Rc<Stream>, defs: &[Rc<ChoiceDef>], choices: &Choices, prefs: &mut Prefs) -> bool {
    let mut changed = false;
    show_page(pc, s, defs, choices, prefs, &mut changed);
    changed
}

fn show_page(pc: &mut PageCx, s: &Rc<Stream>, defs: &[Rc<ChoiceDef>], choices: &Choices, prefs: &mut Prefs, changed: &mut bool) {
    // For pictures of one box on its own (`FRAMELING_STREAM_DEMO=only:overlay`, `only:door` or `only:twitch`).
    if let Ok(d) = std::env::var("FRAMELING_STREAM_DEMO") {
        let audience_on = s.audience_on();
        match d.split(',').find_map(|x| x.strip_prefix("only:")) {
            Some("overlay") => return overlay_box(pc, s, audience_on),
            Some("door") => return door_box(pc, s, audience_on),
            Some("twitch") => return twitch_box(pc, s),
            _ => {}
        }
    }
    let was_words = pc.show_words;
    let count = STREAM_FEATURES.iter().filter(|f| s.feature_on(f)).count();
    let on = count > 0;
    let audience_on = s.audience_on();
    // The one switch for the lot sits opposite the page's title, as today's `PrefTitle` has it, with what it means under the words.
    if let Some(v) = pc.title_switch("streaming.tools", "Streaming", "Streaming tools", false, on, true) {
        s.set_streaming(v);
    }
    pc.intro("Everything for streaming and sharing your screen. The switch is for the streaming tools: chat dares, votes, a prompt jar, Twitch, a stream overlay and more. Off, they go out of the menus, lists and help. Nothing is lost, and they come back with this switch. The sharing settings stay for anybody.");
    pc.show_words = true;
    pc.status(if !on { "The streaming tools are tucked away. Switch it on to bring them all back, or pick single ones under Choose one by one." } else if audience_on { "Audience features are on." } else { "Audience features are off, so none of these does anything yet. They only work once you switch on audience features, below." });
    if on {
        if let Some(Change::Button(i)) = pc.row("streaming.start", "Getting your viewers taking part", Some("Twitch events need only a connection. Votes, guesses and typed prompts need a chat bot as well. Read the whole route on one page."), Some(Control::Buttons(vec![Btn::new("Show me how").small().icon("help"), Btn::new("Walk me through it").small()])), None) {
            if i == 1 {
                s.hub.run_command("audience.walk");
            } else {
                s.hub.asks.request(crate::app::ask::Request::Help { topic: "viewers-take-part".into(), anchor: None });
            }
        }
    }
    pc.show_words = was_words;
    // The nine tools and their settings are folded under "Choose one by one", open while audience features are on.
    let open = s.st.borrow().ui.more_open.unwrap_or(audience_on);
    if let Some(Change::Button(_)) = pc.row("streaming.more", &format!("Choose one by one ({count} of {} on)", STREAM_FEATURES.len()), Some("The nine streaming tools and their settings, each on its own."), Some(Control::Buttons(vec![Btn::new(if open { "Hide them" } else { "Show them" }).small()])), None) {
        s.st.borrow_mut().ui.more_open = Some(!open);
    }
    if !open {
        return rest(pc, s, defs, choices, false, prefs, changed);
    }
    if on {
        // Audience features.
        // A group of its own: the title with its switch, what it is, and what on or off means now (today's `AudiencePrefsRow`).
        if let Some(v) = pc.title_switch("streaming.audience", "Audience features", "Audience features", true, audience_on, true) {
            s.set_audience_on(v);
        }
        pc.intro("Let viewers and stream tools join in, in small safe ways. Off until you switch it on, and a yellow Audience participation: on pill shows while it is on, and pressing it turns it off.");
        pc.status(if audience_on { "On. Viewers and stream tools can join in, in the small safe ways below." } else { "Off. Nothing from your viewers or stream tools reaches Frameling, and the tools below wait until you switch this on." });
        let drawing = s.st.borrow().gate.drawing_allowed();
        if let Some(Change::Switch(v)) = pc.row("streaming.drawing", "Let the audience interrupt your drawing", Some("Lets dares and pen tricks from your audience change your drawing, each as one step that Undo takes back. Off until you switch it on. While it is off, anything that would touch your drawing is turned away."), switch(drawing), None) {
            s.set_drawing_allowed(v);
        }
    }
    for f in tables().features.iter().filter(|f| f.streaming) {
        if let Some(Change::Switch(v)) = pc.row(&format!("feature.{}", f.id), &f.name, Some(&f.about), switch(s.feature_on(&f.id)), None) {
            s.set_feature(&f.id, v);
        }
    }
    if !on {
        return rest(pc, s, defs, choices, true, prefs, changed);
    }
    // The actions door.
    if s.feature_on("stream-door") {
        pc.spaced(|pc| door_box(pc, s, audience_on));
    }
    // The stream overlay.
    if s.feature_on("stream-overlay") {
        pc.spaced(|pc| overlay_box(pc, s, audience_on));
    }
    // Twitch.
    if s.feature_on("stream-twitch") {
        pc.spaced(|pc| twitch_box(pc, s));
    }
    // Dares and pen modifiers.
    if s.feature_on("stream-dares") {
        pc.group("What the audience can dare");
        for d in dares::all_dares() {
            let enabled = !s.st.borrow().core.dares_off.contains(d.id);
            let hint = if d.family == dares::Family::Drawing { format!("{} Needs you to allow interruptions.", d.about) } else { d.about.to_string() };
            if let Some(Change::Switch(v)) = pc.row(&format!("dare.{}", d.id), d.label, Some(&hint), switch(enabled), None) {
                s.set_dare(d.id, v);
            }
        }
    }
    if s.feature_on("stream-penmods") {
        pc.group("What the audience can do to your pen");
        for m in penmods::pen_mods() {
            let enabled = !s.st.borrow().core.penmods_off.contains(m.id);
            if let Some(Change::Switch(v)) = pc.row(&format!("penmod.{}", m.id), m.label, Some(m.about), switch(enabled), None) {
                s.set_penmod(m.id, v);
            }
        }
    }
    rest(pc, s, defs, choices, true, prefs, changed);
}

/// Your usual answers, then the sharing settings: Stream-safe mode and going live with OBS (they stay here even with the streaming
/// tools tucked away, because they are for anybody who shares a screen).
fn rest(pc: &mut PageCx, s: &Rc<Stream>, defs: &[Rc<ChoiceDef>], choices: &Choices, with_answers: bool, prefs: &mut Prefs, changed: &mut bool) {
    let list: Vec<&ChoiceDef> = defs.iter().map(|d| d.as_ref()).filter(|c| behaviour::on_streaming(c)).collect();
    let (mine, others): (Vec<&ChoiceDef>, Vec<&ChoiceDef>) = list.into_iter().partition(|c| c.category == "Streaming");
    if with_answers {
        pc.group("Your usual answers");
        if let Some((id, v)) = behaviour::rows(pc, &mine, choices, false) {
            choices.set_choice(&id, v.as_deref());
        }
    }
    pc.group("Sharing your screen");
    pc.intro("For anybody who shares a screen or goes live, with the streaming tools tucked away or not.");
    for r in tables().setting_rows.iter().filter(|r| r.page == crate::app::prefs::pages::Page::Streaming && r.kind == crate::app::prefs::index::Kind::Setting && matches!(r.label.as_str(), "Stream-safe mode" | "Going live with OBS")) {
        if r.label == "Stream-safe mode" {
            if let Some(Change::Switch(v)) = pc.row(&r.id, &r.label, r.hint.as_deref(), switch(prefs.stream_safe), None) {
                prefs.stream_safe = v;
                *changed = true;
            }
        } else {
            let on = prefs.obs_link;
            if let Some(Change::Switch(v)) = pc.row(&r.id, &r.label, r.hint.as_deref(), switch(on), None) {
                prefs.obs_link = v;
                *changed = true;
            }
            if prefs.obs_link {
                pc.spaced(|pc| obs_box(pc, s, prefs, changed));
            }
        }
    }
    if let Some((id, v)) = behaviour::rows(pc, &others, choices, false) {
        choices.set_choice(&id, v.as_deref());
    }
}

/// The room inside a text box (matches the controls' height).
const FIELD_MARGIN: egui::Margin = egui::Margin { left: 8, right: 8, top: 5, bottom: 5 };

/// A name and the box it is for, the names all the same width so the boxes line up.
fn field_row<R>(ui: &mut egui::Ui, label: &str, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    ui.horizontal(|ui| {
        let h = ui.spacing().interact_size.y;
        ui.allocate_ui_with_layout(egui::vec2(110.0, h), egui::Layout::left_to_right(egui::Align::Center), |ui| {
            ui.label(label);
        });
        add(ui)
    })
    .inner
}

/// Going live with OBS, when it is on (`ObsPanel.tsx`): where the link is, OBS's address, its password and the way to look again. The
/// password goes straight to the connection and is kept there, in memory: it never comes back up to be drawn, so there is nothing on this
/// page to show on a stream. The box is always dots.
fn obs_box(pc: &mut PageCx, s: &Rc<Stream>, prefs: &mut Prefs, changed: &mut bool) {
    let (state, saved) = {
        let st = s.st.borrow();
        (st.obs.state, st.obs.has_password())
    };
    let mut typing = std::mem::take(&mut s.st.borrow_mut().obs.typing);
    pc.intro(obs::status_line(&state));
    let mut draft = typing.address.clone().unwrap_or_else(|| prefs.obs_address.clone());
    let parsed = obs::parse_address(&draft);
    let (mut commit, mut send, mut forget, mut look, mut help) = (false, false, false, false, false);
    let kept = saved && !typing.changing && state.link != obs::Link::Password;
    pc.ui.add_space(4.0);
    field_row(pc.ui, "OBS address", |ui| {
        let r = ui.add(egui::TextEdit::singleline(&mut draft).password(prefs.stream_safe).hint_text(obs::DEFAULT_ADDRESS).margin(FIELD_MARGIN).desired_width(220.0));
        commit = r.lost_focus();
    });
    if let Err(why) = &parsed {
        pc.ui.label(egui::RichText::new(why.as_str()).size(12.0).weak());
    }
    if kept {
        pc.ui.label("Password kept until Frameling closes.");
        pc.ui.horizontal(|ui| {
            if ui.button("Change password").clicked() {
                typing.changing = true;
            }
            if ui.button("Forget password").clicked() {
                forget = true;
            }
        });
    } else {
        field_row(pc.ui, "OBS password", |ui| {
            let r = ui.add(egui::TextEdit::singleline(&mut typing.password).password(true).hint_text("Leave empty if OBS has none").margin(FIELD_MARGIN).desired_width(220.0));
            if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                send = true;
            }
        });
        pc.ui.label(egui::RichText::new("This computer has no safe place to keep it, so Frameling keeps it only until it closes.").size(12.0).weak());
        pc.ui.horizontal(|ui| {
            if ui.add_enabled(!typing.password.is_empty(), egui::Button::new("Use this password")).clicked() {
                send = true;
            }
        });
    }
    pc.ui.horizontal(|ui| {
        look = ui.add_enabled(!matches!(state.link, obs::Link::Connected | obs::Link::Connecting), egui::Button::new("Look for OBS now")).clicked();
        help = ui.button("How to turn it on in OBS").clicked();
    });
    // What was typed, and what it asked for.
    if commit {
        if let Ok(a) = &parsed {
            let _ = a;
            let t = draft.trim().to_string();
            if t != prefs.obs_address {
                prefs.obs_address = t;
                *changed = true;
            }
            typing.address = None;
        } else {
            typing.address = Some(draft);
        }
    } else {
        typing.address = if draft == prefs.obs_address { None } else { Some(draft) };
    }
    let mut st = s.st.borrow_mut();
    if send && !typing.password.is_empty() {
        let pw = std::mem::take(&mut typing.password);
        typing.changing = false;
        st.obs.set_password(Some(&pw));
    }
    if forget {
        st.obs.set_password(None);
    }
    if look {
        st.obs.look_now();
    }
    st.obs.typing = typing;
    drop(st);
    if help {
        s.hub.asks.request(crate::app::ask::Request::Help { topic: "obs-golive".into(), anchor: None });
    }
}

fn twitch_box(pc: &mut PageCx, s: &Rc<Stream>) {
    pc.group("Twitch");
    let (status, code, rewards, kinds, rules) = {
        let st = s.st.borrow();
        (st.twitch.status(), st.twitch.code(), st.rewards.clone(), st.saved.twitch_kinds.clone(), st.saved.twitch_rules.clone())
    };
    let audience_on = s.audience_on();
    let line = twitch::status_line(&status, audience_on, &status.login);
    pc.intro(&line);
    match status.problem {
        Problem::NeedsSignIn => pc.intro("Twitch ended the sign-in. Connect again to carry on."),
        Problem::Denied => pc.intro("You said no on Twitch, so nothing was connected."),
        Problem::Expired => pc.intro("The code ran out before it was approved. Connect again for a new one."),
        Problem::Failed => pc.intro("Twitch could not be asked. Check the Client ID, or try again."),
        Problem::Offline => pc.intro("Twitch could not be reached. Check your connection and try again."),
        _ => {}
    }
    if status.state == SignState::SignedIn && !status.refused.is_empty() {
        let names: Vec<String> = status.refused.iter().map(|k| k.info().label.to_lowercase()).collect();
        pc.intro(&format!("Twitch would not let Frameling listen for: {}. {}Check the permissions below.", names.join("; "), if status.refused.contains(&Kind::Redemption) { "Channel points need an Affiliate or Partner channel. " } else { "" }));
    }
    if status.state != SignState::SigningIn {
        pc.ui.label(egui::RichText::new("What to hear about").strong());
        for k in KINDS {
            let i = k.info();
            let on = kinds.contains(&k);
            let hint = format!("{}{}", i.why, if i.scope.is_empty() { String::new() } else { format!(" Permission: {}.", i.scope) });
            if let Some(Change::Switch(v)) = pc.row(&format!("twitch.kind.{}", k.word()), i.label, Some(&hint), switch(on), None) {
                let mut next: Vec<Kind> = kinds.iter().copied().filter(|x| *x != k).collect();
                if v {
                    next.push(k);
                }
                next.sort_by_key(|x| KINDS.iter().position(|y| y == x));
                let mut st = s.st.borrow_mut();
                st.saved.twitch_kinds = next;
                st.saved.save();
            }
        }
    } else if let Some((user_code, uri, _)) = &code {
        pc.ui.label(egui::RichText::new("Approve this code on Twitch").strong());
        pc.ui.label(egui::RichText::new(user_code).monospace().size(26.0).strong());
        pc.intro("Press Open Twitch and approve it, or go to twitch.tv/activate on any device and type the code. It works once and runs out in about half an hour. The browser window that opens is not covered by Stream-safe mode. Approve it on a screen you aren't sharing.");
        let mut pick = None;
        pc.ui.horizontal(|ui| {
            if ui.button("Open Twitch").clicked() {
                pick = Some(0);
            }
            if ui.button("Copy the link").clicked() {
                pick = Some(1);
            }
            if ui.button("Cancel").clicked() {
                pick = Some(2);
            }
        });
        match pick {
            Some(0) if super::twitch::approval_ok(uri) => pc.ui.ctx().open_url(egui::OpenUrl::new_tab(uri.clone())),
            Some(1) if super::twitch::approval_ok(uri) => {
                pc.ui.ctx().copy_text(uri.clone());
                s.toast("Copied the link. It has the code in it, so keep it off the stream.");
            }
            Some(2) => s.st.borrow().twitch.send(Cmd::CancelSignIn),
            _ => {}
        }
    }
    if status.state != SignState::SigningIn {
        let mut pick = None;
        pc.ui.horizontal(|ui| match status.state {
            SignState::SignedIn => {
                let missing: Vec<Kind> = kinds.iter().copied().filter(|k| !k.info().scope.is_empty() && !status.scopes.iter().any(|s| s == k.info().scope)).collect();
                if !missing.is_empty() && ui.button(if twitch::scopes_for(&missing).len() == 1 { "Ask Twitch for one more permission".to_string() } else { format!("Ask Twitch for {} more permissions", twitch::scopes_for(&missing).len()) }).clicked() {
                    pick = Some(0);
                }
                if ui.button("Disconnect from Twitch").clicked() {
                    pick = Some(1);
                }
            }
            _ => {
                let connect = ui.add_enabled(status.app != AppKind::None && !kinds.is_empty(), egui::Button::new("Connect Twitch"));
                crate::app::quests::targets::note(ui.ctx(), "prefs:twitch.connect", connect.rect);
                if connect.clicked() {
                    pick = Some(0);
                }
                if status.app != AppKind::None && kinds.is_empty() {
                    ui.label("Tick at least one thing to hear about.");
                }
            }
        });
        match pick {
            Some(0) => s.twitch_connect(),
            Some(1) => s.st.borrow().twitch.send(Cmd::SignOut),
            _ => {}
        }
        if status.state == SignState::SignedIn && !audience_on {
            pc.intro("Audience features are off, so nothing is listening yet.");
        }
    }
    let own_id = std::mem::take(&mut s.st.borrow_mut().ui.own_id);
    let mut own = own_id;
    let mut use_own = false;
    pc.ui.collapsing("Use my own Twitch app", |ui| {
        ui.label("For builds with no Twitch app of their own, or if you would rather use yours. Make a Public app at dev.twitch.tv/console, and paste its Client ID. It is not a secret.");
        ui.horizontal(|ui| {
            ui.add(egui::TextEdit::singleline(&mut own).hint_text("Client ID"));
            if ui.button("Use this app").clicked() {
                use_own = true;
            }
        });
    });
    if use_own {
        if !own.trim().is_empty() && !twitch::looks_like_client_id(own.trim()) {
            s.toast_warn("That does not look like a Client ID. It is 30 letters and digits.");
        } else {
            s.st.borrow().twitch.send(Cmd::SetApp(if own.trim().is_empty() { None } else { Some(own.trim().to_string()) }));
            own.clear();
        }
    }
    s.st.borrow_mut().ui.own_id = own;
    // The links.
    pc.group("Links: what each event does");
    pc.intro("When a Twitch event arrives, Frameling asks the audience gate to run the action you pick. Your switches, cooldowns, queue and Stop all apply. From Twitch events, no other program: channel point rewards, cheers, follows, subs and raids. Votes, guesses and prompts typed in chat need a chat bot, because Frameling never reads your chat.");
    links_box(pc, s, &rules, &rewards, &status);
}

fn links_box(pc: &mut PageCx, s: &Rc<Stream>, rules: &[Rule], rewards: &Option<RewardsAnswer>, status: &twitch::Status) {
    // Your own reward names, for the picker: only when signed in and a reward is something you listen for.
    let wants = status.state == SignState::SignedIn && s.st.borrow().saved.twitch_kinds.contains(&Kind::Redemption);
    if wants && rewards.is_none() {
        s.st.borrow().twitch.send(Cmd::Rewards);
        s.st.borrow_mut().rewards = Some(RewardsAnswer::Ok(vec![]));
    }
    let actions: Vec<(String, String, bool)> = {
        let st = s.st.borrow();
        st.gate.snapshot(&st.core).actions.iter().filter(|a| !a.bulk || twitch::is_welcome_action(&a.id)).map(|a| (a.id.clone(), a.label.clone(), a.touches_drawing)).collect()
    };
    if rules.is_empty() {
        pc.intro("No links yet. Nothing happens for any Twitch event.");
    }
    let mut next: Vec<Rule> = rules.to_vec();
    let mut changed = false;
    let mut remove: Option<usize> = None;
    let mut try_it: Option<usize> = None;
    for (i, r) in next.iter_mut().enumerate() {
        pc.ui.horizontal_wrapped(|ui| {
            let mut on = r.on;
            if ui.checkbox(&mut on, "").changed() {
                r.on = on;
                changed = true;
            }
            egui::ComboBox::from_id_salt(("tw-event", i)).selected_text(r.event.info().label).show_ui(ui, |ui| {
                for k in KINDS {
                    if ui.selectable_label(r.event == k, k.info().label).clicked() && r.event != k {
                        // The filters belong to one kind, so they go when the kind changes.
                        r.event = k;
                        r.reward_id = None;
                        r.reward_title = None;
                        r.min = None;
                        r.use_viewer_text = false;
                        changed = true;
                    }
                }
            });
            if r.event == Kind::Redemption {
                let list = match rewards { Some(RewardsAnswer::Ok(l)) => l.clone(), _ => vec![] };
                egui::ComboBox::from_id_salt(("tw-reward", i)).selected_text(r.reward_title.clone().unwrap_or_else(|| "Any reward".into())).show_ui(ui, |ui| {
                    if ui.selectable_label(r.reward_id.is_none(), "Any reward").clicked() {
                        r.reward_id = None;
                        r.reward_title = None;
                        changed = true;
                    }
                    for x in &list {
                        if ui.selectable_label(r.reward_id.as_deref() == Some(x.id.as_str()), format!("{} ({})", x.title, x.cost)).clicked() {
                            r.reward_id = Some(x.id.clone());
                            r.reward_title = Some(x.title.clone());
                            changed = true;
                        }
                    }
                });
            }
            if matches!(r.event, Kind::Cheer | Kind::Raid) {
                ui.label("at least");
                let mut m = r.min.unwrap_or(0);
                if ui.add(egui::DragValue::new(&mut m).range(0..=1_000_000)).changed() {
                    r.min = (m > 0).then_some(m);
                    changed = true;
                }
                ui.label(if r.event == Kind::Cheer { "bits" } else { "people" });
            }
            ui.label("\u{2192}");
            let label = actions.iter().find(|a| a.0 == r.action).map(|a| a.1.clone()).unwrap_or_else(|| format!("{} (not available)", r.action));
            egui::ComboBox::from_id_salt(("tw-action", i)).selected_text(label).show_ui(ui, |ui| {
                for (id, name, drawing) in &actions {
                    if ui.selectable_label(r.action == *id, format!("{name}{}", if *drawing { " (reaches your drawing)" } else { "" })).clicked() {
                        r.action = id.clone();
                        changed = true;
                    }
                }
            });
            if matches!(r.action.as_str(), "door.message" | "quill.sign" | "dare.challenge" | "dare.countdown") {
                let mut t = r.text.clone().unwrap_or_default();
                if ui.add(egui::TextEdit::singleline(&mut t).hint_text("Words to send").char_limit(120)).changed() {
                    r.text = (!t.trim().is_empty()).then_some(t);
                    changed = true;
                }
                if r.event == Kind::Redemption {
                    let mut v = r.use_viewer_text;
                    if ui.checkbox(&mut v, "Use what the viewer typed").changed() {
                        r.use_viewer_text = v;
                        changed = true;
                    }
                }
            }
            if ui.button("Try it").clicked() {
                try_it = Some(i);
            }
            if ui.button("\u{2715}").on_hover_text("Remove this link").clicked() {
                remove = Some(i);
            }
        });
    }
    if let Some(i) = remove {
        next.remove(i);
        changed = true;
    }
    if let Some(i) = try_it {
        if !s.audience_on() {
            s.toast_warn("Switch audience features on first, then Try it runs the link.");
        } else {
            let e = twitch::sample_event(&next[i]);
            let payload = twitch::payload_for(&next[i], &e);
            let v = s.submit(&next[i].action, &payload);
            if let fl_stream::gate::Verdict::Refused { reason, .. } = v {
                s.toast(&format!("The gate said no ({}). That is the same answer a real Twitch event would get.", reason.word()));
            }
        }
    }
    pc.ui.horizontal(|ui| {
        if ui.add_enabled(!actions.is_empty() && next.len() < twitch::MAX_RULES, egui::Button::new("Add a link")).clicked() {
            let kind = s.st.borrow().saved.twitch_kinds.first().copied().unwrap_or(Kind::Redemption);
            let first = actions.iter().find(|a| !a.2).or(actions.first()).map(|a| a.0.clone()).unwrap_or_default();
            let n = next.len();
            next.push(Rule::new(&format!("r-{:x}-{n}", now() as u64 & 0xffffff), kind, &first));
            changed = true;
        }
        if ui.button("How links work").clicked() {
            s.hub.asks.request(crate::app::ask::Request::Help { topic: "twitch-links".into(), anchor: None });
        }
        if ui.button("What Frameling asks Twitch for").clicked() {
            s.hub.asks.request(crate::app::ask::Request::Help { topic: "twitch".into(), anchor: None });
        }
    });
    pc.ui.label("Frameling can't refund channel points. If a cooldown or the queue turns a redemption away, the viewer has still spent them.");
    if changed {
        let mut st = s.st.borrow_mut();
        st.saved.twitch_rules = next;
        st.saved.save();
    }
    let _ = (Opt::new("", ""), Listening::Off);
}

impl Stream {
    pub fn set_dare(&self, id: &str, on: bool) {
        {
            let mut st = self.st.borrow_mut();
            if on { st.core.dares_off.remove(id) } else { st.core.dares_off.insert(id.to_string()) };
            st.saved.dares_off = st.core.dares_off.iter().cloned().collect();
            st.saved.save();
        }
        self.sync_enabled();
    }

    pub fn set_penmod(&self, id: &str, on: bool) {
        {
            let mut st = self.st.borrow_mut();
            if on { st.core.penmods_off.remove(id) } else { st.core.penmods_off.insert(id.to_string()) };
            st.saved.penmods_off = st.core.penmods_off.iter().cloned().collect();
            st.saved.save();
        }
        self.sync_enabled();
    }
}

const SHOW_FOR_MS: f64 = 15_000.0;

/// A line of code: an address or a key, in a box.
fn code_line(pc: &mut PageCx, text: &str) {
    pc.ui.label(egui::RichText::new(text).monospace().size(13.0));
}

fn door_box(pc: &mut PageCx, s: &Rc<Stream>, audience_on: bool) {
    pc.group("Actions door");
    let (st, saved_port, shown) = {
        let st = s.st.borrow();
        (st.server.status().clone(), st.saved.door_port, st.ui.key_shown_until > now())
    };
    let line = if st.running {
        if st.moved { format!("Open. Port {saved_port} was taken, so it moved to {}. Point your stream tool at the address below.", st.port) } else { "Open, on this computer only.".to_string() }
    } else if st.problem == "port-busy" {
        format!("Closed. Port {} is taken by another program. Pick another port below.", st.port)
    } else if st.problem == "failed" {
        "Closed. It could not start. Try another port below.".to_string()
    } else if audience_on {
        "Opening...".to_string()
    } else {
        "Closed. It opens when audience features are on.".to_string()
    };
    pc.intro(&line);
    code_line(pc, &if st.running { st.address.clone() } else { format!("http://127.0.0.1:{saved_port}") });
    if let Some(Change::Button(_)) = pc.row("door.address", "Address", Some("Where Streamer.bot, Firebot or a Stream Deck sends its requests."), Some(Control::Buttons(vec![Btn { enabled: st.running, ..Btn::new("Copy").small().quiet() }])), None) {
        s.hub.run_command("streamdoor.copyAddress");
    }
    let key = s.st.borrow().server.key();
    code_line(pc, &if shown { key } else { "fld_\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}".to_string() });
    if let Some(Change::Button(i)) = pc.row("door.key", "Key (token)", Some("Hidden until you press Show. Every request has to carry it."), Some(Control::Buttons(vec![Btn::new(if shown { "Hide" } else { "Show" }).small().quiet().icon(if shown { "eye-off" } else { "eye" }), Btn::new("Copy").small().quiet(), Btn::new("Make a new one").small().quiet()])), None) {
        match i {
            0 => s.st.borrow_mut().ui.key_shown_until = if shown { 0.0 } else { now() + SHOW_FOR_MS },
            1 => s.hub.run_command("streamdoor.copyKey"),
            _ => s.hub.run_command("streamdoor.roll"),
        }
    }
    let mut port = std::mem::take(&mut s.st.borrow_mut().ui.port_text);
    if port.is_empty() {
        port = saved_port.to_string();
    }
    pc.ui.horizontal(|ui| {
        ui.label("Port");
        ui.add(egui::TextEdit::singleline(&mut port).desired_width(70.0));
        if ui.button("Use this port").clicked() {
            match port.trim().parse::<i64>() {
                Ok(p) if fl_stream::door::valid_door_port(p) => {
                    s.st.borrow_mut().saved.door_port = p as u16;
                    s.st.borrow().saved.save();
                    s.toast(&format!("The actions door will use port {p}, the next time it opens."));
                }
                _ => s.toast_warn("Pick a port between 1024 and 65535."),
            }
        }
    });
    pc.ui.label(egui::RichText::new("If another program has it, Frameling asks whether to use the next free one.").size(12.0).weak());
    s.st.borrow_mut().ui.port_text = port;
    if let Some(Change::Button(_)) = pc.row("door.try", "Try it", Some("Copies one line to paste into a terminal, with your address and key in it. If the door works, you get a list of actions back. It is copied, never shown."), Some(Control::Buttons(vec![Btn { enabled: st.running, ..Btn::new("Copy a test command").small().quiet() }])), None) {
        s.hub.run_command("streamdoor.copyTest");
    }
    if let Some(Change::Button(_)) = pc.row("door.firebot", "Firebot setup file", Some("Adds !vote, !guess and !prompt to Firebot in one import. It has the address but not the key: Firebot asks you to paste that."), Some(Control::Buttons(vec![Btn::new("Save setup file").small().quiet()])), None) {
        s.hub.run_command("streamdoor.firebotSetup");
    }
    if pc.ui.button("How the actions door works").clicked() {
        s.hub.asks.request(crate::app::ask::Request::Help { topic: "actions-door".into(), anchor: None });
    }
}

fn overlay_box(pc: &mut PageCx, s: &Rc<Stream>, audience_on: bool) {
    pc.group("Stream overlay");
    let (running, url, shown) = {
        let st = s.st.borrow();
        (st.server.status().running, st.server.overlay_url(), st.ui.overlay_shown_until > now())
    };
    pc.intro(if running { "Ready. Add it to OBS as a browser source (the steps are below). It shows nothing until something happens." } else if audience_on { "Opening..." } else { "Closed. It opens when audience features are on." });
    let masked = if running { { let port = s.st.borrow().server.status().port; format!("http://127.0.0.1:{port}/overlay/\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}/") } } else { "http://127.0.0.1:47213/overlay/\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}/".to_string() };
    code_line(pc, &if shown { url } else { masked });
    if let Some(Change::Button(i)) = pc.row("overlay.address", "Address", Some("Hidden until you press Show. It has a secret in it, so keep it off stream."), Some(Control::Buttons(vec![Btn { enabled: running, ..Btn::new(if shown { "Hide" } else { "Show" }).small().quiet().icon(if shown { "eye-off" } else { "eye" }) }, Btn { enabled: running, ..Btn::new("Copy").small().quiet() }, Btn::new("Make a new one").small().quiet()])), None) {
        match i {
            0 => s.st.borrow_mut().ui.overlay_shown_until = if shown { 0.0 } else { now() + SHOW_FOR_MS },
            1 => s.hub.run_command("streamoverlay.copyAddress"),
            _ => s.hub.run_command("streamoverlay.roll"),
        }
    }
    if let Some(Change::Button(_)) = pc.row("overlay.test", "Check it works", Some("Shows a made-up Quill, banner and prompt for a few seconds."), Some(Control::Buttons(vec![Btn { enabled: running, ..Btn::new("Show a test").small().quiet() }])), None) {
        s.hub.run_command("streamoverlay.test");
    }
    for l in ["1. Press Copy above. The address stays hidden.", "2. In OBS, under Sources, press + and pick Browser.", "3. Paste the address into URL, and set Width and Height to match your stream (usually 1920 and 1080).", "4. Press OK, and drag it above your capture view."] {
        pc.ui.label(egui::RichText::new(l).size(13.0));
    }
    // What Quill and the prompt do on the overlay are remembered answers, below with the rest.
    if pc.ui.button("How the stream overlay works").clicked() {
        s.hub.asks.request(crate::app::ask::Request::Help { topic: "stream-overlay".into(), anchor: None });
    }
}
