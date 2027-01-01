# Third-Party Notices

Wally uses external tools from the pinned **Genymobile scrcpy v5.2** Windows release archive for Android phone mirroring. These binaries are **not** committed to Git.

## scrcpy-server (v5.2)

- **Upstream:** https://github.com/Genymobile/scrcpy/releases/tag/v5.2
- **Pinned SHA-256 (`scrcpy-server`):** `24c077cb675b72adfa759e9d46a561585201a999fba172e196de85c71aae7e56`
  (verified against the official Genymobile scrcpy v5.2 release)
- **Licence:** Apache License 2.0 (see `LICENSE.txt` in the official scrcpy release archive, or https://www.apache.org/licenses/LICENSE-2.0)

## Android Debug Bridge (`adb.exe`, `AdbWinApi.dll`, `AdbWinUsbApi.dll`)

- **Important licence distinction:**
  - The **AOSP source code** for `adb` is licensed under the **Apache License 2.0**.
  - However, Google's **precompiled Windows binaries** (`adb.exe`, `AdbWinApi.dll`, `AdbWinUsbApi.dll`) distributed in Android SDK Platform-Tools — and bundled inside `scrcpy-win64-v5.2.zip` — are governed by the **Android Software Development Kit (SDK) License Agreement**, **not** standalone Apache License 2.0.
  - Because the Android SDK License Agreement restricts use and third-party redistribution of Google's precompiled binaries, bundling those exact binaries inside a public Wally installer requires legal review (or downloading Platform-Tools directly from Google on first run with user notice, or building `adb` from AOSP source under Apache 2.0).
- **Development setup:** For local development, Wally loads `adb.exe`, `AdbWinApi.dll`, `AdbWinUsbApi.dll`, and `scrcpy-server` only from `src-tauri/resources/scrcpy/` (gitignored).
