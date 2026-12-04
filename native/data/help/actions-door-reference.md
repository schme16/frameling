Everything the actions door does, for when you are setting up a tool. The address is `http://127.0.0.1:47213` (or the one Frameling shows), and every request sends `Authorization: Bearer <your key>`. Setting up is in [The actions door](help:actions-door).

## What is on offer
`GET /v1/actions` lists each action: its **id**, what it is called, its **kind**, its **cooldown** in milliseconds, whether it touches your drawing, and whether it is **ready**. A vote or guess is not ready until you start one. It lists only what would work right now.

## Running one
`POST /v1/actions/<id>`, with the details (if it needs any) as JSON in the body. These come with the door, and none touch your drawing:
- `door.message`: shows a short message on screen, covered until you press **Read it**. Body `{"text":"hello"}`, up to 80 letters.
- `door.zoom`: zooms the view. Body `{"direction":"in"}` or `{"direction":"out"}`.
- `door.fit-view`: fits the drawing in the window. No body.
- `quill.cheer`, `quill.hop`, `quill.snack`, `quill.nuzzle`, `quill.wave`: Quill reacts on your screen. No body. See [Quill reacts to your audience](help:quill-reacts).
- `quill.sign`: Quill holds up a sign, once you say yes. Body `{"text":"hello"}`, cut to 60 plain characters.
- `jar.add`: drops a prompt in your private prompt jar. Body `{"text":"a frog in a teacup"}`, cut to 80 plain characters. It never shows on screen: only you pull one out. Taken at most one every few seconds across the whole channel (you choose how many). See [The prompt jar](help:prompt-jar).
- `vote.cast`: one vote in the vote you started. Body `{"option":2,"voter":"12345678"}`. Only counted, never acted on, and not held back by the cooldowns. See [Votes](help:votes).
- `guess.send`: one guess in the guessing game you started. Body `{"guess":"a cat","player":"12345678"}`. Frameling never says whether it was right, and not held back by the cooldowns. See [Guess the drawing](help:guess).

## What comes back
Frameling always says what happened, as JSON with a **reason** your tool can act on. Every refusal also has **say**, one plain sentence a bot can repeat to chat, like "No vote is running right now." Older tools that only read the status or the reason keep working.
- `"outcome":"ran"` (200): it happened.
- `"outcome":"queued"` (202): waiting its turn, with its `position`.
- `"reason":"cooldown"` (429): too soon after one of its kind. `retryInMs` says how long.
- `"reason":"queue-full"` (429): too many are waiting.
- `"reason":"unknown"` (404): no such action.
- `"reason":"unavailable"` (403): you have that switched off.
- `"reason":"invalid"` (400): the details made no sense. `detail` says why when Frameling knows: `closed`, `no-option`, `no-voter`, `no-player`, `no-guess`, `no-prompt`, `again` or `full`.
- `"reason":"off"` (503): audience features are off.
- `"reason":"unauthorized"` (401): the key is missing or wrong.
- `"reason":"origin-refused"` (403): the request came from a web page, which is never allowed.

Everything goes through the same limits as the rest of your audience: a cooldown for each kind, a limit on how often, and a short queue. Nothing about who asked is kept.