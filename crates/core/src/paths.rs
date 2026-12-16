//! Path helpers.

/// Turns a verbatim path (`\\?\C:\...`, what `fs::canonicalize` returns on Windows) into a plain
/// one. WebView2 159 given a verbatim user-data folder keeps cookies in memory only, so every
/// sign-in is lost on exit, silently.
pub fn strip_verbatim(p: &str) -> String {
    if let Some(rest) = p.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{rest}")
    } else if let Some(rest) = p.strip_prefix(r"\\?\") {
        rest.to_string()
    } else {
        p.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_drive_prefix() {
        assert_eq!(strip_verbatim(r"\\?\C:\Users\a\AppData\Local\Duetport"), r"C:\Users\a\AppData\Local\Duetport");
    }

    #[test]
    fn turns_verbatim_unc_into_plain_unc() {
        assert_eq!(strip_verbatim(r"\\?\UNC\server\share\x"), r"\\server\share\x");
    }

    #[test]
    fn leaves_plain_paths_alone() {
        assert_eq!(strip_verbatim(r"C:\x\y"), r"C:\x\y");
        assert_eq!(strip_verbatim(r"\\server\share"), r"\\server\share");
    }
}
