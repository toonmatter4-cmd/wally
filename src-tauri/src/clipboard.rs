//! Windows clipboard writer called directly from Rust.
//! Never changes window focus or activates Wally.

/// Encodes UTF-8 text as null-terminated UTF-16 code units for `CF_UNICODETEXT`.
pub fn encode_utf16_nul(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

#[cfg(windows)]
pub fn write_text(text: &str) -> Result<(), String> {
    use windows::Win32::Foundation::{GlobalFree, HANDLE};
    use windows::Win32::System::DataExchange::{
        CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData,
    };
    use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};

    const CF_UNICODETEXT: u32 = 13;
    let units = encode_utf16_nul(text);
    let byte_len = units.len() * std::mem::size_of::<u16>();

    // SAFETY: Standard Win32 clipboard sequence with null owner (does not activate any window).
    unsafe {
        if OpenClipboard(None).is_err() {
            return Err("Could not open Windows clipboard.".to_string());
        }
        if EmptyClipboard().is_err() {
            let _ = CloseClipboard();
            return Err("Could not clear Windows clipboard.".to_string());
        }
        let hmem = match GlobalAlloc(GMEM_MOVEABLE, byte_len) {
            Ok(h) => h,
            Err(_) => {
                let _ = CloseClipboard();
                return Err("Could not allocate clipboard memory.".to_string());
            }
        };
        let dst = GlobalLock(hmem) as *mut u16;
        if dst.is_null() {
            let _ = GlobalFree(Some(hmem));
            let _ = CloseClipboard();
            return Err("Could not lock clipboard memory.".to_string());
        }
        std::ptr::copy_nonoverlapping(units.as_ptr(), dst, units.len());
        let _ = GlobalUnlock(hmem);

        if SetClipboardData(CF_UNICODETEXT, Some(HANDLE(hmem.0))).is_err() {
            let _ = GlobalFree(Some(hmem));
            let _ = CloseClipboard();
            return Err("Could not write to Windows clipboard.".to_string());
        }
        let _ = CloseClipboard();
    }
    Ok(())
}

#[cfg(not(windows))]
pub fn write_text(_text: &str) -> Result<(), String> {
    Err("Clipboard copy is only supported on Windows.".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_utf16_with_nul_terminator() {
        let u = encode_utf16_nul("Hi");
        assert_eq!(u, vec![b'H' as u16, b'i' as u16, 0]);
        assert_eq!(encode_utf16_nul(""), vec![0]);
    }
}
