//! What the keyboard layout makes of a key (#45): the character the key in a virtual key's
//! position writes on the layout in use. A shortcut is written with US letters, so `ctrl-p` has to
//! find the P key on an Arabic, Cyrillic or Greek layout too, where that key writes `ح`, `з` or
//! `π`.

/// The character virtual key `vkey` writes on the current keyboard layout, or `None` when the
/// layout gives none (a key with nothing on it, or a dead key) or there is no layout to ask.
#[cfg(windows)]
pub fn key_char(vkey: u32) -> Option<char> {
    use windows::Win32::UI::Input::KeyboardAndMouse::{MAPVK_VK_TO_CHAR, MapVirtualKeyW};
    // SAFETY: no pointers: the call only reads the layout in use.
    let data = unsafe { MapVirtualKeyW(vkey, MAPVK_VK_TO_CHAR) };
    if data == 0 {
        return None;
    }
    char::from_u32(data & 0xFFFF)
}

/// Nothing to ask off Windows: the keys are the ones written.
#[cfg(not(windows))]
pub const fn key_char(_: u32) -> Option<char> {
    None
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    /// The letters are the keys of the layout: on any layout a letter key writes something, and a
    /// key that isn't one writes nothing.
    #[test]
    fn a_letter_key_writes_a_character() {
        for vkey in [u32::from(b'A'), u32::from(b'P'), u32::from(b'Z')] {
            assert!(key_char(vkey).is_some(), "{vkey}");
        }
        assert_eq!(key_char(0), None);
    }
}
