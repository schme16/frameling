//! Connecting to Twitch, the parts with no network in them (`src/shared/twitch.ts`, `src/twitch/rules.ts`, the sign-in's shapes in
//! `src/main/twitchAuth.ts`): which events there are, which permission each one needs and what it is for, how a raw Twitch notice
//! becomes a small event with nobody's name in it, and the links from an event to an audience action.

use crate::text::{clean_display_name, js_trim, slice_utf16};
use serde_json::{Map, Value, json};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    Redemption,
    Cheer,
    Follow,
    Sub,
    Raid,
}

pub const KINDS: [Kind; 5] = [Kind::Redemption, Kind::Cheer, Kind::Follow, Kind::Sub, Kind::Raid];
/// What is ticked to begin with. Raids need no permission and rewards are what most streamers want.
pub const DEFAULT_KINDS: [Kind; 2] = [Kind::Redemption, Kind::Raid];

pub struct Sub {
    pub kind: &'static str,
    pub version: &'static str,
}

pub struct KindInfo {
    pub label: &'static str,
    pub why: &'static str,
    pub scope: &'static str,
    pub subs: &'static [Sub],
}

impl Kind {
    pub fn word(self) -> &'static str {
        match self {
            Kind::Redemption => "redemption",
            Kind::Cheer => "cheer",
            Kind::Follow => "follow",
            Kind::Sub => "sub",
            Kind::Raid => "raid",
        }
    }
    pub fn from_word(w: &str) -> Option<Kind> {
        KINDS.into_iter().find(|k| k.word() == w)
    }
    pub fn info(self) -> KindInfo {
        match self {
            Kind::Redemption => KindInfo { label: "A channel point reward is redeemed", why: "Lets Frameling hear when a viewer spends channel points on one of your rewards. It also lets Frameling read the names of your rewards, so you can pick one. It cannot change or refund them.", scope: "channel:read:redemptions", subs: &[Sub { kind: "channel.channel_points_custom_reward_redemption.add", version: "1" }] },
            Kind::Cheer => KindInfo { label: "Someone cheers with bits", why: "Lets Frameling hear when someone cheers in your channel, and how many bits.", scope: "bits:read", subs: &[Sub { kind: "channel.cheer", version: "1" }] },
            Kind::Follow => KindInfo { label: "Someone follows", why: "Lets Frameling hear when someone follows your channel. Twitch calls this reading your followers.", scope: "moderator:read:followers", subs: &[Sub { kind: "channel.follow", version: "2" }] },
            Kind::Sub => KindInfo { label: "Someone subscribes", why: "Lets Frameling hear when someone subscribes, resubscribes or is gifted a sub.", scope: "channel:read:subscriptions", subs: &[Sub { kind: "channel.subscribe", version: "1" }, Sub { kind: "channel.subscription.message", version: "1" }] },
            Kind::Raid => KindInfo { label: "Another channel raids you", why: "Needs no permission: raids are public. Lets Frameling hear when a raid arrives, and how many people it brings.", scope: "", subs: &[Sub { kind: "channel.raid", version: "1" }] },
        }
    }
    /// The filter for one subscription, from the streamer's own user id.
    pub fn condition(self, sub_type: &str, id: &str) -> Value {
        match (self, sub_type) {
            (Kind::Follow, _) => json!({"broadcaster_user_id": id, "moderator_user_id": id}),
            (Kind::Raid, _) => json!({"to_broadcaster_user_id": id}),
            _ => json!({"broadcaster_user_id": id}),
        }
    }
}

/// Keeps only real kinds, once each, in the usual order.
pub fn clean_kinds(v: &Value) -> Vec<Kind> {
    match v.as_array() {
        Some(a) => KINDS.into_iter().filter(|k| a.iter().any(|x| x.as_str() == Some(k.word()))).collect(),
        None => vec![],
    }
}

/// The least that has to be asked for: one permission per ticked kind, none for the ones that need none, no repeats, sorted.
pub fn scopes_for(kinds: &[Kind]) -> Vec<String> {
    let mut v: Vec<String> = kinds.iter().map(|k| k.info().scope).filter(|s| !s.is_empty()).map(String::from).collect();
    v.sort();
    v.dedup();
    v
}

/// Which of `kinds` the granted permissions cover.
pub fn covered_kinds(kinds: &[Kind], granted: &[String]) -> Vec<Kind> {
    kinds.iter().copied().filter(|k| k.info().scope.is_empty() || granted.iter().any(|g| g == k.info().scope)).collect()
}

/// What the page hears. Never an id of a person and never a message: only what a rule can match on.
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    Redemption { reward_id: String, reward_title: String, text: Option<String> },
    Cheer { bits: u64, name: Option<String> },
    Follow { name: Option<String> },
    Sub { resub: bool, name: Option<String> },
    Raid { viewers: u64, name: Option<String> },
}

impl Event {
    pub fn kind(&self) -> Kind {
        match self {
            Event::Redemption { .. } => Kind::Redemption,
            Event::Cheer { .. } => Kind::Cheer,
            Event::Follow { .. } => Kind::Follow,
            Event::Sub { .. } => Kind::Sub,
            Event::Raid { .. } => Kind::Raid,
        }
    }
    /// Today's shape, for the goldens.
    pub fn to_json(&self) -> Value {
        let mut o = Map::new();
        o.insert("kind".into(), json!(self.kind().word()));
        match self {
            Event::Redemption { reward_id, reward_title, text } => {
                o.insert("rewardId".into(), json!(reward_id));
                o.insert("rewardTitle".into(), json!(reward_title));
                if let Some(t) = text {
                    o.insert("text".into(), json!(t));
                }
            }
            Event::Cheer { bits, name } => {
                o.insert("bits".into(), json!(bits));
                if let Some(n) = name {
                    o.insert("name".into(), json!(n));
                }
            }
            Event::Follow { name } => {
                if let Some(n) = name {
                    o.insert("name".into(), json!(n));
                }
            }
            Event::Sub { resub, name } => {
                o.insert("resub".into(), json!(resub));
                if let Some(n) = name {
                    o.insert("name".into(), json!(n));
                }
            }
            Event::Raid { viewers, name } => {
                o.insert("viewers".into(), json!(viewers));
                if let Some(n) = name {
                    o.insert("name".into(), json!(n));
                }
            }
        }
        Value::Object(o)
    }
}

/// The longest display name Twitch allows.
pub const NAME_MAX: usize = 25;

fn str_of(v: Option<&Value>, max: usize) -> String {
    v.and_then(Value::as_str).map(|s| slice_utf16(s, max)).unwrap_or_default()
}

fn count(v: Option<&Value>) -> u64 {
    match v.and_then(Value::as_f64) {
        Some(n) if n.is_finite() && n >= 0.0 => n.floor() as u64,
        _ => 0,
    }
}

/// Turns one Twitch notice into an event, reading only the few fields a rule needs. Everything else in the notice (who did it, their
/// id, their message) is never read. None for a type we do not use.
pub fn normalise_notice(kind: &str, event: &Value, names: bool) -> Option<Event> {
    let empty = Map::new();
    let e = event.as_object().unwrap_or(&empty);
    let named = |v: Option<&Value>| -> Option<String> {
        if !names {
            return None;
        }
        let n = js_trim(&str_of(v, NAME_MAX * 2)).to_string();
        (!n.is_empty()).then_some(n)
    };
    match kind {
        "channel.channel_points_custom_reward_redemption.add" => {
            let r = e.get("reward").and_then(Value::as_object).unwrap_or(&empty);
            let id = str_of(r.get("id"), 80);
            if id.is_empty() {
                return None;
            }
            let text = str_of(e.get("user_input"), 500);
            Some(Event::Redemption { reward_id: id, reward_title: str_of(r.get("title"), 100), text: (!text.is_empty()).then_some(text) })
        }
        "channel.cheer" => Some(Event::Cheer { bits: count(e.get("bits")), name: if e.get("is_anonymous") == Some(&json!(true)) { None } else { named(e.get("user_name")) } }),
        "channel.follow" => Some(Event::Follow { name: named(e.get("user_name")) }),
        "channel.subscribe" => Some(Event::Sub { resub: false, name: named(e.get("user_name")) }),
        "channel.subscription.message" => Some(Event::Sub { resub: true, name: named(e.get("user_name")) }),
        "channel.raid" => Some(Event::Raid { viewers: count(e.get("viewers")), name: named(e.get("from_broadcaster_user_name")) }),
        _ => None,
    }
}

/// Twitch's own pages. The approval page is only ever opened when it is one of these.
pub fn is_twitch_approval_address(u: &str) -> bool {
    match url::Url::parse(u) {
        Ok(p) => p.scheme() == "https" && matches!(p.host_str(), Some("www.twitch.tv" | "id.twitch.tv" | "twitch.tv")) && p.username().is_empty() && p.password().is_none(),
        Err(_) => false,
    }
}

/// A Twitch client id is 30 letters and digits (20 to 40 lower-case letters and digits is what is let through).
pub fn looks_like_client_id(s: &str) -> bool {
    (20..=40).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
}

// ---------------------------------------------------------------- links

pub const MAX_RULES: usize = 40;
const TEXT_MAX: usize = 120;

#[derive(Clone, Debug, PartialEq)]
pub struct Rule {
    pub id: String,
    pub event: Kind,
    pub action: String,
    pub reward_id: Option<String>,
    pub reward_title: Option<String>,
    pub min: Option<u64>,
    pub text: Option<String>,
    pub use_viewer_text: bool,
    pub on: bool,
}

impl Rule {
    pub fn to_json(&self) -> Value {
        let mut o = Map::new();
        o.insert("id".into(), json!(self.id));
        o.insert("event".into(), json!(self.event.word()));
        o.insert("action".into(), json!(self.action));
        o.insert("on".into(), json!(self.on));
        if let Some(v) = &self.reward_id {
            o.insert("rewardId".into(), json!(v));
        }
        if let Some(v) = &self.reward_title {
            o.insert("rewardTitle".into(), json!(v));
        }
        if let Some(v) = self.min {
            o.insert("min".into(), json!(v));
        }
        if let Some(v) = &self.text {
            o.insert("text".into(), json!(v));
        }
        if self.use_viewer_text {
            o.insert("useViewerText".into(), json!(true));
        }
        Value::Object(o)
    }
    pub fn new(id: &str, event: Kind, action: &str) -> Rule {
        Rule { id: id.into(), event, action: action.into(), reward_id: None, reward_title: None, min: None, text: None, use_viewer_text: false, on: true }
    }
}

/// An audience action id, `area.name` in lower case.
pub fn action_id_ok(id: &str) -> bool {
    let parts: Vec<&str> = id.split('.').collect();
    let seg = |p: &str, first: bool| {
        let b = p.as_bytes();
        !b.is_empty() && (if first { b[0].is_ascii_lowercase() } else { b[0].is_ascii_lowercase() || b[0].is_ascii_digit() }) && b.iter().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == b'-')
    };
    parts.len() >= 2 && seg(parts[0], true) && parts[1..].iter().all(|p| seg(p, false))
}

/// Reads rules from storage, keeping only what is well formed. `fresh_id` makes an id for a rule that has none or a repeat.
pub fn clean_rules(raw: &Value, fresh_id: &mut dyn FnMut(usize) -> String) -> Vec<Rule> {
    let Some(list) = raw.as_array() else { return vec![] };
    let mut out: Vec<Rule> = vec![];
    let mut ids = std::collections::HashSet::new();
    for r in list {
        let Some(o) = r.as_object() else { continue };
        let Some(event) = o.get("event").and_then(Value::as_str).and_then(Kind::from_word) else { continue };
        let Some(action) = o.get("action").and_then(Value::as_str).filter(|a| action_id_ok(a)) else { continue };
        let mut id = o.get("id").and_then(Value::as_str).filter(|s| !s.is_empty()).map(|s| slice_utf16(s, 40)).unwrap_or_default();
        if id.is_empty() || ids.contains(&id) {
            id = fresh_id(out.len());
        }
        ids.insert(id.clone());
        let mut rule = Rule { id, event, action: action.to_string(), reward_id: None, reward_title: None, min: None, text: None, use_viewer_text: false, on: o.get("on") != Some(&json!(false)) };
        if event == Kind::Redemption {
            if let Some(rid) = o.get("rewardId").and_then(Value::as_str).filter(|s| !s.is_empty()) {
                rule.reward_id = Some(slice_utf16(rid, 80));
                if let Some(t) = o.get("rewardTitle").and_then(Value::as_str) {
                    rule.reward_title = Some(slice_utf16(t, 100));
                }
            }
        }
        if matches!(event, Kind::Cheer | Kind::Raid) {
            if let Some(m) = o.get("min").and_then(Value::as_f64).filter(|m| m.is_finite() && *m > 0.0) {
                rule.min = Some((m.floor() as u64).min(1_000_000));
            }
        }
        if let Some(t) = o.get("text").and_then(Value::as_str).filter(|t| !js_trim(t).is_empty()) {
            rule.text = Some(slice_utf16(t, TEXT_MAX));
        }
        if event == Kind::Redemption && o.get("useViewerText") == Some(&json!(true)) {
            rule.use_viewer_text = true;
        }
        out.push(rule);
        if out.len() >= MAX_RULES {
            break;
        }
    }
    out
}

/// The rules an event sets off, in the order the streamer listed them.
pub fn match_rules<'a>(rules: &'a [Rule], e: &Event) -> Vec<&'a Rule> {
    rules
        .iter()
        .filter(|r| {
            if !r.on || r.event != e.kind() {
                return false;
            }
            match e {
                Event::Redemption { reward_id, .. } => r.reward_id.as_ref().is_none_or(|x| x == reward_id),
                Event::Cheer { bits, .. } => *bits >= r.min.unwrap_or(1),
                Event::Raid { viewers, .. } => *viewers >= r.min.unwrap_or(1),
                _ => true,
            }
        })
        .collect()
}

pub const WELCOME_ACTIONS: [(&str, &str, &str); 4] = [
    ("quill.welcome.follow", "Quill welcomes a new follower", "follow"),
    ("quill.welcome.sub", "Quill thanks a new subscriber", "sub"),
    ("quill.welcome.cheer", "Quill thanks a cheer", "cheer"),
    ("quill.welcome.raid", "Quill welcomes a raid", "raid"),
];

pub fn is_welcome_action(id: &str) -> bool {
    WELCOME_ACTIONS.iter().any(|a| a.0 == id)
}

/// The name a pretend welcome uses.
pub const SAMPLE_NAME: &str = "Sam";

/// What a Quill welcome is told about an event: how big it is, whether it is a return, and the name if there is one.
pub fn welcome_payload(e: &Event) -> Value {
    let mut o = Map::new();
    match e {
        Event::Cheer { bits, name } => {
            o.insert("amount".into(), json!(bits));
            if let Some(n) = name {
                o.insert("name".into(), json!(n));
            }
        }
        Event::Raid { viewers, name } => {
            o.insert("amount".into(), json!(viewers));
            if let Some(n) = name {
                o.insert("name".into(), json!(n));
            }
        }
        Event::Sub { resub, name } => {
            if *resub {
                o.insert("resub".into(), json!(true));
            }
            if let Some(n) = name {
                o.insert("name".into(), json!(n));
            }
        }
        Event::Follow { name } => {
            if let Some(n) = name {
                o.insert("name".into(), json!(n));
            }
        }
        _ => {}
    }
    Value::Object(o)
}

/// What goes to the action as its payload: the viewer's words when the rule says so, else the streamer's words, else nothing (null).
pub fn payload_for(rule: &Rule, e: &Event) -> Value {
    if is_welcome_action(&rule.action) {
        return welcome_payload(e);
    }
    if rule.use_viewer_text {
        if let Event::Redemption { text: Some(t), .. } = e {
            return json!(t);
        }
    }
    match &rule.text {
        Some(t) if !t.is_empty() => json!(t),
        _ => Value::Null,
    }
}

/// A pretend event of a rule's kind, for the Try it button. Carries no one's words but the rule's own, and a made-up name.
pub fn sample_event(rule: &Rule) -> Event {
    let name = Some(SAMPLE_NAME.to_string());
    match rule.event {
        Kind::Redemption => Event::Redemption { reward_id: rule.reward_id.clone().unwrap_or_else(|| "sample".into()), reward_title: rule.reward_title.clone().unwrap_or_else(|| "A reward".into()), text: rule.text.clone() },
        Kind::Cheer => Event::Cheer { bits: rule.min.unwrap_or(100).max(1), name },
        Kind::Raid => Event::Raid { viewers: rule.min.unwrap_or(5).max(1), name },
        Kind::Sub => Event::Sub { resub: false, name },
        Kind::Follow => Event::Follow { name },
    }
}

/// The links a new connection starts with: small, view-only reactions from Quill, for the actions that exist.
pub fn starter_rules(have: &dyn Fn(&str) -> bool) -> Vec<Rule> {
    let wish: [(Kind, &[&str]); 5] = [
        (Kind::Redemption, &["quill.cheer"]),
        (Kind::Raid, &["quill.welcome.raid", "quill.wave"]),
        (Kind::Follow, &["quill.welcome.follow", "quill.hop"]),
        (Kind::Sub, &["quill.welcome.sub", "quill.nuzzle"]),
        (Kind::Cheer, &["quill.welcome.cheer", "quill.snack"]),
    ];
    wish.iter().filter_map(|(event, ids)| ids.iter().find(|i| have(i)).map(|a| (*event, *a))).enumerate().map(|(i, (event, action))| Rule::new(&format!("starter-{i}"), event, action)).collect()
}

/// The display name as it may be shown (a name is other people's words, so it goes through the same cleaner as everything else).
pub fn shown_name(raw: &str) -> Option<String> {
    clean_display_name(&Value::String(raw.to_string()), 25)
}

// ---------------------------------------------------------------- what the settings screen shows

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Listening {
    Off,
    Connecting,
    Listening,
    Reconnecting,
}

impl Listening {
    pub fn word(self) -> &'static str {
        match self {
            Listening::Off => "off",
            Listening::Connecting => "connecting",
            Listening::Listening => "listening",
            Listening::Reconnecting => "reconnecting",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Problem {
    None,
    NeedsSignIn,
    Expired,
    Denied,
    Failed,
    Offline,
    NoApp,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SignState {
    SignedOut,
    SigningIn,
    SignedIn,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AppKind {
    BuiltIn,
    Own,
    None,
}

/// What the settings screen shows. Never a token, never the device code.
#[derive(Clone, Debug, PartialEq)]
pub struct Status {
    pub app: AppKind,
    pub can_save: bool,
    pub state: SignState,
    pub login: String,
    pub scopes: Vec<String>,
    pub listening: Listening,
    pub refused: Vec<Kind>,
    pub problem: Problem,
}

impl Status {
    pub fn signed_out() -> Status {
        Status { app: AppKind::None, can_save: false, state: SignState::SignedOut, login: String::new(), scopes: vec![], listening: Listening::Off, refused: vec![], problem: Problem::None }
    }
}

/// The line the Twitch box says about the connection (`statusLine` in `src/twitch/PrefsRow.tsx`). `login` is as it may be shown.
pub fn status_line(s: &Status, audience_on: bool, login: &str) -> String {
    if s.app == AppKind::None && s.state == SignState::SignedOut {
        return "This build of Frameling has no Twitch app set up. Paste your own Client ID below to connect.".into();
    }
    if s.state == SignState::SigningIn {
        return "Waiting for you to approve the code on Twitch.".into();
    }
    if s.state == SignState::SignedOut {
        return "Not connected. Nothing is signed in and nothing is listening.".into();
    }
    let who = format!("Connected as {login}");
    match s.listening {
        Listening::Listening => format!("{who}, and listening."),
        Listening::Connecting => format!("{who}. Opening the line to Twitch..."),
        Listening::Reconnecting => format!("{who}. Lost the line to Twitch, trying again."),
        Listening::Off => format!("{who}. {}", if audience_on { "Nothing to listen for: tick something above." } else { "It starts listening when audience features are on." }),
    }
}
