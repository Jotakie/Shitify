# Shitify 🎧

The Spotify desktop app was eating 25% of my CPU and 2 GB of RAM just to play music in the background, so I made this.

It's a tiny Rust app (~600 KB) that opens the regular Spotify web player in its own lightweight window. Works with **free accounts**, same Spotify as always (ads included), just way lighter.

![Shitify screenshot](docs/screenshot.png)

## What you get

- ~1% CPU while playing, less when minimized
- Own window + taskbar icon, stays logged in
- Mouse button 5 / media keys play/pause even when it's not focused
- Throttles itself in the background, stops rendering when minimized

## Run it

Needs Windows 10/11 (WebView2 is already there) and [Rust](https://rustup.rs).

```
cargo build --release
target\release\shitify.exe
```

`--no-gpu` uses a bit less RAM but loads a bit slower.

---

Not affiliated with Spotify in any way. It just loads open.spotify.com, nothing is modded, bypassed or blocked.

#rust #spotify #webview2 #windows #lightweight #musicplayer #desktopapp
