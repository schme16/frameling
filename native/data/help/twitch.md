**Connect Twitch** lets your channel make things happen in Frameling: a channel point reward makes Quill cheer, a raid makes him wave, a cheer sets off a dare. It talks to Twitch directly, so for these you don't need Streamer.bot or Firebot, and nothing runs on anyone's server. **It hears events, not chat.** Votes, guesses and prompts typed in chat still need a bot: [Getting your viewers taking part](help:viewers-take-part) shows the whole route. (If you already use one, [the actions door](help:actions-door) works beside this.)

**Connect:** open Preferences > Streaming > **Twitch**, tick what you want to hear about, and press **Connect Twitch**. Frameling shows a short code. Press **Open Twitch**, sign in there if you need to, and approve it. Frameling picks the sign-in up by itself. If you'd rather use your own phone, **Copy the link** and paste it anywhere.

**It starts listening when you switch audience features on,** and stops when you switch them off or press **Stop**. Connecting on its own never listens. Everything Twitch tells Frameling goes through the same gate as every other audience action, so your switches, cooldowns, queue and Stop all apply, and nothing can reach your drawing unless you've allowed it.

## What each permission is for
Frameling asks only for what you ticked:
- **Channel point rewards:** hears a redemption and reads the names of your rewards, so you can pick one. It can't change or refund them.
- **Cheers:** hears a cheer and how many bits.
- **Follows:** hears a new follow.
- **Subs:** hears a sub, a resub or a gifted sub.
- **Raids:** needs no permission. Raids are public.

Tick another one later and Frameling asks for just that.

## While you stream
**Stream-safe mode never draws the code, the link or your sign-in.** The code is a way into your Twitch account, so with it on the screen shows only that a code is waiting, and you choose **Open Twitch** or **Copy the link**. Mind the browser window it opens: it isn't covered by Stream-safe mode, so approve on a screen you aren't sharing.

## Your privacy
Frameling never reads a viewer's id or chat, and no names either, except one you switch on yourself: a link to a [Quill welcome](help:quill-welcomes) also reads the display name of who followed, subscribed, cheered or raided (Quill says it, unless you set **Names in welcomes** to ask first or never). Each event is otherwise cut down to what a link needs (which reward, how many bits) the moment it arrives. In memory, while it listens: your sign-in, the ids of the last 200 events (to ignore repeats), and your reward names. Nothing about viewers is saved. The sign-in is kept encrypted by your computer's key store, or only until you close Frameling if it has none.

## Disconnect
**Disconnect from Twitch** stops listening, tells Twitch to cancel the sign-in, and forgets it here. You can double check at twitch.tv/settings/connections.

Next: [Twitch links](help:twitch-links). See also [Getting your viewers taking part](help:viewers-take-part) and [Audience features and the pill](help:audience).