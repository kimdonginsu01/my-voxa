# Voxa for macOS (Rust / Tauri fork)

**Hold a key. Speak. Let go.** Clean text lands wherever your cursor is.

This fork of [bennettc1213/voxa](https://github.com/bennettc1213/voxa) rebuilds the app on Tauri 2. Everything native is written in Rust: the talk key, recording, Groq, the keychain and pasting. The page only draws the interface. The app is about 8 MB, where the Electron build was about 200 MB.

## What changed from the original

- **macOS first.** Hold-to-talk works from any app through a pass-through event tap. Recording uses CoreAudio (cpal), and pasting uses the clipboard plus Cmd+V.
- **Vietnamese and accuracy.**
  - Vietnamese is in the language list.
  - The default model is `whisper-large-v3`, the most accurate one.
  - AI clean-up keeps the speaker's language and never translates.
- **More free dictations.** Groq counts each model's quota on its own, at 100 requests a day each. When `whisper-large-v3` runs out, Voxa switches to `whisper-large-v3-turbo`. When both run out, or you are offline, it can fall back to local whisper.cpp.
- **Security.**
  - The page can no longer run shell commands or touch arbitrary files. It can only call a short list of named Rust commands.
  - The Groq key lives in the macOS keychain. It is never written to a file, never shown to the page, and never placed on a command line. A plain-text key from Voxa 1.x is moved into the keychain automatically.
  - Text reaches other apps only through the clipboard, never through a shell or AppleScript.
  - Local whisper runs a fixed binary with fixed arguments, without a shell.
  - The settings folder `~/.voxa` is readable only by you (mode 0700, files 0600).
  - A strict CSP is in place, and the page makes no network requests. Google Fonts was removed.
- **Not in this build:** Windows support and the on-screen recording pill. On macOS the menu bar title shows `● Rec` while recording.

## Setup

1. Open `Voxa_2.0.0_aarch64.dmg` and drag Voxa to Applications. The app is not signed, so the first time, right-click it and choose **Open**.
2. Allow **Accessibility** when Voxa asks (System Settings → Privacy & Security → Accessibility). Voxa needs it to hear the talk key in other apps and to paste.
3. Allow the **Microphone** on your first dictation.
4. Paste your free Groq key in Settings. Get one at [console.groq.com/keys](https://console.groq.com/keys).
5. Hold **Left Ctrl + Left Option**, speak, and let go. You can change the key in Settings.

Optional local fallback:

```
brew install whisper-cpp
curl -L --create-dirs -o ~/.voxa/models/ggml-large-v3-turbo.bin \
  https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-large-v3-turbo.bin
```

## Build

You need Rust (stable), Node 20+ and the Xcode command line tools.

```
npm install
npm run dev     # run from source
npm test        # renderer tests (jsdom) + Rust unit tests
npm run build   # src-tauri/target/release/bundle/{macos,dmg}
```

`npm run build` uses Apple clang and strips local paths, so your username and home folder never end up in the app. It fails if any are found.

Live Groq check, which uses one request:
`VOXA_GROQ_KEY_FILE=<file with key> VOXA_WAV=<16 kHz wav> cargo test --manifest-path src-tauri/Cargo.toml live_groq -- --ignored --nocapture`
