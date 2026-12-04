Frameling never reads your chat, on purpose. So when a viewer types **!vote 2**, a small program on your computer has to read it and pass it to Frameling's [actions door](help:actions-door). Channel Points and cheers work without this, once [Twitch is connected](help:twitch). **Votes, guesses and typed prompts need it.** The whole route in order is in [Getting your viewers taking part](help:viewers-take-part).

**Pick the program.** On Linux, use **Firebot**: it runs natively and sends the request with no code ([Firebot setup](help:chat-commands-firebot)). Streamer.bot on Linux runs through Wine, which its makers call experimental, and it needs a little C# to send anything ([Streamer.bot setup](help:chat-commands-streamerbot)). On Windows both are fine, and Streamer.bot also reads YouTube and Kick.

## Before you start
1. **Same computer.** The door only answers the machine Frameling runs on.
2. **Audience features on**, in **Preferences > Streaming**. The yellow **Audience participation: on** pill shows. Off, nothing is listening.
3. **A vote or round running**: **Streaming > Votes**, **Streaming > Guess the drawing**. With nothing to join, a vote or guess is turned away.
4. **The address and key**, under **Actions door** in the same place. **Copy** copies the key without showing it.

## What your program sends
Each chat command becomes one **POST** to the address plus an action name, with the header `Authorization: Bearer <your key>` and a JSON body. The key goes in the header, never in the address.
- **!vote 2** or **!vote blue** goes to `/v1/actions/vote.cast` with `{"option":"2","voter":"<user id>"}`.
- **!guess a cat** goes to `/v1/actions/guess.send` with `{"guess":"a cat","player":"<user id>","name":"<name>"}`.
- **!prompt a frog in a teacup** goes to `/v1/actions/jar.add` with `{"text":"a frog in a teacup"}`.

The **user id** is the number Twitch gives each person, not their name. It is how Frameling counts one vote each without keeping who it was.

## Test the door first
In **Preferences > Streaming > Actions door**, press **Copy a test command**, then paste it into a terminal. It already has your address and key, and it only asks the door for its list, so nothing changes:
```
curl -H "Authorization: Bearer <your key>" http://127.0.0.1:47213/v1/actions
```
A list of actions means the door works, and any trouble left is in the chat program. Keep that command off the stream, because it holds your key.

## When it doesn't work
- **Could not connect:** Frameling isn't open, audience features are off, or the port moved. Check the address in Preferences.
- **401:** the key is wrong, or you made a new one. Copy it again.
- **403:** the request came from a web page (a browser source can't call the door), or used a name other than `127.0.0.1` or `localhost`.
- **400 `invalid`:** the answer says why in `detail` and has a `say` sentence for chat, like "No vote is running right now." The list is in [what it can do](help:actions-door-reference).
- **400 `bad-request`:** the body isn't JSON, usually a quote mark someone typed. Both setups here guard against it.
- **429:** too soon. Wait the **Retry-After** seconds. Prompts take one every 3 seconds across the whole channel, which you can change in **Preferences > Streaming**.
- **503:** the drawing window isn't open.