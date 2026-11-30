//! What the command palette searches and how it ranks (`src/ui/palette.ts`). The widget (`palette_ui.rs`) is only the looks.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use fl_doc::registry::{Command, HelpTopic};

use super::localecmp::locale_compare;
use super::matcher::{js_len, score_word, words_of};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Command,
    Help,
}

impl Kind {
    pub fn name(self) -> &'static str {
        match self {
            Kind::Command => "command",
            Kind::Help => "help",
        }
    }
}

/// One thing the palette can find: a command or a help topic, with its words worked out once.
#[derive(Clone)]
pub struct Item {
    pub kind: Kind,
    pub id: String,
    pub label: String,
    pub category: String,
    pub description: String,
    pub command: Option<Rc<Command>>,
    label_words: Vec<String>,
    keyword_words: Vec<String>,
    extra_words: Vec<String>,
    label_lower: String,
}

impl Item {
    fn build(kind: Kind, id: &str, label: &str, category: &str, description: &str, keywords: &[String], command: Option<Rc<Command>>) -> Item {
        let extra = format!("{} {} {}", category, description, if kind == Kind::Command { id.replace('.', " ") } else { String::new() });
        Item {
            kind,
            id: id.into(),
            label: label.into(),
            category: category.into(),
            description: description.into(),
            command,
            label_words: words_of(label),
            // Keywords are words somebody chose on purpose, so they count for more than a word that happens to be in the description.
            keyword_words: words_of(&keywords.join(" ")),
            extra_words: words_of(&extra),
            label_lower: label.to_lowercase(),
        }
    }

    pub fn of_command(c: &Rc<Command>) -> Item {
        Item::build(Kind::Command, &c.id, &c.label, &c.category, c.description.as_deref().unwrap_or(""), c.keywords.as_deref().unwrap_or(&[]), Some(c.clone()))
    }

    pub fn of_help(t: &HelpTopic) -> Item {
        Item::build(Kind::Help, &t.id, &t.title, "Help", &t.summary, t.keywords.as_deref().unwrap_or(&[]), None)
    }

    /// `kind:id`, which tells a command and a help topic with the same id apart.
    pub fn key(&self) -> String {
        format!("{}:{}", self.kind.name(), self.id)
    }

    /// The command's own keyword list (empty for help).
    fn command_keywords(&self) -> &[String] {
        self.command.as_ref().and_then(|c| c.keywords.as_deref()).unwrap_or(&[])
    }
}

/// Id prefix of the "Turn on <feature>" entries, which only show once someone types.
pub const TURN_ON_PREFIX: &str = "features.turnOn.";

/// Words people type around what they mean ("how do I make it loop"), skipped when something else was typed.
const FILLER: &[&str] = &[
    "a", "an", "the", "it", "i", "my", "me", "to", "do", "how", "can", "want", "please", "make", "this", "that", "with", "some", "from", "over", "around", "of", "for", "and", "into", "draw", "add", "turn", "on", "off", "out", "go", "get", "use", "put", "after", "let", "stuff", "things",
];

/// The words streamers use (`src/ui/streamWords.ts`). A query with one of these in it is asking for the streaming family.
pub const STREAM_WORDS: &[&str] = &[
    "stream", "streams", "streaming", "streamer", "obs", "twitch", "youtube", "audience", "viewer", "viewers", "chat", "dare", "dares", "overlay", "vote", "votes", "voting", "poll", "jar", "guess", "guessing", "live", "troll", "trolls", "prompt", "prompts", "door", "raid", "follower", "followers", "sub", "subs", "cheer", "cheers", "bits",
    "reward", "rewards", "penmod", "debuff", "debuffs",
];
const NOTE_WORDS: &[&str] = &[
    "note", "notes", "mark", "marks", "markup", "annotate", "annotation", "annotations", "comment", "comments", "review", "feedback", "redline", "highlight", "arrow", "arrows", "scribble", "sticky", "remark",
];

/// A family of commands with its own words that sits behind everyone else's for ordinary ones while it is quiet.
pub struct QuietFamily {
    pub has: fn(id: &str, category: &str) -> bool,
    pub words: &'static [&'static str],
    pub quiet: bool,
}

/// The three families Frameling has: the audience tools (quiet until they are switched on), the OBS link and notes.
pub fn quiet_families(audience_on: bool) -> Vec<QuietFamily> {
    vec![
        QuietFamily { has: |_, cat| cat == "Audience", words: STREAM_WORDS, quiet: !audience_on },
        QuietFamily { has: |id, _| id.starts_with("stream.obs"), words: STREAM_WORDS, quiet: true },
        QuietFamily { has: |id, _| id.starts_with("notes.") || id.starts_with("marks.") || id == "tools.marks" || id == "tools.notes", words: NOTE_WORDS, quiet: true },
    ]
}

/// How much of its score a quiet family keeps when the query is about something else.
pub const QUIET_KEEPS: f64 = 0.5;
/// Doing beats reading: what a command gains over a help topic that matches just as well.
pub const COMMAND_EDGE: f64 = 8.0;
/// What a name typed in full, or a keyword phrase typed in full, adds.
pub const NAMED_BOOST: f64 = 25.0;
/// How much a command in the part of the app the verb points at gains.
pub const HOME_BOOST: f64 = 12.0;
/// How far Add animation is lifted when somebody on a still picture types a word that asks for frames and motion.
pub const DOOR_BOOST: f64 = 100.0;
const ASKS_FOR_ANIMATION: &[&str] = &["animate", "animating", "animated", "animation", "frames", "timeline", "flipbook", "fps"];

/// The things nearly everyone does in their first minutes, in the order they come up.
pub const STARTER_COMMANDS: &[&str] = &["file.new", "file.open", "file.save", "file.export", "edit.undo", "help.contents"];
/// Once someone has used this many commands, their own recents are the list and the starters step aside.
pub const STARTERS_UNTIL_RECENT: usize = 3;

fn verb_home(w: &str) -> Option<&'static str> {
    match w {
        "draw" => Some("Tools"),
        "import" => Some("File"),
        _ => None,
    }
}

fn same_filler(w: &str) -> Option<&'static str> {
    match w {
        "my" => Some("your"),
        "me" => Some("you"),
        _ => None,
    }
}

/// What the ranking needs to know about the app right now.
pub struct RankCtx {
    pub animated: bool,
    pub families: Vec<QuietFamily>,
}

fn asks_for(words: &[&str], q: &[String]) -> bool {
    q.iter().any(|w| words.iter().any(|x| x == w || (js_len(w) >= 4 && x.starts_with(w.as_str()))))
}

fn quiet_factor(it: &Item, query_words: &[String], ctx: &RankCtx) -> f64 {
    if it.kind != Kind::Command {
        return 1.0;
    }
    for f in &ctx.families {
        if (f.has)(&it.id, &it.category) && f.quiet && !asks_for(f.words, query_words) {
            return QUIET_KEEPS;
        }
    }
    1.0
}

/// A keyword of several words that the person typed all of, in any order ("rub out", "dark mode", "add layer").
pub fn keyword_is_phrase(keywords: &[String], typed: &[String]) -> bool {
    keywords.iter().any(|k| {
        let w = words_of(k);
        w.len() > 1 && w.iter().all(|x| typed.contains(x))
    })
}

/// The words of a name, without what is in brackets, which is only another name for it.
fn name_words(label: &str) -> Vec<String> {
    let mut out = String::new();
    let mut depth = false;
    for c in label.chars() {
        match c {
            '(' => {
                depth = true;
                out.push(' ');
            }
            ')' if depth => {
                depth = false;
                out.push(' ');
            }
            _ if depth => {}
            _ => out.push(c),
        }
    }
    words_of(&out)
}

/// How much of a name was typed: 0 when what was typed is not in it, in order, otherwise the typed words over the name's words.
pub fn name_share(label: &str, typed: &[String]) -> f64 {
    let name = name_words(label);
    if name.is_empty() || typed.is_empty() {
        return 0.0;
    }
    let mut at = 0;
    for (i, t) in typed.iter().enumerate() {
        let last = i == typed.len() - 1;
        while at < name.len() && !(name[at] == *t || (last && name[at].starts_with(t.as_str()))) {
            at += 1;
        }
        if at >= name.len() {
            return 0.0;
        }
        at += 1;
    }
    (typed.len() as f64 / name.len() as f64).min(1.0)
}

/// The whole name of a command, typed somewhere in a sentence.
pub fn name_is_typed(label: &str, typed: &[String]) -> bool {
    let name = name_words(label);
    if name.is_empty() {
        return false;
    }
    (0..)
        .take_while(|i| i + name.len() <= typed.len())
        .any(|i| name.iter().enumerate().all(|(j, w)| typed[i + j] == *w))
}

/// Splits on anything that is not a lower case letter or digit, as `/[^a-z0-9]+/` does, keeping empty pieces at the ends.
fn split_plain(s: &str) -> Vec<&str> {
    s.split(|c: char| !(c.is_ascii_lowercase() || c.is_ascii_digit())).collect()
}

/// Scores one item for a query: every word has to match somewhere, and words in the label count most. 0 means no match.
pub fn score_item(query: &str, it: &Item, ctx: &RankCtx) -> f64 {
    let all = words_of(query);
    let meant: Vec<&String> = all.iter().filter(|w| !FILLER.contains(&w.as_str())).collect();
    let qs: Vec<&String> = if meant.is_empty() { all.iter().collect() } else { meant };
    if qs.is_empty() {
        return 0.0;
    }
    let mut total = 0.0;
    for q in &qs {
        let in_label = score_word(q, &it.label_words);
        let in_extra = score_word(q, &it.extra_words) * 0.5;
        let s = in_label.max(score_word(q, &it.keyword_words) * 0.9).max(in_extra);
        if s <= 0.0 {
            return 0.0;
        }
        total += s;
    }
    let label_lower = &it.label_lower;
    // Things whose whole name starts with what was typed come first, then commands ahead of help.
    let q = query.trim().to_lowercase();
    let is_cmd = it.kind == Kind::Command;
    // Doing beats reading, so only commands get this: the help page for a tool never rides in on its phrase ahead of the tool.
    let named = is_cmd && (keyword_is_phrase(it.command_keywords(), &all) || name_is_typed(&it.label, &all));
    let mut share = name_share(&it.label, &all);
    if share == 0.0 && label_lower.starts_with(&q) {
        share = (all.len() as f64 / name_words(&it.label).len() as f64).min(1.0);
    }
    if share > 0.0 {
        total += (if is_cmd { 40.0 } else { 20.0 }) * share;
    } else if named {
        total += NAMED_BOOST;
    } else if is_cmd && split_plain(label_lower).iter().any(|w| w.starts_with(&q)) {
        // Doing beats reading: a command with a word starting with it ("Choose themes" for "theme") outranks its help page.
        total += 30.0;
    }
    if is_cmd {
        total += COMMAND_EDGE;
    }
    // Filler words are not needed to match, but a name that has them ('Make a reusable symbol' for 'make a symbol') is closer.
    let fillers = all.iter().filter(|w| FILLER.contains(&w.as_str()) && (it.label_words.contains(w) || same_filler(w).is_some_and(|f| it.label_words.iter().any(|l| l == f)))).count();
    total += (qs.len() * fillers) as f64 * 3.0;
    // The verb says which part of the app: somebody who says "draw" wants a tool, and "import" is in the File menu.
    let home = all.iter().filter_map(|w| verb_home(w)).find(|c| is_cmd && it.category == *c);
    if home.is_some() {
        total += qs.len() as f64 * HOME_BOOST;
    }
    let len = js_len(label_lower) as f64;
    (total / qs.len() as f64 + if len > 0.0 { (40.0 / len).min(10.0) } else { 0.0 }) * quiet_factor(it, &all, ctx) + door_boost(it, &all, ctx)
}

fn door_boost(it: &Item, words: &[String], ctx: &RankCtx) -> f64 {
    if it.kind != Kind::Command || it.id != "animation.add" || ctx.animated {
        return 0.0;
    }
    if words.iter().any(|w| ASKS_FOR_ANIMATION.contains(&w.as_str())) { DOOR_BOOST } else { 0.0 }
}

pub struct Hit {
    pub item: Item,
    pub score: f64,
    /// A heading to list this row under when nothing is typed ("Recent", "Try these"). Otherwise its category.
    pub group: Option<&'static str>,
}

/// Ranked results for a query. With no query: recent commands, then "Try these" until recents build up, then everything by category.
pub fn rank_palette(query: &str, items: &[Item], recent: &[String], limit: usize, ctx: &RankCtx) -> Vec<Hit> {
    if query.trim().is_empty() {
        let by_key: HashMap<String, &Item> = items.iter().map(|i| (i.key(), i)).collect();
        let mut out: Vec<Hit> = Vec::new();
        let mut seen: HashSet<String> = HashSet::new();
        for (n, id) in recent.iter().enumerate() {
            let k = format!("command:{id}");
            if let Some(it) = by_key.get(&k) {
                out.push(Hit { item: (*it).clone(), score: 1000.0 - n as f64, group: Some("Recent") });
                seen.insert(k);
            }
        }
        if out.len() < STARTERS_UNTIL_RECENT {
            for (n, id) in STARTER_COMMANDS.iter().enumerate() {
                let k = format!("command:{id}");
                if let Some(it) = by_key.get(&k) {
                    if !seen.contains(&k) {
                        out.push(Hit { item: (*it).clone(), score: 500.0 - n as f64, group: Some("Try these") });
                        seen.insert(k);
                    }
                }
            }
        }
        let mut rest: Vec<&Item> = items.iter().filter(|i| i.kind == Kind::Command && !i.id.starts_with(TURN_ON_PREFIX) && !seen.contains(&i.key())).collect();
        rest.sort_by(|a, b| locale_compare(&a.category, &b.category).then_with(|| locale_compare(&a.label, &b.label)));
        out.extend(rest.into_iter().map(|it| Hit { item: it.clone(), score: 0.0, group: None }));
        out.truncate(limit);
        return out;
    }
    let mut hits: Vec<Hit> = Vec::new();
    for it in items {
        let score = score_item(query, it, ctx);
        if score > 0.0 {
            hits.push(Hit { item: it.clone(), score, group: None });
        }
    }
    hits.sort_by(|a, b| b.score.partial_cmp(&a.score).unwrap_or(std::cmp::Ordering::Equal).then_with(|| locale_compare(&a.item.label, &b.item.label)));
    hits.truncate(limit);
    hits
}

/// One entry per name. Where a name appears more than once, the one usable right now wins; with none usable, the first.
/// Order follows each name's first appearance.
pub fn one_of_each<T: Clone>(items: &[T], label: impl Fn(&T) -> String, usable: impl Fn(&T) -> bool) -> Vec<T> {
    let mut kept: HashMap<String, usize> = HashMap::new();
    for (i, it) in items.iter().enumerate() {
        let key = label(it);
        match kept.get(&key) {
            Some(&have) if usable(&items[have]) || !usable(it) => {}
            _ => {
                kept.insert(key, i);
            }
        }
    }
    let mut done: HashSet<String> = HashSet::new();
    let mut out = Vec::new();
    for it in items {
        let key = label(it);
        if done.insert(key.clone()) {
            out.push(items[kept[&key]].clone());
        }
    }
    out
}

/// Select, Lasso and the like are one tool per kind of layer with the same name: list each name once, the one that works on this layer first.
pub fn without_tool_twins(commands: Vec<Rc<Command>>, enabled: &dyn Fn(&Command) -> bool) -> Vec<Rc<Command>> {
    let tools: Vec<Rc<Command>> = commands.iter().filter(|c| c.category == "Tools" && c.id.starts_with("tools.")).cloned().collect();
    let keep: HashSet<String> = one_of_each(&tools, |c| c.label.clone(), |c| enabled(c)).into_iter().map(|c| c.id.clone()).collect();
    commands.into_iter().filter(|c| !(c.category == "Tools" && c.id.starts_with("tools.")) || keep.contains(&c.id)).collect()
}

/// Every command (not the hidden ones, one of each tool) and every help topic, as palette items.
pub fn palette_items(commands: Vec<Rc<Command>>, topics: &[Rc<HelpTopic>], off: &[Rc<Command>], enabled: &dyn Fn(&Command) -> bool) -> Vec<Item> {
    let visible: Vec<Rc<Command>> = commands.into_iter().filter(|c| c.hidden != Some(true)).collect();
    let mut cmds = without_tool_twins(visible, enabled);
    cmds.extend(off.iter().cloned());
    let mut items: Vec<Item> = cmds.iter().map(Item::of_command).collect();
    items.extend(topics.iter().map(|t| Item::of_help(t)));
    items
}
