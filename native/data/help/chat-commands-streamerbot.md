Streamer.bot reads chat, but its built-in **Fetch URL** only does GET, and the door needs POST. So sending is a few lines of C#, pasted once for all three commands. Read [Chat commands](help:chat-commands) first if you haven't.

**On Linux** Streamer.bot runs through Wine, and its makers call that experimental and not officially supported. Their install page asks for Wine 11.9 or newer with winetricks `dotnet48` and `d3dcompiler_47`, and offers an install script, Bottles or Lutris. If that is more than you want, [Firebot](help:chat-commands-firebot) does the same without it.

## Set it up
1. **Commands:** right-click, **Add**. Command text `!vote`, Location **Start**. Add `!guess` and `!prompt` as two more commands the same way. Cooldowns 0, except 3 seconds global on **!prompt**.
2. **Actions:** add an action called **Frameling chat**. Give it the trigger **Command Triggered** (under Core, then Commands), and pick all three commands.
3. Add the sub-action **Execute C# Code** (under Core, then C# Code), paste this, put your key between the quotes, and compile:
```
using System;
using System.Net.Http;
using System.Net.Http.Headers;
using System.Text;
using Newtonsoft.Json;
using Newtonsoft.Json.Linq;

public class CPHInline
{
    // Paste your key between the quotes (Preferences > Streaming > Actions door > Copy).
    const string Key = "PASTE-THE-KEY-HERE";
    // The address Frameling shows there. Change the port if it moved.
    const string Address = "http://127.0.0.1:47213";

    static readonly HttpClient Http = new HttpClient { Timeout = TimeSpan.FromSeconds(5) };

    public bool Execute()
    {
        string command, said, userId, name;
        CPH.TryGetArg("command", out command);
        CPH.TryGetArg("rawInput", out said);
        CPH.TryGetArg("userId", out userId);
        CPH.TryGetArg("user", out name);
        said = (said ?? "").Trim();
        string who = name ?? "";

        string action;
        object body;
        switch ((command ?? "").TrimStart('!').ToLowerInvariant())
        {
            case "vote":
                action = "vote.cast";
                body = new { option = said.Split(' ')[0], voter = userId };
                break;
            case "guess":
                action = "guess.send";
                body = new { guess = said, player = userId, name = who };
                break;
            case "prompt":
                action = "jar.add";
                body = new { text = said };
                break;
            default:
                CPH.LogWarn("Frameling: no idea what to do with the command " + command);
                return false;
        }

        try
        {
            var req = new HttpRequestMessage(HttpMethod.Post, Address + "/v1/actions/" + action);
            req.Headers.Authorization = new AuthenticationHeaderValue("Bearer", Key);
            req.Content = new StringContent(JsonConvert.SerializeObject(body), Encoding.UTF8, "application/json");
            var res = Http.SendAsync(req).GetAwaiter().GetResult();
            int code = (int)res.StatusCode;
            if (code == 200 || code == 202) return true;

            var answer = JObject.Parse(res.Content.ReadAsStringAsync().GetAwaiter().GetResult());
            string reason = (string)answer["reason"];
            string say = (string)answer["say"];
            if (!string.IsNullOrEmpty(say) && (reason == "invalid" || reason == "cooldown"))
                CPH.SendMessage("@" + who + " " + say);
            else if (reason != "invalid" && reason != "cooldown")
                CPH.LogWarn("Frameling said " + code + " " + reason);
        }
        catch (Exception e)
        {
            CPH.LogWarn("Frameling door: " + e.Message);
        }
        return true;
    }
}
```
4. Start a vote, type **!vote 1** in your chat, and watch the panel.

## Good to know
- It reads `command`, `rawInput`, `userId` and `user`, which Streamer.bot sets when a chat command fires. The body is built with a JSON library, so a quote mark in chat can't break it.
- If the editor can't find System.Net.Http or Newtonsoft.Json, add them on its References tab.
- A wrong key, a shut door or Frameling being closed show up in Streamer.bot's log as a Frameling warning, and stay quiet in chat. A refused vote, guess or prompt answers the viewer with Frameling's own sentence, like "No vote is running right now." Delete the `SendMessage` line if you would rather chat stayed quiet.
- Made a new key in Frameling? Paste it into the code.
- Streamer.bot and Frameling have to be on the same computer.
- Checked against Streamer.bot v1.0.7, August 2026.