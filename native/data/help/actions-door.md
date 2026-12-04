Streamer.bot, Firebot and a Stream Deck already hear from Twitch, YouTube and Kick: Channel Points, chat commands, subs. They can also send a message to a program on your own computer. The **actions door** is where that message lands. The door itself never signs in to anything, and it is how chat reaches Frameling, since Frameling never reads chat. New to all this? Start with [Getting your viewers taking part](help:viewers-take-part).

**It opens with audience features.** Switch them on in **Preferences > Streaming > Audience features**. The yellow **Audience participation: on** pill appears and the door opens. **Stop** (or **Ctrl+Alt+K**) shuts it at once. To remove the door altogether, turn off **Actions door** in the same list.

**Where it is.** Only on your own computer, at `http://127.0.0.1:47213`. Nobody on your network and no web page can reach it. If another program has that port, Frameling asks once whether to use the next free one or stay closed, and always shows the address it got. You can pick another port in **Preferences > Streaming**.

**The key.** Every request carries a key, so only your tools can use the door. It is under **Actions door** in **Preferences > Streaming**, hidden. **Show** reveals it for a few seconds, **Copy** copies it without showing it. With stream-safe mode on it can only be copied. If it was ever seen on a stream, press **Make a new one**: the old key stops working at once.

## Streamer.bot and Firebot
Both can call the door, and both can read chat, which is what lets viewers vote, guess and suggest prompts by typing. The step-by-step is in [Chat commands](help:chat-commands). The short version of what to send:
- **URL:** `http://127.0.0.1:47213/v1/actions/door.message`
- **Method:** POST
- **Header:** `Authorization` with the value `Bearer ` and then your key
- **Body:** `{"text":"Thanks for the follow!"}`

**Firebot** has an **HTTP Request** effect with exactly those boxes, and native Linux builds, so it is the easy match for Frameling here ([Firebot setup](help:chat-commands-firebot)). **Streamer.bot**'s **Fetch URL** only does GET, so sending to the door takes a few lines of C# ([Streamer.bot setup](help:chat-commands-streamerbot)). Streamer.bot on Linux runs through Wine and is still experimental. On Windows it is the usual choice.

## A Stream Deck, or anything else
Anything that can send an HTTP request with a header and a body works: a Stream Deck plugin, Touch Portal, a script. Same four things.

What you can ask for, and what comes back, is in [The actions door: what it can do](help:actions-door-reference).

See also [Audience features and the pill](help:audience).