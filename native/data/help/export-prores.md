**ProRes video** makes a high quality `.mov` that video editors love: it keeps a **see-through background** (tick **Transparent background**), so your animation can sit on top of live footage.

It uses Apple ProRes 4444, which keeps colours and soft edges very close to the original. The files are big; that's normal for editing.

## It needs FFmpeg

Frameling makes ProRes with **FFmpeg**, a free video tool, if it is on your computer. When it isn't, the card says so.

- **Windows:** download a build from ffmpeg.org, unzip it to `C:\ffmpeg`, so `C:\ffmpeg\bin\ffmpeg.exe` exists.
- **macOS:** install Homebrew, then run `brew install ffmpeg`.
- **Linux:** install the `ffmpeg` package (for example `sudo apt install ffmpeg`).

Then open Export again. Frameling also looks wherever the `FRAMELING_FFMPEG` setting points.

ProRes isn't in the web version, since a browser can't run FFmpeg. Use WebM there for a see-through video.