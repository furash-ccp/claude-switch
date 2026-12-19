# Claude Switch

A small Windows app for switching between Claude Code accounts. One portable `.exe`, no installer.

This is an unofficial tool. It is not made or endorsed by Anthropic.

## Use

Run `ClaudeSwitch.exe`. Put the file anywhere.

- **Launch Claude** opens a console with the selected profile, in the "Start in folder" directory.
- **Add and log in** / **Log in again** run `claude auth login`. With the private-window box ticked, the login page opens in a private window of your default browser, so you can pick a different account.
- **Log out** runs `claude auth logout` for the profile.
- **Set as default** (★) sets the user variable `CLAUDE_CONFIG_DIR`, which `claude` uses in new terminals.
- **Delete profile** removes that profile's folder. Close Claude windows that use the profile first.

## Requirements

- Windows 10/11 x64
- Microsoft Edge WebView2 Runtime (included in Windows 11)
- Claude Code (`claude` in PATH)

## How it works

Claude Code reads its config, login and history from the folder in `CLAUDE_CONFIG_DIR`.

| Profile | Config folder | `CLAUDE_CONFIG_DIR` |
|---|---|---|
| `default` | `%USERPROFILE%\.claude` | unset |
| `<name>` | `%USERPROFILE%\.claude-profiles\<name>` | that folder |

Chat history is shared: a new profile's `projects` folder is a junction to `%USERPROFILE%\.claude\projects`, so chats stay available whichever profile is the default. Logins and settings stay separate. Deleting a profile removes the junction, never the shared history. Profiles made with 1.0.0 keep their own `projects` folder.

Account e-mail and organization are read from each profile's `.claude.json`. Credentials are only ever touched by `claude auth login` / `logout`.

Files the app writes:

- `%USERPROFILE%\.claude-profiles\` — profiles and `switch-gui.json` (settings)
- `%TEMP%\claude-switch\` — launcher scripts and the debug log
- `%LOCALAPPDATA%\local.claudeswitch.app\` — WebView2 cache

`ClaudeSwitch.exe --debug` writes spawned command lines to `%TEMP%\claude-switch\log.txt`.

## Build

Needs Rust with the MSVC toolchain, Visual Studio Build Tools, and the Tauri CLI (`cargo install tauri-cli`).

```powershell
.\build.ps1
```

This produces `ClaudeSwitch.exe` and `release\ClaudeSwitch-<version>-portable-win-x64.zip`. The MSVC target is required: the GNU target links `WebView2Loader.dll` dynamically, which breaks the single-file build.

Source: `src-tauri\src\main.rs` (Rust backend), `ui\index.html` (interface).
