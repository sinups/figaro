//! macOS virtual key codes and named key combinations.
//! Key names (command, option, control,
//! right_cmd, return, escape, pageup, left_bracket, ...), plus common aliases.

pub const CMD: u16 = 55;
pub const SHIFT: u16 = 56;
pub const ESCAPE: u16 = 53;
pub const PERIOD: u16 = 47;
pub const RETURN: u16 = 36;

pub fn keycode(name: &str) -> Option<u16> {
    let n = name.to_ascii_lowercase();
    let code = match n.as_str() {
        // a Mac's keyboard says "delete" on the key that erases backwards; on Windows it is a key
        // of its own, which deletes the selected files
        "delete" if cfg!(windows) => 117,
        "a" => 0, "s" => 1, "d" => 2, "f" => 3, "h" => 4, "g" => 5, "z" => 6, "x" => 7, "c" => 8, "v" => 9,
        "b" => 11, "q" => 12, "w" => 13, "e" => 14, "r" => 15, "y" => 16, "t" => 17,
        "1" => 18, "2" => 19, "3" => 20, "4" => 21, "6" => 22, "5" => 23, "equal" | "=" => 24, "9" => 25,
        "7" => 26, "minus" | "-" => 27, "8" => 28, "0" => 29, "right_bracket" | "]" => 30, "o" => 31,
        "u" => 32, "left_bracket" | "[" => 33, "i" => 34, "p" => 35, "return" | "enter" => 36, "l" => 37,
        "j" => 38, "apostrophe" | "'" => 39, "k" => 40, "semicolon" | ";" => 41, "backslash" | "\\" => 42,
        "comma" | "," => 43, "slash" | "/" => 44, "n" => 45, "m" => 46, "period" | "." => 47,
        "tab" => 48, "space" => 49, "grave" | "`" => 50, "backspace" | "delete" => 51, "escape" | "esc" => 53,
        "right_cmd" | "right_command" | "win" | "windows" => 54, "cmd" | "command" | "meta" | "super" => 55,
        "shift" => 56, "capslock" | "caps_lock" => 57, "option" | "alt" | "opt" => 58,
        "control" | "ctrl" => 59, "right_shift" => 60, "right_option" | "right_alt" => 61,
        "right_ctrl" | "right_control" => 62, "fn" => 63,
        "f17" => 64, "volume_up" => 72, "volume_down" => 73, "mute" => 74, "f18" => 79, "f19" => 80,
        "f20" => 90, "f5" => 96, "f6" => 97, "f7" => 98, "f3" => 99, "f8" => 100, "f9" => 101,
        "f11" => 103, "f13" => 105, "f16" => 106, "f14" => 107, "f10" => 109, "f12" => 111, "f15" => 113,
        "help" => 114, "home" => 115, "pageup" | "page_up" => 116, "forwarddelete" | "forward_delete" | "del" => 117,
        "f4" => 118, "end" => 119, "f2" => 120, "pagedown" | "page_down" => 121, "f1" => 122,
        "left" | "arrow_left" => 123, "right" | "arrow_right" => 124, "down" | "arrow_down" => 125,
        "up" | "arrow_up" => 126,
        _ => return None,
    };
    Some(code)
}

pub fn is_modifier(code: u16) -> bool {
    matches!(code, 54..=63)
}

/// macOS default shortcuts behind the `hotkey NAME` symbolic names.
pub fn symbolic_hotkey(name: &str) -> Option<&'static [&'static str]> {
    Some(match name {
        "spotlight" => &["cmd", "space"],
        "mission_control" => &["ctrl", "up"],
        "application_windows" => &["ctrl", "down"],
        "show_desktop" => &["fn", "f11"],
        "space_left" => &["ctrl", "left"],
        "space_right" => &["ctrl", "right"],
        "screenshot" => &["cmd", "shift", "3"],
        "screenshot_to_clipboard" => &["cmd", "ctrl", "shift", "3"],
        "screenshot_region" => &["cmd", "shift", "4"],
        "screenshot_region_to_clipboard" => &["cmd", "ctrl", "shift", "4"],
        "character_viewer" => &["ctrl", "cmd", "space"],
        "focus_menu_bar" => &["ctrl", "f2"],
        "focus_dock" => &["ctrl", "f3"],
        "focus_next_window" => &["cmd", "grave"],
        "look_up_word" => &["ctrl", "cmd", "d"],
        "toggle_dock_autohide" => &["cmd", "option", "d"],
        "next_input_source" => &["ctrl", "option", "space"],
        "previous_input_source" => &["ctrl", "space"],
        _ => return None,
    })
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn delete_is_the_key_with_that_name_on_this_system() {
        assert_eq!(keycode("backspace"), Some(51));
        assert_eq!(keycode("delete"), Some(if cfg!(windows) { 117 } else { 51 }));
    }
}
