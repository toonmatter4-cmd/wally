# Wally: product spec (v2)

## 1. Goal
Sally (Android phone mirroring) and Tally (AI meeting copilot) in **one** floating overlay, usable **with the mouse alone** while presenting with papers in hand.

- Users: the author and co-workers, including non-technical sales staff
- Platform: Windows 11 x64; phones: Android 11+
- Stack: Tauri v2, Rust, plain HTML/CSS/JS. Pin exact dependency versions and commit lockfiles.
- Licence: MIT. New GitHub repo named `wally`
- Identifier `dev.wally.overlay`, default Tauri logo, English only
- No import of Sally or Tally settings

Source code to port from: `reference/sally` and `reference/tally`.

## 2. Window
- Always on top. No taskbar or Alt+Tab entry. Never takes keyboard focus, except the question box and Settings.
- Hidden from screen capture (`WDA_EXCLUDEFROMCAPTURE`). This includes every popup (the only exception is the tray right-click menu below). Do not use native `<select>` menus or `title` tooltips in the overlay; build them inside the page and verify they are hidden.
- **Click-through:** clicks and wheel pass to the app behind, except on:
  - top bar and side bar
  - resize edges and corners
  - answer scrollbar, Copy buttons, "Heard" toggle, "Show history"
  - question box and Send
  - any open Wally menu
  - the collapsed pill
  - the phone picture, only while Control phone is on
- Drag by the top bar. Resize from all edges and corners, with a minimum size.
- Size and position are remembered separately for Phone and AI.
- **See-through / Solid** toggle. Solid mode has a 100% opaque background; the opacity slider applies to See-through mode. Empty space is click-through in both modes.
- Sliders: background opacity and text size.
- Works at Windows display scaling 100%, 125% and 150%.
- Tray icon: left-click restores Wally directly. Right-click shows the normal Windows menu (Show, Settings, Quit), which may be visible in a screen share. This is the one exception to "every popup is hidden".
- `Ctrl+Alt+I` restores Wally after Hide or Panic without taking focus or restarting anything (same as left-clicking the tray icon).

## 3. Top bar, side bar, collapse
**Top bar:** drag area, `Phone` | `AI` tabs, See-through, small `▾` Display panel button (See-through / Solid, opacity slider, text size slider, side bar left/right), Collapse, Settings, Hide, Panic.
- Only the top bar extra options and side bar buttons hide by default and appear on hover (both can be set to Always visible in Settings → General). Tabs, the Meeting indicator and Panic stay visible.
- Switching tabs never disconnects the phone or cancels an AI request.

**Side bar:** left or right (user's choice). The user picks which buttons appear, separately for each tab. No button may be cut off when the window is small.

| Tab | Shown by default | Can be added |
|---|---|---|
| AI | Meeting on/off, Listen, See, See phone, Retry | Clear history, New topic |
| Phone | Start/Stop, Freeze, Scroll up, Scroll down, Control phone | Fast/Clear, Scroll left, Scroll right, See phone |

Cancel appears automatically while an AI request is running.

**Collapse:** a small draggable pill with the current tab, Meeting indicator, Expand and Panic. It remembers its own position. Collapsing stops nothing.

**Hide:** hides the window only. Phone and Meeting keep running.

## 4. Phone tab
- USB or Wi-Fi. Port Sally's scrcpy v5.2 client, including the server checksum check.
- The installer includes what is needed (`adb.exe`, its DLLs, `scrcpy-server`). Users download nothing else.
- Wi-Fi pairing is in Settings.
- Phone picker when more than one phone is connected. Auto-reconnect as in Sally.
- Portrait and landscape; resize freely and the picture keeps its proportions (re-fits when the phone rotates). Minimize empty space around the phone picture; any empty margins are click-through.
- Separate **Phone picture opacity** control (`20–100%`) dims only the phone picture while keeping buttons crisp.
- **Control phone is off at every start, and turns off after every reconnect or quality restart.** Off: clicks on the picture go to the app behind. On: tap, swipe and wheel go to the phone.
- Any held touch is released automatically on release outside the picture, Control off, rotation, Freeze, Hide, Collapse, tab switch, Panic, and Quit. On disconnect, touch state is cleared.
- Scroll buttons work whether Control phone is on or off.
- Freeze stays on when switching tabs. **While frozen, no tap, swipe or wheel goes to the phone, and clicks on the picture pass through.**
- **If the phone disconnects or starts reconnecting, the picture on screen is cleared and Freeze turns off**, so what you see always matches what `See phone` can send.
- **Fast / Clear** quick toggle switches between Fast and Clear only; Balanced stays in Settings.
- From Sally: auto-invert of bright screens, dark cutoff, backing strength, edge trim, quality modes (quality mode changes apply immediately while mirroring).
- No phone audio. No keyboard typing to the phone. Phone clipboard is never synced with the laptop.

## 5. AI tab
- **Meeting on/off:** buffers system audio in memory. A visible indicator shows while buffering. Off wipes the buffer. If the laptop sleeps with Meeting on, Meeting turns off automatically and wipes the audio buffer. The microphone is never opened.
- **Listen:** answers from the last 45 seconds (setting: 15 to 120). If Meeting is off, say so.
- **See:** captures the whole monitor under the mouse cursor.
- **See phone:** sends the current phone picture (the frozen one if frozen) to the vision model, then switches to the AI tab. If no phone is connected, say so.
- **Question box:** single-line. Clicking it takes focus. Send or Enter sends and returns focus to the previous app; Esc returns focus; clicking another window leaves focus there and only turns no-focus back on.
- **Retry**, **Cancel**.
- **Follow-ups:** off by default. When enabled in Settings, include the last 3 questions and answers; **New topic** and Panic reset this.
- **History:** scrollable, each answer has Copy (uses Windows clipboard from Rust and never takes focus). Memory only. Cleared by Quit or Clear history.
- From Tally: web search (Auto / Always / Never) with sources shown as addresses with a Copy link button (never opens a browser), "Heard" line, Groq with optional Gemini fallback, multiple keys, model picker, clear error messages.
- **Profiles:** add, rename, duplicate, delete and edit every field Tally has.

## 6. Panic
Top bar button and `Ctrl+Alt+B`. It must work from every state and never wait on the network or phone.

1. Hide the window, return focus if the question box had it, close Settings, and discard any unsaved text in Settings.
2. Stop Meeting mode, stop audio capture, and wipe the buffer inside the single Panic function (proven by a test).
3. Cancel any AI request. Discard the partial answer and ignore late results.
4. Clear the question box, "Heard" text, Retry input and any held screenshot.
5. Disconnect the phone; release any held touch; clear the picture and held frame; turn Control off.
6. Reset the follow-up context. Keep completed answers in memory, **collapsed** until "Show history" is clicked.

Restore from the tray or press `Ctrl+Alt+I`. Wally comes back in the state it was in before Panic (pill or window). **Nothing restarts automatically.** Do not port Sally's reconnect-after-panic behaviour.

## 7. Settings and first run
- Wizard: privacy note, choose features (Phone, AI), then only the steps for those: Groq key (Gemini optional) with Save & Test, phone setup, Zoom setting, pre-meeting check.
- Keys are stored in Windows Credential Manager.
- Settings: keys, models, profiles, display, audio, phone, side bar buttons, hotkeys, pre-meeting check, logs, about.
- Hotkeys: only Panic (`Ctrl+Alt+B`) and Show (`Ctrl+Alt+I`) are on by default. All others are optional and editable. Warn if a hotkey cannot be registered.
- Settings window is also hidden from capture.
- Update check: notify only, using the `wally` repo's releases.

## 8. Privacy (also in README)
- Audio and screenshots are never saved to disk, but are sent to the configured AI provider.
- Logs never contain keys, pairing codes, audio, images, transcripts, questions, answers or profile text.
- Free tiers may use your data. Check the terms and company policy.
- Get consent where required before capturing other people's audio.
- Do not use in interviews or exams that forbid assistance.
- Say "hidden in the screen-share setups we tested", never "invisible". Use Extend, never Duplicate, for a second screen or projector. The mouse pointer can still appear in a share.

## 9. Build order
0. **Prototype:** one window that resizes, is click-through outside a bar, never takes focus (except a test text box that takes focus on click, returns focus to the previous app on Enter or Esc, and leaves focus alone if you click another window), and is hidden from capture. Stop if this fails.
1. Window shell: top bar, tabs, side bar, collapse, sliders, tray, Panic.
2. AI tab, ported from Tally, plus question box and history (split into 2A and 2B, each tested and committed separately):
   - **2A:** small real Settings window (Groq and Gemini keys with Save & Test, editable models, Follow-ups, web search mode, active profile — no native dropdowns, hidden from capture), single-line question box, See, Retry, Cancel, history, Copy & Copy link (Windows clipboard from Rust, no focus stealing), follow-ups, and Panic for all of these (closes Settings and discards unsaved text).
   - **2B:** Meeting, Listen, Heard, the audio buffer, and Panic wiping it.
3. Phone tab, ported from Sally.
4. See phone.
5. Settings, wizard, optional hotkeys.
6. CI, installer (per-user, no admin), `SHA256SUMS.txt`, README.

Panic is extended and re-tested in steps 2, 3 and 4.

**Later (v1.1), do not build now:** Split view, typing to the phone, region capture.

## 10. Done when
- Every daily action works by mouse alone.
- A click on an empty area advances a slide behind Wally.
- Resizing works on both tabs, and taps land correctly at 100% and 150% scaling, portrait and landscape.
- Clicking Wally buttons during a slideshow does not take focus from it.
- Panic completes all six steps, including during a request.
- Window, menus and Settings are hidden in Google Meet and Zoom, checked from a second device.
- Installs on a clean Windows 11 laptop with no other downloads (WebView2 aside).
- No forbidden data in files or logs.
