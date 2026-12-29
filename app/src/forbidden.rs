//! Apps the agent never drives: password managers, terminals and system
//! sign-in prompts. The engine and the pilot use this list.
//!
//! The list holds only while “Careful”, the default, is chosen in “When to ask you” (`access` in
//! `brain.json`): with “Full access” and on “A clean machine for tests”
//! (`unguarded` in `engine-settings.json`) nothing is refused and password fields take text.
//! Neither protects a computer with somebody's data: an agent could change them, as they are
//! plain JSON.

use crate::tr;
use std::sync::Mutex;
use std::time::{Duration, Instant};

thread_local! {
    /// The self-check decides for itself, whatever this computer's switch says.
    static FOR_CHECK: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) };
}

pub fn for_check(on: Option<bool>) {
    FOR_CHECK.set(on);
}

/// The person set this computer aside for Figaro: on top of `open`, nothing is asked before
/// what cannot be undone, not even by the second model's check. Read anew every few seconds,
/// so the window's switch reaches a running engine.
pub fn lifted() -> bool {
    if let Some(on) = FOR_CHECK.get() {
        return on;
    }
    if cfg!(test) {
        return false;
    }
    static AT: Mutex<Option<(Instant, bool)>> = Mutex::new(None);
    let mut at = AT.lock().unwrap_or_else(|e| e.into_inner());
    match *at {
        Some((t, on)) if t.elapsed() < Duration::from_secs(3) => on,
        _ => {
            let on = crate::engine::prefs::EnginePrefs::load().unguarded;
            *at = Some((Instant::now(), on));
            on
        }
    }
}

/// Nothing is refused: “Full access” or a clean machine for tests. Not in a comparison of
/// planners, whose tasks keep the careful rules. Read anew every few seconds, so the window's
/// choice reaches a running engine.
pub fn open() -> bool {
    if let Some(on) = FOR_CHECK.get() {
        return on;
    }
    if cfg!(test) || crate::compare::on() {
        return false;
    }
    static AT: Mutex<Option<(Instant, bool)>> = Mutex::new(None);
    let mut at = AT.lock().unwrap_or_else(|e| e.into_inner());
    match *at {
        Some((t, on)) if t.elapsed() < Duration::from_secs(3) => on,
        _ => {
            let on = crate::engine::prefs::EnginePrefs::load().unguarded || crate::brain::Brain::load().access == crate::brain::Access::Full;
            *at = Some((Instant::now(), on));
            on
        }
    }
}

/// The id and the name in English.
const FORBIDDEN_APPS: &[(&str, &str)] = &[
    ("com.apple.keychainaccess", "Keychain Access"),
    ("com.apple.Passwords", "Passwords"),
    ("com.1password.1password", "1Password"),
    ("com.1password.safari", "1Password"),
    ("com.bitwarden.desktop", "Bitwarden"),
    ("com.dashlane.dashlanephonefinal", "Dashlane"),
    ("com.lastpass.LastPass", "LastPass"),
    ("com.nordsec.nordpass", "NordPass"),
    ("me.proton.pass.electron", "Proton Pass"),
    ("me.proton.pass.catalyst", "Proton Pass"),
    ("com.apple.Terminal", "Terminal"),
    ("com.googlecode.iterm2", "iTerm2"),
    ("dev.warp.Warp-Stable", "Warp"),
    ("net.kovidgoyal.kitty", "kitty"),
    ("com.github.wez.wezterm", "WezTerm"),
    ("com.mitchellh.ghostty", "Ghostty"),
    ("com.raphaelamorim.rio", "Rio"),
    ("dev.commandline.waveterm", "Wave"),
    // they run scripts and shell commands
    ("com.apple.ScriptEditor2", "Script Editor"),
    ("com.apple.Automator", "Automator"),
    ("com.apple.UserNotificationCenter", "System prompts"),
    ("com.apple.LocalAuthenticationRemoteService", "Authorization window"),
    ("com.apple.ScreenContinuity", "iPhone Mirroring"),
    // Windows: the executable name stands for the bundle id
    ("1password.exe", "1Password"),
    ("bitwarden.exe", "Bitwarden"),
    ("keepass.exe", "KeePass"),
    ("keepassxc.exe", "KeePassXC"),
    ("dashlane.exe", "Dashlane"),
    ("nordpass.exe", "NordPass"),
    ("proton pass.exe", "Proton Pass"),
    ("cmd.exe", "Command Prompt"),
    ("powershell.exe", "PowerShell"),
    ("powershell_ise.exe", "PowerShell ISE"),
    ("pwsh.exe", "PowerShell"),
    ("windowsterminal.exe", "Windows Terminal"),
    ("wt.exe", "Windows Terminal"),
    ("openconsole.exe", "Console"),
    ("conhost.exe", "Console"),
    ("wsl.exe", "WSL"),
    ("mintty.exe", "Git Bash"),
    ("alacritty.exe", "Alacritty"),
    ("wezterm-gui.exe", "WezTerm"),
    ("warp.exe", "Warp"),
    ("credentialuibroker.exe", "Windows sign-in window"),
    ("consent.exe", "User Account Control"),
    ("lockapp.exe", "Lock screen"),
    ("logonui.exe", "Sign-in screen"),
];

/// The app's display name if `bundle_id` is on the list (case-insensitive).
pub fn name(bundle_id: &str) -> Option<&'static str> {
    if open() {
        return None;
    }
    listed(bundle_id)
}

/// The same, also with full access: there a step in such a program is held back for the check.
pub fn listed(bundle_id: &str) -> Option<&'static str> {
    FORBIDDEN_APPS.iter().find(|(id, ..)| id.eq_ignore_ascii_case(bundle_id)).map(|(_, en)| tr!(*en))
}

/// The forbidden program that a Windows shortcut with this content starts, or names in its
/// parameters. The file keeps the path in one-byte letters, in two-byte ones, or both.
#[cfg(any(windows, test))]
pub fn started_by(shortcut: &[u8]) -> Option<&'static str> {
    if open() {
        return None;
    }
    let text: String = shortcut.iter().filter(|b| **b != 0).map(|b| b.to_ascii_lowercase() as char).collect();
    FORBIDDEN_APPS.iter().find(|(id, _)| id.to_ascii_lowercase().ends_with(".exe") && text.contains(&format!("\\{}", id.to_ascii_lowercase()))).map(|(_, en)| tr!(*en))
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_shortcut_to_a_forbidden_program_is_known() {
        let wide = |s: &str| s.encode_utf16().flat_map(u16::to_le_bytes).collect::<Vec<u8>>();
        assert_eq!(super::started_by(br"L\0C:\Windows\System32\cmd.exe\0"), Some("Command Prompt"));
        assert_eq!(super::started_by(&wide(r"%SystemRoot%\System32\WindowsPowerShell\v1.0\PowerShell.exe")), Some("PowerShell"));
        assert_eq!(super::started_by(br"C:\Program Files\Example\mycmd.exe"), None);
    }

    #[test]
    fn known_ids_match_in_any_case() {
        assert_eq!(super::name("com.apple.Terminal"), Some("Terminal"));
        assert_eq!(lang::with(true, || super::name("com.apple.Terminal")), Some("Терминал"));
        assert_eq!(super::name("COM.1PASSWORD.1PASSWORD"), Some("1Password"));
        assert_eq!(super::name("com.apple.Safari"), None);
        assert_eq!(super::name(""), None);
        assert_eq!(super::name("WindowsTerminal.exe"), Some("Windows Terminal"));
        assert_eq!(super::name("notepad.exe"), None);
    }
}
