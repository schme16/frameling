Viewers can take part in two ways, and they need different things. **Twitch events** (channel point rewards, cheers, follows, subs, raids) reach Frameling straight from Twitch, with nothing else installed. **Chat** (votes, guesses, a prompt typed in the box) never does: Frameling doesn't read your chat, on purpose, so a **bot** (a small program that reads chat for you) has to pass it on. This page is the route, to read at your own pace. Want it done with you? Press **Walk me through it** on **Preferences > Streaming**: a short quest that rings each button and checks it worked. It covers steps 1, 2, 4 and 5, plus OBS and Stream-safe; links, chat commands and your first vote stay here.

**1. Switch audience features on.** **Preferences > Streaming > Audience features**. A yellow **Audience participation: on** pill shows, and **Ctrl+Alt+K** drops everything. Leave **Let the audience interrupt your drawing** off until you want dares and pen tricks to touch your art. See [Audience features](help:audience).

**2. Connect Twitch, for events.** In **Preferences > Streaming**, find **Twitch**: tick what you want to hear, press **Connect Twitch**, and approve the short code. Frameling has its own Twitch app, so that's all. If your copy says it has none, paste your own Client ID where it asks. See [Connect Twitch](help:twitch).

**3. Link events to actions.** On the same screen press **Add a link**: a reward makes Quill cheer, a cheer sets off a dare. A reward that asks viewers to type something can feed the [prompt jar](help:prompt-jar). See [Twitch links](help:twitch-links).

**4. Add a bot, for chat.** Without one, nobody can vote or guess. **Firebot** is the easy one, and runs on Linux:
- In Frameling, open **Preferences > Streaming**, find **Actions door**, and press **Save setup file**.
- In Firebot, open its **File** menu, then **Firebot Setups**, then **Import Firebot Setup**. Pick the file and paste your key when it asks.

That gives you **!vote**, **!guess** and **!prompt**. Or use Streamer.bot. See [Firebot](help:chat-commands-firebot), [Streamer.bot](help:chat-commands-streamerbot) and [Chat commands](help:chat-commands).

**5. Show your viewers.** Add the overlay to OBS as a **Browser** source, or they can't see the votes or Quill. See [Stream overlay](help:stream-overlay).

**6. Run your first vote.** **Streaming > Votes > Start a vote** (**Ctrl+Alt+Y**), then type **!vote 1** in your own chat and watch the bars grow. See [Votes](help:votes).

## Good to know
- **Votes and guesses aren't on the Twitch links list**, because they come from chat, not from an event.
- Bot and Frameling must run on the same computer.
- Only want rewards and cheers? Do steps 1 to 3.