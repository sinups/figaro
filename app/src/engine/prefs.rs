//! Engine settings the window edits: `engine-settings.json` next to the socket.
//! The background engine reads them when it starts, so a change applies after
//! a restart of the engine (the window offers one).

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

use crate::motion::SpeedPreset;

/// How much of the work the person sees.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    /// The agent's cursor flies to the target, a frame marks it, typing is paced.
    Cursor,
    /// Just gets it done, as fast as it can.
    Helper,
}

/// The looks of the agent's cursor the person chooses from.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum CursorLook {
    #[default]
    Usual,
    Octopus,
}

/// How big a character is.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum CursorSize {
    Small,
    #[default]
    Medium,
    Large,
}

impl CursorSize {
    pub const ALL: [CursorSize; 3] = [CursorSize::Small, CursorSize::Medium, CursorSize::Large];

    /// How wide it sits, in points.
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    pub fn points(self) -> f64 {
        match self {
            CursorSize::Small => 68.0,
            CursorSize::Medium => 92.0,
            CursorSize::Large => 130.0,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct EnginePrefs {
    /// How the agent's cursor looks. Takes effect in a second, no restart needed.
    pub cursor: CursorLook,
    /// The octopus's colour as `#rrggbb`; None: its own.
    pub cursor_color: Option<String>,
    pub cursor_size: CursorSize,
    /// The octopus is heard.
    pub cursor_sounds: bool,
    pub cursor_winter: bool,
    /// A small bubble beside the octopus says what it does (macOS). What it waits for and what
    /// went wrong it says in any case.
    pub cursor_words: bool,
    /// Takes effect with the next run, no restart needed.
    pub mode: Mode,
    /// Minutes without requests before the engine exits; 0 = never.
    pub idle_min: u64,
    /// Steps are checked and logged but no input is sent.
    pub dry_run: bool,
    /// How fast the pointer moves to a target.
    pub speed: SpeedPreset,
    /// The person's mouse or keys stop the run.
    pub pause_on_user_input: bool,
    /// The agent's cursor: a drop next to the pointer showing what the engine does.
    pub overlay: bool,
    /// Screen recordings show the cursor, the panel and the questions. Takes effect
    /// in a second, no restart needed. The engine's own frames never have them.
    pub recorded: bool,
    /// Figaro's plate with its face lives on the screen, over every program. Without it (the
    /// default) the key and the cursor do everything, and the plate comes only when it is
    /// called to type to. Takes effect in a second, no restart needed.
    pub face: Option<bool>,
    /// After a click or Return, how long to wait for any change before `no_effect`.
    pub no_effect_grace_ms: u64,
    /// The same step that changed nothing this many times in a row is refused.
    pub no_effect_repeat_limit: u32,
    /// How long the screen may keep changing after an action.
    pub barrier_timeout_ms: u64,
    /// How long an `expect` may take to come true.
    pub expect_timeout_ms: u64,
    /// A clean machine for tests: nothing is refused and nothing is asked (`forbidden::lifted`).
    pub unguarded: bool,
}

impl Default for EnginePrefs {
    fn default() -> Self {
        let c = super::runner::EngineConfig::default();
        EnginePrefs {
            cursor: CursorLook::Usual,
            cursor_color: None,
            cursor_size: CursorSize::Medium,
            cursor_sounds: true,
            cursor_winter: true,
            cursor_words: true,
            mode: Mode::Cursor,
            idle_min: 10,
            dry_run: false,
            speed: SpeedPreset::Balanced,
            pause_on_user_input: true,
            overlay: true,
            recorded: false,
            face: None,
            no_effect_grace_ms: c.no_effect_grace_ms,
            no_effect_repeat_limit: c.no_effect_repeat_limit,
            barrier_timeout_ms: c.barrier_timeout_ms,
            expect_timeout_ms: c.expect_timeout_ms,
            unguarded: false,
        }
    }
}

pub fn path() -> PathBuf {
    crate::datadir::dir().join("engine-settings.json")
}

impl EnginePrefs {
    pub fn load() -> EnginePrefs {
        std::fs::read_to_string(path()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
    }

    pub fn save(&self) -> Result<(), String> {
        let p = path();
        if let Some(d) = p.parent() {
            std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
        }
        let text = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        crate::datadir::write_whole(&p, text.as_bytes(), false).map_err(|e| e.to_string())
    }

    /// The octopus's colour; its own when nothing readable is written.
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    pub fn color(&self) -> u32 {
        let written = self.cursor_color.as_deref().and_then(|c| c.strip_prefix('#')).filter(|c| c.len() == 6);
        written.and_then(|c| u32::from_str_radix(c, 16).ok()).unwrap_or(crate::overlay::octo::COLORS[0])
    }

    #[cfg(any(target_os = "macos", target_os = "windows"))]
    pub fn winter(&self) -> bool {
        self.cursor_winter && crate::overlay::octo::festive(crate::usage::today())
    }

    /// Whether the plate lives on the screen: only when the person turned it on.
    pub fn face_stays(&self) -> bool {
        self.face == Some(true)
    }

    /// How long the agent's cursor flies before a press; 0 = nothing is shown. The drop on
    /// Windows only follows the pointer; the octopus goes to the place itself on both systems.
    pub fn show_ms(&self) -> u64 {
        let flies = cfg!(target_os = "macos") || cfg!(target_os = "windows") && self.cursor == CursorLook::Octopus;
        if flies && self.overlay && self.mode == Mode::Cursor {
            crate::overlay::GLIDE.as_millis() as u64
        } else {
            0
        }
    }

    pub fn set_fast(&mut self, fast: bool) {
        self.mode = if fast { Mode::Helper } else { Mode::Cursor };
        if !fast {
            self.overlay = true;
        }
    }

    pub fn apply(&self, cfg: &mut super::runner::EngineConfig) {
        cfg.no_effect_grace_ms = self.no_effect_grace_ms;
        cfg.no_effect_repeat_limit = self.no_effect_repeat_limit.max(1);
        cfg.barrier_timeout_ms = self.barrier_timeout_ms.max(100);
        cfg.expect_timeout_ms = self.expect_timeout_ms.max(100);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_calm_pace_shows_the_cursor_and_the_fast_one_leaves_the_choice() {
        let mut p = EnginePrefs { mode: Mode::Helper, overlay: false, ..Default::default() };
        p.set_fast(false);
        assert_eq!((p.mode, p.overlay), (Mode::Cursor, true));
        assert_eq!(p.show_ms() > 0, cfg!(target_os = "macos"));
        p.overlay = false;
        p.set_fast(true);
        assert_eq!((p.mode, p.overlay), (Mode::Helper, false));
    }
}
