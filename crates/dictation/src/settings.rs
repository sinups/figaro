//! Dictation settings.
pub use crate::folder::{data_dir, set_data_dir};
use crate::gesture::Mode;
use crate::shortcut::Shortcut;
use lang::trf;
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum EngineChoice {
    #[default]
    Automatic,
    /// The recognition that comes with the program ([`crate::quick`]).
    Quick,
    Apple,
    Whisper,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum HudPosition {
    #[default]
    Top,
    Bottom,
    Off,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum HudPlacement {
    #[default]
    BelowMenuBar,
    MenuBar,
    Notch,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum ProcessingLook {
    #[default]
    Flow,
    Pulse,
    Sweep,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Settings {
    pub enabled: bool,
    pub shortcut: Shortcut,
    pub mode: Mode,
    pub cancel: Shortcut,
    pub engine: EngineChoice,
    /// A language code like `ru-RU`; none: the program's language for Apple and detection for the others.
    pub locale: Option<String>,
    pub whisper_model: String,
    /// Words and names often heard in the speech (separated by commas or new lines): Whisper gets them as a
    /// prompt, and Apple as a list of "contextual strings". This way a rare word is not replaced by a similar one.
    pub vocabulary: String,
    pub microphone: Option<String>,
    pub avoid_bluetooth_microphone: bool,
    pub release_microphone_while_idle: bool,
    pub sounds: bool,
    pub sound_volume: f32,
    pub hud_position: HudPosition,
    pub hud_placement: HudPlacement,
    pub processing_look: ProcessingLook,
    pub restore_clipboard: bool,
    pub copy_only: bool,
    /// What was said "flies" from the indicator to the input field, and the text appears when it arrives.
    pub flying_words: bool,
    /// Type the words while the person is still speaking; at the end the text is corrected if needed.
    pub type_while_speaking: bool,
    /// The words appear in `Status::so_far` while the person is still speaking.
    pub show_while_speaking: bool,
    pub mute_other_audio: bool,
    /// Whether the introduction at the first start has been completed.
    pub onboarded: bool,
    /// The text is not inserted or typed anywhere: it is handed to the program the dictation lives in,
    /// through [`crate::Status::handed`]. This makes a dictation a command for the agent, not input.
    pub hand_over: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            enabled: false,
            shortcut: Shortcut::option_only(),
            mode: Mode::default(),
            cancel: Shortcut::escape(),
            engine: EngineChoice::default(),
            locale: None,
            whisper_model: crate::models::DEFAULT_MODEL.into(),
            vocabulary: String::new(),
            microphone: None,
            avoid_bluetooth_microphone: true,
            release_microphone_while_idle: true,
            sounds: true,
            sound_volume: 0.5,
            hud_position: HudPosition::default(),
            hud_placement: HudPlacement::default(),
            processing_look: ProcessingLook::default(),
            restore_clipboard: true,
            copy_only: false,
            flying_words: true,
            type_while_speaking: false,
            show_while_speaking: false,
            mute_other_audio: false,
            onboarded: false,
            hand_over: false,
        }
    }
}

impl Settings {
    /// Reads the settings. Defaults only when there is no file yet or a damaged one could be put aside.
    /// An error means the earlier settings are still in place and were not read: they must not be
    /// saved over.
    pub fn load(path: &Path) -> std::io::Result<Settings> {
        let bytes = match std::fs::read(path) {
            Ok(bytes) => bytes,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Settings::default()),
            Err(e) => return Err(std::io::Error::new(e.kind(), trf!("the settings file cannot be read: {e}", e = e))),
        };
        if let Ok(settings) = serde_json::from_slice(&bytes) {
            return Ok(settings);
        }
        std::fs::rename(path, path.with_extension("broken.json"))
            .map_err(|e| std::io::Error::new(e.kind(), trf!("the settings file is damaged and could not be put aside: {e}", e = e)))?;
        Ok(Settings::default())
    }

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        crate::files::write_atomically(path, &serde_json::to_vec_pretty(self)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_missing_or_set_aside_file_gives_defaults() {
        let folder = std::env::temp_dir().join(format!("figaro-settings-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let file = folder.join("dictation.json");
        assert_eq!(Settings::load(&file).unwrap(), Settings::default());
        std::fs::write(&file, b"not json").unwrap();
        assert_eq!(Settings::load(&file).unwrap(), Settings::default());
        assert!(file.with_extension("broken.json").exists() && !file.exists());
        // A folder instead of a file: it cannot be read, and this is not the first start.
        std::fs::create_dir(&file).unwrap();
        assert!(Settings::load(&file).is_err());
        let _ = std::fs::remove_dir_all(folder);
    }

    #[test]
    fn missing_fields_get_defaults() {
        let s: Settings = serde_json::from_str(r#"{"enabled":true}"#).unwrap();
        assert!(s.enabled && s.sounds && s.restore_clipboard && !s.copy_only);
        assert_eq!(s.sound_volume, 0.5);
    }
}
