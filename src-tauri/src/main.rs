// Claude Switch: switch between Claude Code accounts (Tauri + Rust, Windows).
//
// Profiles:
//   default -> ~\.claude                 (CLAUDE_CONFIG_DIR unset)
//   <name>  -> ~\.claude-profiles\<name> (CLAUDE_CONFIG_DIR = that folder)
//
// Build: cargo tauri build --no-bundle   (from the project root)
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use serde::Serialize;
use serde_json::{Map, Value};
use std::ffi::OsStr;
use std::io::Write;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;
use std::{env, fs, ptr};
use tauri::Emitter;
use tauri_plugin_dialog::DialogExt;
use winreg::enums::{RegType, HKEY_CLASSES_ROOT, HKEY_CURRENT_USER, KEY_READ, KEY_WRITE};
use winreg::RegKey;

const DEFAULT: &str = "default";
const ENV_VAR: &str = "CLAUDE_CONFIG_DIR";
/// Set in the login launcher so that this exe, called by Claude Code as $BROWSER,
/// opens the login URL in a private window.
const HELPER_VAR: &str = "CLAUDE_SWITCH_OPEN";

// ---------- paths ----------

fn home() -> PathBuf {
    PathBuf::from(env::var_os("USERPROFILE").unwrap_or_default())
}
fn root() -> PathBuf {
    home().join(".claude-profiles")
}
fn settings_file() -> PathBuf {
    root().join("switch-gui.json")
}
fn temp_dir() -> PathBuf {
    env::temp_dir().join("claude-switch")
}
fn profile_dir(name: &str) -> Option<PathBuf> {
    (name != DEFAULT).then(|| root().join(name))
}

fn wide(s: impl AsRef<OsStr>) -> Vec<u16> {
    s.as_ref().encode_wide().chain(Some(0)).collect()
}

// ---------- debug log (--debug or CLAUDE_SWITCH_DEBUG=1) ----------

fn debug_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| env::args().any(|a| a == "--debug") || env::var_os("CLAUDE_SWITCH_DEBUG").is_some())
}

fn log(msg: &str) {
    if !debug_on() {
        return;
    }
    let _ = fs::create_dir_all(temp_dir());
    if let Ok(mut f) = fs::OpenOptions::new().create(true).append(true).open(temp_dir().join("log.txt")) {
        let _ = writeln!(f, "[pid {}] {}", std::process::id(), msg);
    }
}

// ---------- profiles ----------

fn profiles() -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(root())
        .map(|rd| {
            rd.flatten()
                .filter(|e| e.file_type().map(|t| t.is_dir()).unwrap_or(false))
                .filter_map(|e| e.file_name().into_string().ok())
                .filter(|n| !n.starts_with('.'))
                .collect()
        })
        .unwrap_or_default();
    names.sort_by_key(|n| n.to_lowercase());
    names.insert(0, DEFAULT.to_string());
    names
}

fn known(name: &str) -> Result<(), String> {
    if profiles().iter().any(|p| p == name) {
        Ok(())
    } else {
        Err(format!("Profile \"{name}\" does not exist any more."))
    }
}

fn read_json(path: &Path) -> Option<Value> {
    let text = fs::read_to_string(path).ok()?;
    serde_json::from_str(text.trim_start_matches('\u{feff}')).ok()
}

/// (e-mail, organization) from the profile's .claude.json; Claude is never launched for this.
fn profile_info(name: &str) -> (String, String) {
    let file = match profile_dir(name) {
        Some(d) => d.join(".claude.json"),
        None => home().join(".claude.json"),
    };
    let Some(v) = read_json(&file) else { return Default::default() };
    let get = |k: &str| v["oauthAccount"][k].as_str().unwrap_or("").to_string();
    (get("emailAddress"), get("organizationName"))
}

// ---------- user env var CLAUDE_CONFIG_DIR (HKCU\Environment) ----------

fn expand_env(s: &str) -> String {
    use windows_sys::Win32::System::Environment::ExpandEnvironmentStringsW;
    let src = wide(s);
    let mut out = vec![0u16; 2048];
    let n = unsafe { ExpandEnvironmentStringsW(src.as_ptr(), out.as_mut_ptr(), out.len() as u32) } as usize;
    if n == 0 || n > out.len() {
        return s.to_string();
    }
    String::from_utf16_lossy(&out[..n - 1])
}

fn user_env_get() -> String {
    let Ok(key) = RegKey::predef(HKEY_CURRENT_USER).open_subkey_with_flags("Environment", KEY_READ) else {
        return String::new();
    };
    let Ok(raw) = key.get_raw_value(ENV_VAR) else { return String::new() };
    let w: Vec<u16> = raw
        .bytes
        .chunks_exact(2)
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .take_while(|&c| c != 0)
        .collect();
    let s = String::from_utf16_lossy(&w);
    if raw.vtype == RegType::REG_EXPAND_SZ {
        expand_env(&s)
    } else {
        s
    }
}

/// `None` deletes the value. Broadcasts WM_SETTINGCHANGE "Environment" afterwards.
fn user_env_set(value: Option<&Path>) -> Result<(), String> {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        SendMessageTimeoutW, HWND_BROADCAST, SMTO_ABORTIFHUNG, WM_SETTINGCHANGE,
    };
    let key = RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey_with_flags("Environment", KEY_READ | KEY_WRITE)
        .map_err(|e| e.to_string())?;
    match value {
        Some(dir) => key.set_value(ENV_VAR, &dir.as_os_str()).map_err(|e| e.to_string())?,
        None => match key.delete_value(ENV_VAR) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.to_string()),
            _ => {}
        },
    }
    let what = wide("Environment");
    let mut res = 0usize;
    unsafe {
        SendMessageTimeoutW(HWND_BROADCAST, WM_SETTINGCHANGE, 0, what.as_ptr() as isize, SMTO_ABORTIFHUNG, 2000, &mut res);
    }
    log(&format!("user env {ENV_VAR} = {value:?}"));
    Ok(())
}

fn norm(p: &str) -> String {
    p.trim().trim_end_matches(['\\', '/']).replace('/', "\\").to_lowercase()
}

/// Which profile the user-level variable points at. `None` = it points somewhere unknown.
fn default_profile() -> Option<String> {
    let v = user_env_get();
    if v.trim().is_empty() {
        return Some(DEFAULT.to_string());
    }
    let want = norm(&v);
    profiles()
        .into_iter()
        .find(|p| profile_dir(p).is_some_and(|d| norm(&d.to_string_lossy()) == want))
}

// ---------- settings (~\.claude-profiles\switch-gui.json, shared with older versions) ----------

fn load_settings() -> Map<String, Value> {
    match read_json(&settings_file()) {
        Some(Value::Object(m)) => m,
        _ => Map::new(),
    }
}

fn save_settings(m: &Map<String, Value>) {
    let _ = fs::create_dir_all(root());
    if let Ok(text) = serde_json::to_string_pretty(m) {
        let _ = fs::write(settings_file(), text);
    }
}

fn setting_work_dir(m: &Map<String, Value>) -> String {
    match m.get("WorkDir").and_then(Value::as_str) {
        Some(s) if !s.trim().is_empty() => s.to_string(),
        _ => home().to_string_lossy().into_owned(),
    }
}

fn store_work_dir(dir: &str) {
    let mut m = load_settings();
    m.insert("WorkDir".into(), Value::String(dir.trim().to_string()));
    save_settings(&m);
}

// ---------- default browser / private window ----------

struct Browser {
    exe: PathBuf,
    flag: &'static str,
    name: &'static str,
}

fn exe_from_command(cmd: &str) -> Option<PathBuf> {
    let cmd = cmd.trim();
    if let Some(rest) = cmd.strip_prefix('"') {
        return rest.split('"').next().map(PathBuf::from);
    }
    let end = cmd.to_lowercase().find(".exe")? + 4;
    Some(PathBuf::from(&cmd[..end]))
}

/// The default https handler, if it is a browser whose private-window switch we know.
fn private_browser() -> Option<Browser> {
    let prog_id: String = RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(r"Software\Microsoft\Windows\Shell\Associations\UrlAssociations\https\UserChoice")
        .ok()?
        .get_value("ProgId")
        .ok()?;
    let command: String = RegKey::predef(HKEY_CLASSES_ROOT)
        .open_subkey(format!(r"{prog_id}\shell\open\command"))
        .ok()?
        .get_value("")
        .ok()?;
    let exe = exe_from_command(&expand_env(&command))?;
    let file = exe.file_name()?.to_string_lossy().to_lowercase();
    let (flag, name) = match file.as_str() {
        "firefox.exe" => ("-private-window", "Firefox"),
        "librewolf.exe" => ("-private-window", "LibreWolf"),
        "zen.exe" => ("-private-window", "Zen"),
        "msedge.exe" => ("--inprivate", "Edge"),
        "chrome.exe" => ("--incognito", "Chrome"),
        "brave.exe" => ("--incognito", "Brave"),
        "vivaldi.exe" => ("--incognito", "Vivaldi"),
        "chromium.exe" => ("--incognito", "Chromium"),
        "opera.exe" => ("--private", "Opera"),
        _ => return None,
    };
    exe.is_file().then_some(Browser { exe, flag, name })
}

/// Browser-helper mode: Claude Code runs `$BROWSER <url>`; the login launcher points BROWSER
/// at this exe. Returns true if the call was handled (the GUI must not start).
fn browser_helper() -> bool {
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    if env::var(HELPER_VAR).ok().as_deref() != Some("private") {
        return false;
    }
    let Some(url) = env::args().nth(1).filter(|u| u.starts_with("https://") || u.starts_with("http://localhost")) else {
        return false;
    };
    if let Some(b) = private_browser() {
        log(&format!("helper: {} {} <login url>", b.exe.display(), b.flag));
        if Command::new(&b.exe).arg(b.flag).arg(&url).spawn().is_ok() {
            return true;
        }
    }
    log("helper: no private-capable browser, opening normally");
    let (verb, target) = (wide("open"), wide(&url));
    unsafe { ShellExecuteW(ptr::null_mut(), verb.as_ptr(), target.as_ptr(), ptr::null(), ptr::null(), 1) };
    true
}

// ---------- launching a console with the right profile ----------

fn find_claude() -> Option<PathBuf> {
    let path = env::var_os("PATH")?;
    env::split_paths(&path)
        .flat_map(|d| ["claude.exe", "claude.cmd", "claude.bat", "claude.com"].map(|f| d.join(f)))
        .find(|p| p.is_file())
}

/// Escape a value for use inside `set "NAME=value"` in a batch file.
fn bat(s: &str) -> String {
    s.replace('%', "%%")
}

/// Start `cmd.exe` in its own console. CreateProcessW is called directly, with no
/// STARTF_USESTDHANDLES and no handle inheritance: the child must get the new console's
/// own stdin/stdout. (A process-spawning helper that hands the child NUL handles makes
/// `cmd /k` read EOF and exit at once, and leaves Claude without a TTY.)
fn spawn_console(cmdline: &str, cwd: &Path) -> Result<(), String> {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{
        CreateProcessW, CREATE_NEW_CONSOLE, CREATE_UNICODE_ENVIRONMENT, PROCESS_INFORMATION, STARTUPINFOW,
    };
    let comspec = env::var_os("ComSpec")
        .map(PathBuf::from)
        .filter(|p| p.is_file())
        .unwrap_or_else(|| PathBuf::from(r"C:\Windows\System32\cmd.exe"));
    let app = wide(&comspec);
    let mut cl = wide(cmdline);
    let dir = wide(cwd);
    let mut si: STARTUPINFOW = unsafe { std::mem::zeroed() };
    si.cb = std::mem::size_of::<STARTUPINFOW>() as u32;
    let mut pi: PROCESS_INFORMATION = unsafe { std::mem::zeroed() };
    log(&format!("CreateProcess: {cmdline}   (cwd {})", cwd.display()));
    let ok = unsafe {
        CreateProcessW(
            app.as_ptr(),
            cl.as_mut_ptr(),
            ptr::null(),
            ptr::null(),
            0,
            CREATE_NEW_CONSOLE | CREATE_UNICODE_ENVIRONMENT,
            ptr::null(),
            dir.as_ptr(),
            &si,
            &mut pi,
        )
    };
    if ok == 0 {
        let e = std::io::Error::last_os_error();
        log(&format!("CreateProcess failed: {e}"));
        return Err(format!("Could not open a terminal:\n{e}"));
    }
    unsafe {
        CloseHandle(pi.hThread);
        CloseHandle(pi.hProcess);
    }
    Ok(())
}

struct Launch<'a> {
    profile: &'a str,
    command: &'a str,
    /// true: `cmd /c` + pause (login/logout). false: `cmd /k`, the window stays a shell.
    close_after: bool,
    private_browser: bool,
    work_dir: &'a str,
}

fn start_in_terminal(l: Launch) -> Result<(), String> {
    known(l.profile)?;
    if find_claude().is_none() {
        return Err("The 'claude' command was not found in PATH.\n\nInstall Claude Code, or restart Claude Switch after installing it.".into());
    }
    let tmp = temp_dir();
    fs::create_dir_all(&tmp).map_err(|e| format!("Could not prepare the launch:\n{e}"))?;

    let mut lines = vec![
        "@echo off".to_string(),
        "chcp 65001 >nul".to_string(),
        format!("title Claude - {}", l.profile),
    ];
    let mut command = l.command.to_string();
    match profile_dir(l.profile) {
        Some(d) => {
            let d = d.to_string_lossy();
            lines.push(format!("set \"{ENV_VAR}={}\"", bat(&d)));
            // Handle 9 keeps a lock file open while the command runs, so "Delete profile"
            // fails cleanly while Claude is still running with this profile.
            command.push_str(&format!(" 9>\"{}\\.switch-lock\"", bat(&d)));
        }
        None => lines.push(format!("set \"{ENV_VAR}=\"")),
    }
    if l.private_browser {
        if let Ok(me) = env::current_exe() {
            lines.push(format!("set \"BROWSER={}\"", bat(&me.to_string_lossy())));
            lines.push(format!("set \"{HELPER_VAR}=private\""));
            if debug_on() {
                lines.push("set \"CLAUDE_SWITCH_DEBUG=1\"".to_string());
            }
        }
    }
    lines.extend(
        [
            &format!("echo Claude Switch: profile {}", l.profile),
            "where claude >nul 2>nul || (echo. & echo ERROR: 'claude' was not found in PATH for this window. & goto end)",
            &format!("call {command}"),
            "set CS_RC=%errorlevel%",
            "echo.",
            "if not \"%CS_RC%\"==\"0\" echo Claude exited with code %CS_RC%.",
            ":end",
        ]
        .map(String::from),
    );
    if l.close_after {
        lines.extend(["set \"BROWSER=\"", "echo.", "pause"].map(String::from));
    }
    let launcher = tmp.join(format!("{}.cmd", l.profile));
    let body = lines.join("\r\n") + "\r\n";
    fs::write(&launcher, &body).map_err(|e| format!("Could not prepare the launch:\n{e}"))?;
    log(&format!("launcher {}:\n{body}", launcher.display()));

    let wd = Path::new(l.work_dir.trim());
    let wd = if !l.work_dir.trim().is_empty() && wd.is_dir() { wd.to_path_buf() } else { home() };
    let mode = if l.close_after { "/c" } else { "/k" };
    spawn_console(&format!("cmd.exe {mode} \"\"{}\"\"", launcher.display()), &wd)?;
    store_work_dir(l.work_dir);
    Ok(())
}

// ---------- commands ----------

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Row {
    name: String,
    email: String,
    org: String,
    is_default: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct State {
    profiles: Vec<Row>,
    work_dir: String,
    private_login: bool,
    /// Friendly name of the default browser if it can open a private window.
    private_browser: Option<String>,
    api_key_set: bool,
}

#[tauri::command(async)]
fn get_state() -> State {
    let def = default_profile();
    let settings = load_settings();
    State {
        profiles: profiles()
            .into_iter()
            .map(|name| {
                let (email, org) = profile_info(&name);
                Row { is_default: def.as_deref() == Some(name.as_str()), name, email, org }
            })
            .collect(),
        work_dir: setting_work_dir(&settings),
        private_login: settings.get("PrivateLogin").and_then(Value::as_bool).unwrap_or(true),
        private_browser: private_browser().map(|b| b.name.to_string()),
        api_key_set: env::var_os("ANTHROPIC_API_KEY").is_some() || env::var_os("ANTHROPIC_AUTH_TOKEN").is_some(),
    }
}

#[tauri::command]
fn launch(profile: String, work_dir: String) -> Result<(), String> {
    start_in_terminal(Launch { profile: &profile, command: "claude", close_after: false, private_browser: false, work_dir: &work_dir })
}

#[tauri::command]
fn login(profile: String, work_dir: String, private: bool) -> Result<(), String> {
    let private = private && private_browser().is_some();
    start_in_terminal(Launch { profile: &profile, command: "claude auth login", close_after: true, private_browser: private, work_dir: &work_dir })
}

#[tauri::command]
fn logout(profile: String, work_dir: String) -> Result<(), String> {
    start_in_terminal(Launch { profile: &profile, command: "claude auth logout", close_after: true, private_browser: false, work_dir: &work_dir })
}

#[tauri::command(async)]
fn set_default(profile: String) -> Result<(), String> {
    known(&profile)?;
    user_env_set(profile_dir(&profile).as_deref())
        .map_err(|e| format!("Could not save the {ENV_VAR} variable:\n{e}"))
}

#[tauri::command]
fn open_folder(profile: String) -> Result<(), String> {
    known(&profile)?;
    let dir = profile_dir(&profile).unwrap_or_else(|| home().join(".claude"));
    if !dir.is_dir() {
        return Err(format!("This folder does not exist yet:\n{}", dir.display()));
    }
    Command::new("explorer.exe").arg(&dir).spawn().map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
fn add_profile(name: String) -> Result<String, String> {
    let name = name.trim().to_string();
    if name.is_empty() || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
        return Err(format!("The name \"{name}\" is not allowed.\nUse Latin letters, digits, \"-\" and \"_\"."));
    }
    if name.eq_ignore_ascii_case(DEFAULT) {
        return Err("The \"default\" profile already exists: it is your regular login.".into());
    }
    if let Some(p) = profiles().into_iter().find(|p| p.eq_ignore_ascii_case(&name)) {
        return Err(format!("Profile \"{p}\" already exists."));
    }
    let dir = root().join(&name);
    fs::create_dir_all(&dir).map_err(|e| format!("Could not create the profile:\n{e}"))?;
    share_history(&dir);
    Ok(name)
}

// ---------- shared chat history ----------

/// Claude Code keeps chat transcripts in `<config dir>\projects`. With a separate folder per
/// profile, chats made under one profile are missing under the other (the desktop app lists
/// them but cannot open them). So a new profile's `projects` is a junction to the default
/// profile's folder: logins stay separate, history is one.
/// Best effort: if the junction cannot be made, the profile just keeps its own history.
fn share_history(profile: &Path) {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let target = home().join(".claude").join("projects");
    let link = profile.join("projects");
    if link.exists() || fs::create_dir_all(&target).is_err() {
        return;
    }
    // A junction needs no admin rights or Developer Mode (unlike a symlink); std cannot make one.
    let done = Command::new("cmd.exe")
        .arg("/c")
        .arg("mklink")
        .arg("/J")
        .arg(&link)
        .arg(&target)
        .creation_flags(CREATE_NO_WINDOW)
        .output();
    match done {
        Ok(o) if o.status.success() => log(&format!("history: {} -> {}", link.display(), target.display())),
        Ok(o) => log(&format!("history: mklink failed: {}", String::from_utf8_lossy(&o.stderr).trim())),
        Err(e) => log(&format!("history: mklink failed: {e}")),
    }
}

fn is_link(path: &Path) -> bool {
    use std::os::windows::fs::MetadataExt;
    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
    fs::symlink_metadata(path).is_ok_and(|m| m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0)
}

#[tauri::command(async)]
fn delete_profile(profile: String) -> Result<(), String> {
    known(&profile)?;
    let Some(dir) = profile_dir(&profile) else {
        return Err("The default profile cannot be deleted.".into());
    };
    // Rename first: it is atomic and fails while any file inside is open, so a profile
    // that is still in use is left untouched instead of being half-deleted.
    let tomb = root().join(format!(".deleting-{profile}-{}", std::process::id()));
    fs::rename(&dir, &tomb).map_err(|e| {
        format!("Could not delete \"{profile}\". Claude is probably still running with this profile: close its window and try again.\n\n{e}")
    })?;
    if norm(&user_env_get()) == norm(&dir.to_string_lossy()) {
        let _ = user_env_set(None);
    }
    let _ = fs::remove_file(temp_dir().join(format!("{profile}.cmd")));
    // Links inside the profile (the shared `projects` history, `skills`, ...) point at folders
    // other profiles use. Remove the links themselves first and stop if one will not go, so
    // deleting a profile can never reach into what a link points at.
    for entry in fs::read_dir(&tomb).into_iter().flatten().flatten() {
        let p = entry.path();
        if is_link(&p) {
            fs::remove_dir(&p).or_else(|_| fs::remove_file(&p)).map_err(|e| {
                format!("The profile was removed from the list, but a link inside it could not be removed:\n{}\n\n{e}", p.display())
            })?;
        }
    }
    fs::remove_dir_all(&tomb)
        .map_err(|e| format!("The profile was removed from the list, but some files could not be deleted:\n{}\n\n{e}", tomb.display()))
}

#[tauri::command]
fn save_work_dir(dir: String) {
    store_work_dir(&dir);
}

#[tauri::command]
fn set_private_login(on: bool) {
    let mut m = load_settings();
    m.insert("PrivateLogin".into(), Value::Bool(on));
    save_settings(&m);
}

#[tauri::command]
async fn browse(window: tauri::Window, current: String) -> Option<String> {
    let mut dlg = window.dialog().file().set_title("Folder to start Claude Code in").set_parent(&window);
    if Path::new(current.trim()).is_dir() {
        dlg = dlg.set_directory(current.trim());
    }
    let picked = dlg.blocking_pick_folder()?.into_path().ok()?;
    let s = picked.to_string_lossy().into_owned();
    store_work_dir(&s);
    Some(s)
}

fn main() {
    if browser_helper() {
        return;
    }
    log("--- start ---");
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .on_window_event(|window, event| {
            // Back from the browser or a terminal: re-read the accounts.
            if let tauri::WindowEvent::Focused(true) = event {
                let _ = window.emit("refresh", ());
            }
        })
        .invoke_handler(tauri::generate_handler![
            get_state,
            launch,
            login,
            logout,
            set_default,
            open_folder,
            add_profile,
            delete_profile,
            save_work_dir,
            set_private_login,
            browse
        ])
        .run(tauri::generate_context!())
        .expect("error while running Claude Switch");
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A new profile shares the default history, and deleting the profile leaves it alone.
    #[test]
    fn profile_shares_history_and_delete_keeps_it() {
        let fake_home = env::temp_dir().join(format!("claude-switch-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&fake_home);
        fs::create_dir_all(&fake_home).unwrap();
        env::set_var("USERPROFILE", &fake_home);

        let shared = fake_home.join(".claude").join("projects");
        fs::create_dir_all(shared.join("some-project")).unwrap();
        let chat = shared.join("some-project").join("chat.jsonl");
        fs::write(&chat, "{}").unwrap();

        let name = add_profile("work".into()).unwrap();
        let link = root().join(&name).join("projects");
        assert!(is_link(&link), "projects must be a junction");
        assert!(link.join("some-project").join("chat.jsonl").is_file(), "history visible through the profile");

        // Written through the profile, it lands in the shared folder.
        fs::write(link.join("some-project").join("new.jsonl"), "{}").unwrap();
        assert!(shared.join("some-project").join("new.jsonl").is_file());

        delete_profile(name.clone()).unwrap();
        assert!(!root().join(&name).exists(), "profile folder is gone");
        assert!(chat.is_file(), "shared history survives deleting the profile");
        assert!(shared.join("some-project").join("new.jsonl").is_file());

        let _ = fs::remove_dir_all(&fake_home);
    }
}
