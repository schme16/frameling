//! The Firebot setup file (`src/streamdoor/firebotSetup.ts`): `!vote`, `!guess` and `!prompt` as three Firebot commands, each sending to the
//! actions door. The format is Firebot's own: a JSON file ending `.firebotsetup` with `importQuestions` whose answers Firebot swaps for the
//! tokens, so the file holds the address but never the key. Fixed ids mean importing again replaces the three commands. Held to
//! `goldens/exportcmds/firebot.json.gz`.

use crate::door::DEFAULT_DOOR_PORT;
use serde_json::{json, Value};

/// Firebot swaps this for the address the person types or accepts when it imports.
pub const ADDRESS_TOKEN: &str = "%%FRAMELING_ADDRESS%%";
/// Firebot swaps this for the key the person pastes when it imports.
pub const KEY_TOKEN: &str = "%%FRAMELING_KEY%%";
pub const FIREBOT_SETUP_FILE: &str = "frameling-chat-commands.firebotsetup";
/// Bumped when the commands in the file change, so Firebot's Import window shows which one it is.
pub const FIREBOT_SETUP_VERSION: u32 = 2;
/// The pause between `!prompt` from anyone across the channel, and from one viewer.
pub const PROMPT_CHANNEL_SECONDS: u32 = 3;
pub const PROMPT_PERSON_SECONDS: u32 = 30;

struct Cmd {
    id: &'static str,
    effect_id: &'static str,
    list_id: &'static str,
    trigger: &'static str,
    action: &'static str,
    description: &'static str,
    body: &'static str,
    global: Option<u32>,
    user: Option<u32>,
}

const COMMANDS: [Cmd; 3] = [
    Cmd {
        id: "a3b1c8e0-5d7f-4f23-9b71-0f5d7f423a01",
        effect_id: "8a981acf-a8e9-44a7-8b47-d610707e4d78",
        list_id: "5c5c7888-558e-48ac-a416-941a2c453415",
        trigger: "!vote",
        action: "vote.cast",
        description: "Casts a vote in the Frameling vote that is running. Viewers type !vote 2, or !vote and the name of the option.",
        body: "{\"option\": $convertToJSON[$arg[1]], \"voter\": $convertToJSON[$userId]}",
        global: None,
        user: None,
    },
    Cmd {
        id: "b4c2d9f1-6e80-4a34-8c82-1a6e80534b02",
        effect_id: "0736ff52-4e49-489d-b33a-08e54a5fafb7",
        list_id: "b11e27e3-d268-468a-aba2-64940b228753",
        trigger: "!guess",
        action: "guess.send",
        description: "Sends a guess to the Frameling guessing round that is running.",
        body: "{\"guess\": $convertToJSON[$arg[all]], \"player\": $convertToJSON[$userId], \"name\": $convertToJSON[$userDisplayName]}",
        global: None,
        user: None,
    },
    Cmd {
        id: "c5d3eaa2-7f91-4b45-9d93-2b7f91645c03",
        effect_id: "f2f117fd-d4da-43c9-aeab-89557b3bf7c6",
        list_id: "57ca201a-1239-486f-9645-608bf2a9612b",
        trigger: "!prompt",
        action: "jar.add",
        description: "Adds what a viewer types to the Frameling prompt jar. One every 3 seconds across the whole channel, the same pause as Frameling, and one every 30 seconds from each viewer.",
        body: "{\"text\": $convertToJSON[$arg[all]]}",
        global: Some(PROMPT_CHANNEL_SECONDS),
        user: Some(PROMPT_PERSON_SECONDS),
    },
];

/// What Firebot's Import window says about the file. Markdown.
const DESCRIPTION: &str = "Three chat commands for **Frameling**, so your viewers can vote, guess and suggest prompts by typing in chat.\n\n- `!vote 2` votes in the vote that is running\n- `!guess elephant` guesses in the round that is running\n- `!prompt a frog in a teacup` adds to the prompt jar\n\nUnder **Import Questions**, below:\n\n1. **Address** is already filled in. Leave it, unless Frameling shows a different one in **Preferences > Streaming**.\n2. **Key**: in Frameling, press **Copy** beside **Key (token)** in the same place, then paste it here. It is not in this file.\n\nMade a new key in Frameling later? Import this file again and paste the new one. It replaces these three commands, it does not add copies.";

const ADDRESS_QUESTION_ID: &str = "97a42bbc-e5f1-48f4-9c9d-ff248ccaf7ea";
const KEY_QUESTION_ID: &str = "50a4c372-5fee-4aef-ad23-2e3ad418691b";

/// Firebot's own default for a new custom command: the fields it fills in itself, so an imported one behaves the same.
fn command(c: &Cmd) -> Value {
    let mut cooldown = serde_json::Map::new();
    if let Some(g) = c.global {
        cooldown.insert("global".into(), json!(g));
    }
    if let Some(u) = c.user {
        cooldown.insert("user".into(), json!(u));
    }
    json!({
        "id": c.id,
        "name": c.trigger,
        "description": c.description,
        "active": true,
        "trigger": c.trigger,
        "simple": false,
        "sendCooldownMessage": true,
        "sendCooldownMessageAsReply": false,
        "useCustomCooldownMessage": false,
        "cooldownMessage": "This command is still on cooldown for: {timeLeft}",
        "cooldown": cooldown,
        "effects": {
            "id": c.list_id,
            "list": [{
                "id": c.effect_id,
                "type": "firebot:http-request",
                "active": true,
                "url": format!("{ADDRESS_TOKEN}/v1/actions/{}", c.action),
                "method": "POST",
                "body": c.body,
                "headers": [{"key": "Authorization", "value": format!("Bearer {KEY_TOKEN}")}],
                "options": {}
            }]
        },
        "restrictionData": {"restrictions": [], "mode": "all", "sendFailMessage": true},
        "aliases": [],
        "sortTags": ["Frameling"],
        "treatQuotedTextAsSingleArg": false,
        "allowTriggerBySharedChat": "inherit"
    })
}

/// The address as Firebot will paste it in front of `/v1/actions/...`: no spaces and no slash at the end.
pub fn clean_address(address: &str) -> String {
    let a = address.trim().trim_end_matches('/');
    if a.is_empty() {
        format!("http://127.0.0.1:{DEFAULT_DOOR_PORT}")
    } else {
        a.to_string()
    }
}

/// The setup, with the address the person will most likely want already filled in as the answer to the first import question. The key is
/// never in it.
pub fn build_firebot_setup(address: &str) -> Value {
    json!({
        "name": "Frameling chat commands",
        "description": DESCRIPTION,
        "author": "Frameling",
        "version": FIREBOT_SETUP_VERSION,
        "importQuestions": [
            {
                "id": ADDRESS_QUESTION_ID,
                "question": "Frameling address",
                "helpText": "Shown in Frameling under Preferences > Streaming > Actions door. Usually the one already here. No slash at the end.",
                "answerType": "text",
                "defaultAnswer": clean_address(address),
                "replaceToken": ADDRESS_TOKEN,
                "presetOptions": []
            },
            {
                "id": KEY_QUESTION_ID,
                "question": "Frameling key",
                "helpText": "In Frameling, press Copy beside Key (token) under Preferences > Streaming > Actions door, then paste it here.",
                "answerType": "text",
                "replaceToken": KEY_TOKEN,
                "presetOptions": []
            }
        ],
        "requireCurrency": false,
        "components": {
            "commands": COMMANDS.iter().map(command).collect::<Vec<_>>(),
            "counters": [],
            "currencies": [],
            "effectQueues": [],
            "events": [],
            "eventGroups": [],
            "hotkeys": [],
            "presetEffectLists": [],
            "timers": [],
            "scheduledTasks": [],
            "variableMacros": [],
            "viewerRoles": [],
            "viewerRankLadders": [],
            "quickActions": [],
            "overlayWidgetConfigs": [],
            "globalValues": []
        }
    })
}

/// The file's text. Firebot reads plain JSON; the indent only makes it readable if somebody opens it.
pub fn firebot_setup_text(address: &str) -> String {
    serde_json::to_string_pretty(&build_firebot_setup(address)).unwrap_or_default()
}
