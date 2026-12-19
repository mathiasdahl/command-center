//! Windows `CreateProcess`-style command-line quoting and parsing.
//!
//! On Windows, parsing uses `CommandLineToArgvW` so shortcut targets with nested
//! quotes match what the shell passes to the process.

/// Join program arguments for display in the TUI args field.
pub fn format_windows_args(args: &[String]) -> String {
    args.iter()
        .map(|a| quote_windows_argument(a).into_owned())
        .collect::<Vec<_>>()
        .join(" ")
}

/// Parse the args portion of a command line (as stored on a `.lnk` after the target path).
pub fn parse_windows_args(s: &str) -> Vec<String> {
    parse_windows_cmdline_args(s.trim())
}

#[cfg(windows)]
pub fn parse_windows_cmdline_args(arguments: &str) -> Vec<String> {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;

    if arguments.is_empty() {
        return Vec::new();
    }

    // `CommandLineToArgvW` treats the first token as the executable; skip it.
    let cmdline = format!("__command_center__.exe {arguments}");
    let wide: Vec<u16> = OsStr::new(&cmdline)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();

    unsafe {
        let mut argc = 0i32;
        let argv = windows_sys::Win32::UI::Shell::CommandLineToArgvW(
            wide.as_ptr(),
            &mut argc,
        );
        if argv.is_null() || argc <= 1 {
            return parse_windows_cmdline_args_fallback(arguments);
        }

        let mut out = Vec::with_capacity(argc as usize - 1);
        for i in 1..argc as usize {
            let ptr = *argv.add(i);
            if ptr.is_null() {
                continue;
            }
            let len = wchar_strlen(ptr);
            let slice = std::slice::from_raw_parts(ptr, len);
            out.push(String::from_utf16_lossy(slice));
        }

        let _ = windows_sys::Win32::Foundation::LocalFree(argv as _);
        out
    }
}

#[cfg(not(windows))]
pub fn parse_windows_cmdline_args(arguments: &str) -> Vec<String> {
    parse_windows_cmdline_args_fallback(arguments)
}

#[cfg(windows)]
unsafe fn wchar_strlen(ptr: *const u16) -> usize {
    let mut len = 0;
    while *ptr.add(len) != 0 {
        len += 1;
    }
    len
}

/// Naive splitter used only off Windows (and as a last resort on Windows).
fn parse_windows_cmdline_args_fallback(arguments: &str) -> Vec<String> {
    let mut args = Vec::new();
    let mut current = String::new();
    let mut in_quotes = false;
    for ch in arguments.chars() {
        match ch {
            '"' => in_quotes = !in_quotes,
            ' ' | '\t' if !in_quotes => {
                if !current.is_empty() {
                    args.push(std::mem::take(&mut current));
                }
            }
            _ => current.push(ch),
        }
    }
    if !current.is_empty() {
        args.push(current);
    }
    args
}

/// Quote one argument per [MSDN command-line rules](https://learn.microsoft.com/en-us/cpp/c-language/parsing-c-command-line-arguments).
pub fn quote_windows_argument(arg: &str) -> std::borrow::Cow<'_, str> {
    if arg.is_empty() {
        return std::borrow::Cow::Borrowed("\"\"");
    }
    if !needs_quoting(arg) {
        return std::borrow::Cow::Borrowed(arg);
    }

    let mut quoted = String::with_capacity(arg.len() + 2);
    quoted.push('"');
    let mut chars = arg.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\\' {
            let mut backslashes = 1usize;
            while chars.peek() == Some(&'\\') {
                chars.next();
                backslashes += 1;
            }
            if chars.peek() == Some(&'"') {
                quoted.extend(std::iter::repeat_n('\\', backslashes * 2 + 1));
                chars.next();
                quoted.push('"');
            } else {
                quoted.extend(std::iter::repeat_n('\\', backslashes));
            }
        } else if c == '"' {
            quoted.push('\\');
            quoted.push('"');
        } else {
            quoted.push(c);
        }
    }
    quoted.push('"');
    std::borrow::Cow::Owned(quoted)
}

fn needs_quoting(arg: &str) -> bool {
    arg.is_empty()
        || arg.bytes().any(|b| matches!(b, b' ' | b'\t' | b'\n' | b'\x0b' | b'"'))
}

#[cfg(test)]
mod tests {
    use super::*;

    const QMACS_ARGS: &str = r#"start -- wsl.exe -- bash --login -c "emacs -nw -q --eval '(send-string-to-terminal (concat \"\e]2;\" \"QMACSWSL\" \"\a\"))'""#;

    fn qmacs_arg_tokens() -> Vec<String> {
        vec![
            "start".into(),
            "--".into(),
            "wsl.exe".into(),
            "--".into(),
            "bash".into(),
            "--login".into(),
            "-c".into(),
            r#"emacs -nw -q --eval '(send-string-to-terminal (concat "\e]2;" "QMACSWSL" "\a"))'"#
                .into(),
        ]
    }

    #[test]
    fn parse_wezterm_qmacs_shortcut_arguments() {
        let got = parse_windows_args(QMACS_ARGS);
        assert_eq!(got, qmacs_arg_tokens());
    }

    #[test]
    fn format_parse_round_trip_qmacs_tokens() {
        let tokens = qmacs_arg_tokens();
        let formatted = format_windows_args(&tokens);
        let reparsed = parse_windows_args(&formatted);
        assert_eq!(reparsed, tokens);
    }

    #[test]
    fn format_parse_round_trip_simple_whitespace() {
        let tokens = vec!["--foo".into(), "bar baz".into()];
        let formatted = format_windows_args(&tokens);
        assert_eq!(formatted, r#"--foo "bar baz""#);
        assert_eq!(parse_windows_args(&formatted), tokens);
    }

    #[test]
    fn quote_empty_argument() {
        assert_eq!(quote_windows_argument(""), "\"\"");
    }
}