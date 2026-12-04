//! The streaming commands: the audience switch and Stop, Stream control, the actions door, the overlay, Quill's tries, the dares, the pen
//! modifiers, the prompt jar, votes, the guessing game and Twitch. Each is one entry of today's command list (its words are in the
//! catalogue); this says what it does and when it can.

use super::core::Resource;
use super::{Stream, now};
use crate::app::ask::{Action, Request, ToastOpts};
use crate::app::shell::commands::{CommandTable, Handler};
use fl_stream::dares;
use fl_stream::guess::Reason;
use fl_stream::penmods;
use serde_json::json;
use std::rc::Rc;

const TURN_ON_FIRST: &str = "Switch audience features on first (Preferences > Streaming).";

fn reg(t: &mut CommandTable, id: &str, h: Handler) {
    t.register(id, h);
}

pub fn register(t: &mut CommandTable, s: &Rc<Stream>) {
    let on = |s: &Rc<Stream>, f: &'static str| {
        let s = s.clone();
        move || s.feature_on(f)
    };
    let off_note = |what: &'static str| move || Some(format!("{what} is switched off. Turn it back on in Preferences > Streaming."));
    // ---- the gate
    let c = s.clone();
    let d = s.clone();
    reg(t, "audience.toggle", Handler::new({ let s = s.clone(); move || { let v = s.audience_on(); s.set_audience_on(!v) } }).checked(move || c.audience_on()).enabled(move || d.streaming_on()).reason(off_note("The streaming tools")));
    let (a, b) = (s.clone(), s.clone());
    reg(t, "audience.drawing", Handler::new({ let s = s.clone(); move || { let v = s.st.borrow().gate.drawing_allowed(); s.set_drawing_allowed(!v) } }).checked(move || a.st.borrow().gate.drawing_allowed()).enabled(move || b.streaming_on()));
    let me = s.clone();
    reg(t, "audience.view", Handler::new(move || {
        let s = me.clone();
        let cur = s.choices.current_choice("audience.view");
        s.choices.ask_again("audience.view", cur.as_deref(), None, { let s = s.clone(); move |r| if let Some(a) = r { s.choices.set_choice("audience.view", Some(&a.value)) } });
    }));
    let me = s.clone();
    reg(t, "audience.kill", Handler::new(move || me.stop_audience()));
    let (a, b) = (s.clone(), s.clone());
    reg(t, "audience.clearQueue", Handler::new(move || { a.empty_queue(); }).enabled(move || b.st.borrow().gate.queue_len() > 0).reason(|| Some("Nothing is waiting.".into())));
    let me = s.clone();
    reg(t, "audience.start", Handler::new(move || me.hub.asks.request(Request::Help { topic: "viewers-take-part".into(), anchor: None })));
    let (a, b) = (s.clone(), s.clone());
    reg(t, "audience.show", Handler::new(move || a.st.borrow_mut().ui.audience_card = true).enabled(move || b.audience_on()).reason(|| Some(TURN_ON_FIRST.into())));
    // ---- going live with OBS
    let (a, b) = (s.clone(), s.clone());
    reg(t, "stream.obsLink", Handler::new(move || { let mut st = a.st.borrow_mut(); let now_on = st.obs.want_link.unwrap_or(st.obs.link_pref); st.obs.want_link = Some(!now_on); }).checked(move || { let st = b.st.borrow(); st.obs.want_link.unwrap_or(st.obs.link_pref) }));
    let (a, b) = (s.clone(), s.clone());
    reg(t, "stream.obsLook", Handler::new(move || a.st.borrow_mut().obs.look_now()).enabled(move || { let st = b.st.borrow(); st.obs.link_pref && !matches!(st.obs.state.link, fl_stream::obs::Link::Connected | fl_stream::obs::Link::Connecting) }).reason(|| Some("Turn on Going live with OBS first.".into())));
    let me = s.clone();
    reg(t, "stream.obsSettings", Handler::new(move || me.hub.asks.request(Request::OpenPrefs("streaming@Going live with OBS".into()))));
    // ---- Stream control
    let (a, b) = (s.clone(), s.clone());
    reg(t, "streamboard.toggle", Handler::new(move || a.toggle_board()).checked(move || b.st.borrow().ui.board.open).enabled({ let s = s.clone(); move || s.streaming_on() }).reason(off_note("The streaming tools")));
    // ---- the actions door
    let me = s.clone();
    reg(t, "streamdoor.settings", Handler::new(move || me.hub.asks.request(Request::OpenPrefs("streaming".into()))).enabled(on(s, "stream-door")));
    let (a, b) = (s.clone(), s.clone());
    reg(t, "streamdoor.copyAddress", Handler::new(move || {
        let addr = a.st.borrow().server.status().address.clone();
        if addr.is_empty() { return a.toast_warn("The actions door is not open, so there is no address yet."); }
        a.ctx.copy_text(addr.clone());
        a.mark(super::walk::DOOR_ADDRESS);
        a.toast(&format!("Copied {addr}. Paste it into your stream tool."));
    }).enabled(move || b.st.borrow().server.status().running && b.feature_on("stream-door")).reason(|| Some(TURN_ON_FIRST.into())));
    let me = s.clone();
    reg(t, "streamdoor.copyKey", Handler::new(move || {
        let key = me.st.borrow().server.key();
        me.ctx.copy_text(key);
        me.toast("Copied the key. It is not shown on screen. Paste it into your stream tool.");
    }).enabled(on(s, "stream-door")));
    let (a, b) = (s.clone(), s.clone());
    reg(t, "streamdoor.copyTest", Handler::new(move || {
        let (addr, key) = { let st = a.st.borrow(); (st.server.status().address.clone(), st.server.key()) };
        match fl_stream::door::test_command(&addr, &key) {
            Some(line) => { a.ctx.copy_text(line); a.toast("Copied a test command. Paste it into a terminal. If the door is working you get a list of actions back. It has your key in it, so keep it off the stream."); }
            None => a.toast_warn("The actions door is not open, so there is nothing to test yet. Switch audience features on first."),
        }
    }).enabled(move || b.st.borrow().server.status().running && b.feature_on("stream-door")).reason(|| Some(TURN_ON_FIRST.into())));
    let (a, b) = (s.clone(), s.clone());
    reg(t, "streamdoor.roll", Handler::new(move || {
        let me = a.clone();
        a.hub.asks.toast("Make a new key? The old one stops working at once, so your stream tools need the new one.", ToastOpts { action: Some(Action::new("Make a new key", move || { me.st.borrow_mut().server.roll_key(); me.toast("Made a new key. The old one no longer works. Copy the new one from Preferences > Streaming."); })), decline: Some(Action::new("Keep the old one", || {})), duration_ms: Some(12000), ..Default::default() });
    }).enabled(move || b.feature_on("stream-door")));
    super::walk::register(t, s);
    // ---- the overlay
    let me = s.clone();
    reg(t, "streamoverlay.settings", Handler::new(move || me.hub.asks.request(Request::OpenPrefs("streaming".into()))).enabled(on(s, "stream-overlay")));
    let (a, b) = (s.clone(), s.clone());
    reg(t, "streamoverlay.copyAddress", Handler::new(move || {
        let url = a.st.borrow().server.overlay_url();
        if url.is_empty() { return a.toast_warn("The actions door is not open, so there is no overlay address yet."); }
        a.ctx.copy_text(url);
        a.mark(super::walk::OVERLAY_ADDRESS);
        a.toast("Copied the overlay address. It has a token in it, so keep it off the stream. Paste it into OBS as a browser source.");
    }).enabled(move || b.st.borrow().server.status().running && b.feature_on("stream-overlay")).reason(|| Some(TURN_ON_FIRST.into())));
    let (a, b) = (s.clone(), s.clone());
    reg(t, "streamoverlay.test", Handler::new(move || { a.start_overlay_test(); a.mark(super::walk::OVERLAY_TEST); a.toast("A test is on the overlay for a few seconds."); }).enabled(move || b.st.borrow().server.status().running && b.feature_on("stream-overlay")).reason(|| Some(TURN_ON_FIRST.into())));
    let (a, b) = (s.clone(), s.clone());
    reg(t, "streamoverlay.roll", Handler::new(move || {
        let me = a.clone();
        a.hub.asks.toast("Make a new overlay address? The old one stops working at once, so OBS needs the new one.", ToastOpts { action: Some(Action::new("Make a new address", move || { me.st.borrow_mut().server.roll_token(); me.toast("Made a new overlay address. Copy it again for OBS."); })), decline: Some(Action::new("Keep the old one", || {})), duration_ms: Some(12000), ..Default::default() });
    }).enabled(move || b.feature_on("stream-overlay")));
    // ---- Quill
    for (id, _label, which, _cd) in fl_stream::quill::REACTION_ACTIONS {
        let me = s.clone();
        let cid = id.replace("quill.", "quillreacts.");
        reg(t, &cid, Handler::new(move || { me.with(|st, _| { st.core.react(which); }); }).enabled(on(s, "quill-reacts")));
    }
    let me = s.clone();
    reg(t, "quillreacts.sign", Handler::new(move || { let _ = me.submit_try("quill.sign", &json!("Hello from Quill!")); }).enabled(on(s, "quill-reacts")));
    let me = s.clone();
    reg(t, "quillreacts.welcome", Handler::new(move || { let _ = me.submit_try("quill.welcome.follow", &json!({"name": "Sam"})); }).enabled(on(s, "quill-reacts")));
    // ---- dares
    let me = s.clone();
    reg(t, "dares.list", Handler::new(move || me.hub.asks.request(Request::OpenPrefs("streaming".into()))).enabled(on(s, "stream-dares")));
    let (a, b) = (s.clone(), s.clone());
    reg(t, "dares.stop", Handler::new(move || a.with(|st, _| st.core.stop_dares())).enabled(move || b.st.borrow().core.dare_going()).reason(|| Some("No dare is going.".into())));
    for d in dares::all_dares() {
        let me = s.clone();
        let id = d.id;
        let cid = format!("dares.try.{}", dares::short_id(id));
        reg(t, &cid, Handler::new(move || me.try_dare(id)).enabled(on(s, "stream-dares")));
    }
    // ---- pen modifiers
    let me = s.clone();
    reg(t, "penmods.list", Handler::new(move || me.hub.asks.request(Request::OpenPrefs("streaming".into()))).enabled(on(s, "stream-penmods")));
    let (a, b) = (s.clone(), s.clone());
    reg(t, "penmods.stop", Handler::new(move || a.with(|st, _| st.core.release(Resource::Pen))).enabled(move || b.st.borrow().core.claims.contains_key(&Resource::Pen)).reason(|| Some("No pen modifier is on.".into())));
    for m in penmods::pen_mods() {
        let me = s.clone();
        let id = m.id;
        reg(t, &format!("penmods.try.{}", penmods::short_id(id)), Handler::new(move || { if let Some(m) = penmods::pen_mod_by_id(id) { me.with(|st, _| st.core.run_penmod(&m, None)); } }).enabled(on(s, "stream-penmods")));
    }
    // ---- the prompt jar
    let (a, b) = (s.clone(), s.clone());
    reg(t, "promptjar.open", Handler::new(move || { let v = a.st.borrow().ui.jar_open; a.st.borrow_mut().ui.jar_open = !v; }).checked(move || b.st.borrow().ui.jar_open).enabled(on(s, "prompt-jar")));
    let (a, b) = (s.clone(), s.clone());
    reg(t, "promptjar.pull", Handler::new(move || a.pull_prompt()).enabled(move || b.feature_on("prompt-jar") && !b.st.borrow().core.jar.slips.is_empty()).reason(|| Some("The jar is empty.".into())));
    let (a, b) = (s.clone(), s.clone());
    reg(t, "promptjar.pass", Handler::new(move || { a.with(|st, _| { st.core.jar.pass_on(); st.core.jar_shown = None; }); a.remember_jar_pub(); }).enabled(move || b.st.borrow().core.jar.hand.is_some()).reason(|| Some("No prompt is in your hand.".into())));
    let (a, b) = (s.clone(), s.clone());
    reg(t, "promptjar.putBack", Handler::new(move || { a.with(|st, _| { st.core.jar.put_back(); st.core.jar_shown = None; }); a.remember_jar_pub(); }).enabled(move || b.st.borrow().core.jar.hand.is_some()).reason(|| Some("No prompt is in your hand.".into())));
    let me = s.clone();
    reg(t, "promptjar.add", Handler::new(move || { let mut st = me.st.borrow_mut(); st.ui.jar_open = true; st.ui.jar_focus_add = true; }).enabled(on(s, "prompt-jar")));
    let (a, b) = (s.clone(), s.clone());
    reg(t, "promptjar.empty", Handler::new(move || {
        let n = a.with(|st, _| { st.core.jar_shown = None; st.core.jar.empty() });
        super::saved::forget_jar();
        a.toast(&format!("Emptied the jar ({n} gone)."));
    }).enabled(move || { let st = b.st.borrow(); st.core.jar.count() > 0 || st.core.jar.hand.is_some() }).reason(|| Some("The jar is empty.".into())));
    // ---- votes
    let (a, b) = (s.clone(), s.clone());
    reg(t, "votes.start", Handler::new(move || a.open_vote_setup()).enabled(move || b.feature_on("stream-votes") && b.st.borrow().core.vote.is_none()).reason({ let s = s.clone(); move || Some(if s.st.borrow().core.vote_open() { "A vote is already going. End it first.".into() } else { "Close the last result first.".into() }) }));
    let (a, b) = (s.clone(), s.clone());
    reg(t, "votes.end", Handler::new(move || a.with(|st, _| st.core.end_vote())).enabled(move || b.st.borrow().core.vote_open()).reason(|| Some("No vote is going right now.".into())));
    let (a, b) = (s.clone(), s.clone());
    reg(t, "votes.close", Handler::new(move || a.with(|st, _| st.core.close_vote())).enabled(move || b.st.borrow().core.vote.is_some()).reason(|| Some("There is no vote on screen.".into())));
    // ---- the guessing game
    let (a, b) = (s.clone(), s.clone());
    reg(t, "guess.start", Handler::new(move || a.open_guess_setup()).enabled(move || b.feature_on("stream-guess") && b.st.borrow().core.round.is_none()).reason({ let s = s.clone(); move || Some(if s.st.borrow().core.round_open() { "A round is already going. Reveal it first.".into() } else { "Close the last result first.".into() }) }));
    let (a, b) = (s.clone(), s.clone());
    reg(t, "guess.hint", Handler::new(move || { if !a.with(|st, _| st.core.give_hint()) { a.toast("No more letters to give away."); } }).enabled(move || b.st.borrow().core.round.as_ref().is_some_and(|r| r.is_open() && r.view().hints_left > 0)).reason(|| Some("No round is going, or every hint is given.".into())));
    let (a, b) = (s.clone(), s.clone());
    reg(t, "guess.peek", Handler::new(move || { if !a.with(|st, _| st.core.peek()) { let why = a.st.borrow().core.peek_why().unwrap_or(""); a.toast_warn(why); } }).enabled(move || b.st.borrow().core.round_open()).reason({ let s = s.clone(); move || s.st.borrow().core.peek_why().map(String::from) }));
    let (a, b) = (s.clone(), s.clone());
    reg(t, "guess.end", Handler::new(move || a.with(|st, _| st.core.end_round(Reason::Revealed))).enabled(move || b.st.borrow().core.round_open()).reason(|| Some("No round is going right now.".into())));
    let (a, b) = (s.clone(), s.clone());
    reg(t, "guess.close", Handler::new(move || a.with(|st, _| st.core.close_round())).enabled(move || b.st.borrow().core.round.is_some()).reason(|| Some("There is no round on screen.".into())));
    // ---- Twitch
    let (a, b) = (s.clone(), s.clone());
    reg(t, "twitch.connect", Handler::new(move || a.twitch_connect()).enabled(move || b.feature_on("stream-twitch") && b.st.borrow().twitch.status().state != fl_stream::twitch::SignState::SigningIn).reason(|| Some("Twitch is already connecting.".into())));
    let (a, b) = (s.clone(), s.clone());
    reg(t, "twitch.cancel", Handler::new(move || a.st.borrow().twitch.send(super::twitch::Cmd::CancelSignIn)).enabled(move || b.st.borrow().twitch.status().state == fl_stream::twitch::SignState::SigningIn).reason(|| Some("Nothing is connecting.".into())));
    let (a, b) = (s.clone(), s.clone());
    reg(t, "twitch.disconnect", Handler::new(move || a.st.borrow().twitch.send(super::twitch::Cmd::SignOut)).enabled(move || b.st.borrow().twitch.status().state == fl_stream::twitch::SignState::SignedIn).reason(|| Some("Twitch is not connected.".into())));
    let me = s.clone();
    reg(t, "twitch.links", Handler::new(move || me.hub.asks.request(Request::OpenPrefs("streaming".into()))).enabled(on(s, "stream-twitch")));
    let _ = now;
}
