//! The system's language, as a locale code, for the language «Automatic»
//! gives: the first of the languages the user prefers for the interface,
//! as Qt's `QLocale::uiLanguages` reads them, on macOS
//! (`CFLocaleCopyPreferredLanguages`, `it-IT`) and on Windows
//! (`GetUserPreferredUILanguages`); elsewhere, or when the system gives
//! none, `LC_ALL`, `LC_MESSAGES` or `LANG`, which macOS sets only for what
//! starts from a terminal and Windows not at all.

use mana_core::language::Language;

/// The system's locale code, or why there is none.
pub fn system() -> Result<String, String> {
    preferred().map_or_else(Language::environment_locale, Ok)
}

#[cfg(target_os = "macos")]
fn preferred() -> Option<String> {
    use objc2_core_foundation::{CFLocale, CFString};

    let languages = CFLocale::preferred_languages()?;
    // SAFETY: the preferred languages are strings.
    let languages = unsafe { languages.cast_unchecked::<CFString>() };
    languages.get(0).map(|language| language.to_string()).filter(|code| !code.is_empty())
}

#[cfg(windows)]
fn preferred() -> Option<String> {
    /// The languages by name, as `it-IT`.
    const MUI_LANGUAGE_NAME: u32 = 0x8;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetUserPreferredUILanguages(flags: u32, count: *mut u32, buffer: *mut u16, size: *mut u32) -> i32;
    }
    let (mut count, mut size) = (0, 0);
    // SAFETY: without a buffer, the call gives the size it needs.
    if unsafe { GetUserPreferredUILanguages(MUI_LANGUAGE_NAME, &mut count, std::ptr::null_mut(), &mut size) } == 0 {
        return None;
    }
    let mut buffer = vec![0u16; size as usize];
    // SAFETY: the buffer holds the `size` characters asked for.
    if unsafe { GetUserPreferredUILanguages(MUI_LANGUAGE_NAME, &mut count, buffer.as_mut_ptr(), &mut size) } == 0 {
        return None;
    }
    // The names, each ended by a NUL, the most preferred first.
    let first = buffer.split(|&c| c == 0).next()?;
    (!first.is_empty()).then(|| String::from_utf16_lossy(first))
}

#[cfg(not(any(target_os = "macos", windows)))]
fn preferred() -> Option<String> {
    None
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;

    #[test]
    fn the_language_is_the_first_the_user_prefers() {
        let output = std::process::Command::new("defaults").args(["read", "-g", "AppleLanguages"]).output().unwrap();
        let listed = String::from_utf8_lossy(&output.stdout);
        let first = listed.split('"').nth(1).expect("a preferred language");
        assert_eq!(preferred().as_deref(), Some(first));
    }
}
