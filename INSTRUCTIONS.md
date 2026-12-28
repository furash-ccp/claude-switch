# Claude Switch: user guide

Claude Switch switches between accounts in Claude Code on Windows. For example a personal and a work account: each has its own login, and the chat history is shared.

This is an unofficial tool. It is not made by Anthropic.

## Before you start

- Windows 10 or 11, 64-bit.
- Claude Code installed: the `claude` command must work in a terminal. To check, open a terminal and type `claude --version`.
- Microsoft Edge WebView2 Runtime. Windows 11 has it. Windows 10 usually has it too; if the program window does not open, install it from the Microsoft site (search for "WebView2 Runtime Evergreen").

## Install

1. Unzip the archive into any folder, for example `C:\Tools\ClaudeSwitch`.
2. Run `ClaudeSwitch.exe`. There is no installer; it is a single file.
3. On the first run Windows may show a blue "Windows protected your PC" window, because the file is not code-signed. Click "More info", then "Run anyway".

A shortcut is handy: right-click `ClaudeSwitch.exe`, "Send to", "Desktop (create shortcut)".

## What you see

A window with a list of profiles. A profile is one login to Claude Code.

- The list already has a `default` profile. That is your current Claude Code login, the one you used before installing. Nothing happens to it.
- The columns show the profile name, the account e-mail and the organization. With no login, the e-mail column says "not logged in".
- The star ★ marks the default profile. The `claude` command in ordinary terminals uses it.

## Add a second account

1. In the "New account" box at the bottom, type a profile name, for example `work`. Latin letters, digits, `-` and `_` are allowed.
2. Leave "Open login in a private ... window" ticked. It opens the login page in a private browser window. Without it, the browser silently uses the account you are already signed in to on claude.ai, and the second profile gets the same account as the first.
3. Click "Add and log in".
4. A terminal window and a private browser window open. In the browser, sign in to the second account and approve access.
5. Go back to the terminal. When it reports a successful login, press any key: the window closes.
6. In Claude Switch the new profile now shows the second account's e-mail. If it does not, click the program window: the list refreshes when the window gets focus.

If the box is greyed out and says "Private-window login is not available", the program does not know your default browser. In that case, after clicking "Add and log in", do not approve the login in the tab that opens. The terminal prints a line "If the browser didn't open, visit: ...". Copy that link and open it in a private window yourself.

## Everyday use

**Start Claude Code with an account.** Select a profile and click "Launch Claude", or double-click the row. A terminal opens in which `claude` runs under that account. The "Start in folder" box at the bottom sets the folder it starts in.

This way you can keep two terminals open at once: one on the personal account, one on the work account.

**Make an account the main one.** Select a profile and click "Set as default". The star moves to it. From now on the `claude` command in any new terminal, in VS Code and in other programs uses that account.

Important: the switch only affects what you start after it. Terminals, editors and the Claude app that are already open keep the old account until you restart them.

**Log in again.** "Log in again" repeats the login for the selected profile. Use it when the login has expired or you want a different account in the profile.

**Log out.** "Log out" signs out of the account in the selected profile. The profile itself stays.

**Open the profile folder.** "Open profile folder" opens the profile's settings folder in Explorer.

**Delete a profile.** "Delete profile" removes the profile's login and settings. First close the Claude terminals started with that profile, otherwise the program refuses to delete it. The `default` profile cannot be deleted. The shared chat history stays.

## What profiles share and what they keep apart

| | Shared or separate |
|---|---|
| Login (account) | separate |
| Chat history | shared |
| Settings (`settings.json`) | separate |
| Personal instructions (`CLAUDE.md` in the profile folder) | separate |
| Plugins, skills, MCP servers | separate |

A new profile starts empty: it has none of your settings, skills or MCP servers from `default`. If you want them in the second account too, copy the files you need by hand. The `default` folder is `%USERPROFILE%\.claude`; the folder of a profile named `work` is `%USERPROFILE%\.claude-profiles\work`. Do not copy `.credentials.json`: it holds the login.

The history is shared because the `projects` folder of a new profile is a link to `%USERPROFILE%\.claude\projects`. That is why chats do not go missing when you change the main account.

The program switches Claude Code only. It does not change the login of the Claude app for Windows or of claude.ai.

## If something goes wrong

**"The 'claude' command was not found in PATH".** Claude Code is not installed, or was installed after the program started. Install it and restart Claude Switch.

**The second profile got the same account as the first.** The login went through an ordinary browser window. Select the profile, click "Log in again" with the private-window box ticked, and sign in with the right account.

**A warning about ANTHROPIC_API_KEY at the bottom of the window.** A variable with an API key is set on the computer. Claude Code uses it instead of any profile's login, so switching has no effect. Remove the variable if you want to work with an account login.

**After "Set as default" the terminal still shows the old account.** The terminal was open before the switch. Close it and open a new one.

**You need to see what exactly gets started.** Run `ClaudeSwitch.exe --debug`. The launch commands are written to `%TEMP%\claude-switch\log.txt`.

## Upgrading from version 1.0.0

Profiles made with 1.0.0 keep their history apart, and the new version does not convert them. Because of that, some chats stop opening when you change the main account. To merge the history, close every Claude window and run these in PowerShell one after another (replace `work` with your profile's name):

```powershell
robocopy "$env:USERPROFILE\.claude-profiles\work\projects" "$env:USERPROFILE\.claude\projects" /E /XC /XN /XO /XJ /R:0 /W:0
```

```powershell
Rename-Item "$env:USERPROFILE\.claude-profiles\work\projects" "projects.bak"
```

```powershell
New-Item -ItemType Junction -Path "$env:USERPROFILE\.claude-profiles\work\projects" -Target "$env:USERPROFILE\.claude\projects"
```

The first command copies into the shared folder only the chats that are not there yet, and overwrites nothing. The second renames the old folder into a backup. The third puts a link in its place. Once you have checked that your chats are there, you can delete the `projects.bak` folder.

## Removing the program

1. If the star is not on `default`, first select `default` and click "Set as default". Otherwise, after removal, the `claude` command will look for its settings in a folder that no longer exists.
2. Delete `ClaudeSwitch.exe`.
3. Optionally delete the program's data:
   - `%USERPROFILE%\.claude-profiles` (the extra profiles: their logins and settings)
   - `%TEMP%\claude-switch`
   - `%LOCALAPPDATA%\local.claudeswitch.app`

The `%USERPROFILE%\.claude` folder is your regular Claude Code together with the shared chat history. Do not delete it.
