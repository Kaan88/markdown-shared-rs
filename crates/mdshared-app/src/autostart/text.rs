//! The text of the three kinds of entry, written and read back: the Windows Run value's command
//! line, the LaunchAgent plist, the XDG desktop entry. Pure; no file, registry or process.

use super::{Command, Error};

/// The program and the arguments of `command` as text: [`Error::Invalid`] for any that is not
/// valid Unicode or holds a control character.
pub(super) fn words(command: &Command) -> Result<(&str, Vec<&str>), Error> {
    let program = command
        .program
        .to_str()
        .ok_or(Error::Invalid("the program's path is not valid Unicode"))?;
    let args = command
        .args
        .iter()
        .map(|a| {
            a.to_str()
                .ok_or(Error::Invalid("an argument is not valid Unicode"))
        })
        .collect::<Result<Vec<_>, _>>()?;
    if program.chars().any(char::is_control) || args.iter().any(|a| a.chars().any(char::is_control))
    {
        return Err(Error::Invalid(
            "the program or an argument holds a control character",
        ));
    }
    Ok((program, args))
}

fn unix_absolute(program: &str) -> Result<(), Error> {
    if program.starts_with('/') {
        Ok(())
    } else {
        Err(Error::Invalid("the program is not an absolute path"))
    }
}

// ---- Windows -------------------------------------------------------------------------------

/// Whether `program` is an absolute Windows path: `C:\...` (or `C:/...`) or `\\server\...`.
fn windows_absolute(program: &str) -> bool {
    let b = program.as_bytes();
    let drive =
        b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && matches!(b[2], b'\\' | b'/');
    drive || program.starts_with(r"\\")
}

/// The Run value's data: the program in double quotes, then each argument as
/// `CommandLineToArgvW` reads it back.
pub(super) fn run_value(program: &str, args: &[&str]) -> Result<String, Error> {
    if !windows_absolute(program) {
        return Err(Error::Invalid(
            "the program is not an absolute Windows path",
        ));
    }
    if program.contains('"') {
        return Err(Error::Invalid("the program's path holds a double quote"));
    }
    let mut out = format!("\"{program}\"");
    for arg in args {
        out.push(' ');
        windows_arg(arg, &mut out);
    }
    Ok(out)
}

/// One argument quoted for `CommandLineToArgvW`: as it is when it has no space, tab or quote and
/// is not empty; else in quotes, a quote inside escaped with a backslash, and the backslashes
/// before a quote (or before the closing one) doubled.
fn windows_arg(arg: &str, out: &mut String) {
    if !arg.is_empty() && !arg.contains([' ', '\t', '"']) {
        out.push_str(arg);
        return;
    }
    out.push('"');
    let mut slashes = 0;
    for c in arg.chars() {
        match c {
            '\\' => slashes += 1,
            '"' => {
                out.extend(std::iter::repeat_n('\\', slashes * 2 + 1));
                out.push('"');
                slashes = 0;
            }
            _ => {
                out.extend(std::iter::repeat_n('\\', slashes));
                out.push(c);
                slashes = 0;
            }
        }
    }
    out.extend(std::iter::repeat_n('\\', slashes * 2));
    out.push('"');
}

/// The program a Run value starts: the text in the leading quotes, or up to the first space.
/// `None` for an empty value or an unclosed quote.
pub(super) fn run_value_program(value: &str) -> Option<String> {
    let value = value.trim_start();
    let program = match value.strip_prefix('"') {
        Some(rest) => rest.split_once('"')?.0,
        None => value.split_whitespace().next()?,
    };
    (!program.is_empty()).then(|| program.to_owned())
}

/// Whether a Startup approved value says the user turned the entry off: its first byte is odd
/// (2 and 6 on, 3 and 7 off). An empty value is not off. Pure, so tested on every host.
#[cfg_attr(not(windows), allow(dead_code))]
pub(super) fn approved_off(bytes: &[u8]) -> bool {
    bytes.first().is_some_and(|b| b & 1 == 1)
}

// ---- macOS ---------------------------------------------------------------------------------

/// `text` with `&`, `<`, `>`, `"` and `'` as XML entities.
fn xml_escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ => out.push(c),
        }
    }
    out
}

/// The text of XML character data with its entities read: the five named ones and numeric ones.
/// `None` for an entity that is none of these.
fn xml_unescape(text: &str) -> Option<String> {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        let (entity, after) = rest[at + 1..].split_once(';')?;
        out.push(match entity {
            "amp" => '&',
            "lt" => '<',
            "gt" => '>',
            "quot" => '"',
            "apos" => '\'',
            _ => {
                let n = match entity
                    .strip_prefix("#x")
                    .or_else(|| entity.strip_prefix("#X"))
                {
                    Some(hex) => u32::from_str_radix(hex, 16).ok()?,
                    None => entity.strip_prefix('#')?.parse().ok()?,
                };
                char::from_u32(n)?
            }
        });
        rest = after;
    }
    out.push_str(rest);
    Some(out)
}

/// The LaunchAgent plist of `label` that starts `program` with `args` at sign-in.
pub(super) fn launch_agent(label: &str, program: &str, args: &[&str]) -> Result<String, Error> {
    unix_absolute(program)?;
    let mut out = String::from(concat!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n",
        "<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n",
        "<plist version=\"1.0\">\n",
        "<dict>\n",
        "\t<key>Label</key>\n",
    ));
    out.push_str(&format!("\t<string>{}</string>\n", xml_escape(label)));
    out.push_str("\t<key>ProgramArguments</key>\n\t<array>\n");
    for word in std::iter::once(program).chain(args.iter().copied()) {
        out.push_str(&format!("\t\t<string>{}</string>\n", xml_escape(word)));
    }
    out.push_str(concat!(
        "\t</array>\n",
        "\t<key>RunAtLoad</key>\n",
        "\t<true/>\n",
        "\t<key>ProcessType</key>\n",
        "\t<string>Interactive</string>\n",
        "</dict>\n",
        "</plist>\n",
    ));
    Ok(out)
}

/// The program a LaunchAgent plist starts: the first string of `ProgramArguments`, or the string
/// of `Program`. `None` when there is neither (or it cannot be read).
pub(super) fn launch_agent_program(plist: &str) -> Option<String> {
    fn after_key<'a>(plist: &'a str, key: &str) -> Option<&'a str> {
        let (_, rest) = plist.split_once(&format!("<key>{key}</key>"))?;
        Some(rest.trim_start())
    }
    fn first_string(rest: &str) -> Option<String> {
        let rest = rest.strip_prefix("<string>")?;
        let (value, _) = rest.split_once("</string>")?;
        xml_unescape(value).filter(|v| !v.is_empty())
    }
    if let Some(rest) = after_key(plist, "ProgramArguments") {
        let array = rest.strip_prefix("<array>")?;
        let (array, _) = array.split_once("</array>")?;
        return first_string(array.trim_start());
    }
    first_string(after_key(plist, "Program")?)
}

/// Whether `launchctl print-disabled` output lists `label` as disabled: a line
/// `"<label>" => disabled` (macOS 13 and later) or `"<label>" => true` (earlier). Pure, so
/// tested on every host.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub(super) fn launchctl_disabled(output: &str, label: &str) -> bool {
    let quoted = format!("\"{label}\"");
    output.lines().any(|line| {
        line.split_once("=>").is_some_and(|(key, value)| {
            key.trim() == quoted && matches!(value.trim(), "true" | "disabled")
        })
    })
}

// ---- Linux ---------------------------------------------------------------------------------

/// The characters that make an `Exec=` argument need quotes (Desktop Entry specification,
/// "The Exec key").
const RESERVED: &[char] = &[
    ' ', '\t', '\n', '"', '\'', '\\', '>', '<', '~', '|', '&', ';', '$', '*', '?', '#', '(', ')',
    '`',
];

/// One `Exec=` word: quoted when it is empty or holds a reserved character (with `"`, `` ` ``,
/// `$` and `\` escaped inside the quotes), `%` doubled, then every backslash doubled for the
/// file's string rule, which a reader applies before the quoting.
fn exec_word(word: &str, out: &mut String) {
    let mut quoted = String::new();
    if word.is_empty() || word.contains(RESERVED) {
        quoted.push('"');
        for c in word.chars() {
            if matches!(c, '"' | '`' | '$' | '\\') {
                quoted.push('\\');
            }
            quoted.push(c);
        }
        quoted.push('"');
    } else {
        quoted.push_str(word);
    }
    out.push_str(&quoted.replace('%', "%%").replace('\\', "\\\\"));
}

/// A desktop entry string value: backslashes doubled (control characters were refused before).
fn desktop_string(text: &str) -> String {
    text.replace('\\', "\\\\")
}

/// The XDG autostart entry named `name` that starts `program` with `args`.
pub(super) fn desktop_entry(name: &str, program: &str, args: &[&str]) -> Result<String, Error> {
    unix_absolute(program)?;
    let mut exec = String::new();
    for (i, word) in std::iter::once(program)
        .chain(args.iter().copied())
        .enumerate()
    {
        if i > 0 {
            exec.push(' ');
        }
        exec_word(word, &mut exec);
    }
    Ok(format!(
        "[Desktop Entry]\nType=Application\nName={}\nExec={exec}\nX-GNOME-Autostart-enabled=true\n",
        desktop_string(name)
    ))
}

/// What [`classify`](super::classify) needs of a desktop entry.
pub(super) struct DesktopFields {
    /// The program of `Exec=`, its quoting and escapes read.
    pub(super) program: Option<String>,
    /// `Hidden=true` or `X-GNOME-Autostart-enabled=false`.
    pub(super) hidden: bool,
}

/// The fields of the `[Desktop Entry]` group of `text`; keys of other groups are ignored, and so
/// are comments and lines that are not `key=value`.
pub(super) fn desktop_fields(text: &str) -> DesktopFields {
    let mut fields = DesktopFields {
        program: None,
        hidden: false,
    };
    let mut in_entry = false;
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_entry = line == "[Desktop Entry]";
            continue;
        }
        if !in_entry || line.starts_with('#') {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let value = value.trim();
        match key.trim() {
            "Exec" => fields.program = exec_program(value),
            "Hidden" if value == "true" => fields.hidden = true,
            "X-GNOME-Autostart-enabled" if value == "false" => fields.hidden = true,
            _ => {}
        }
    }
    fields
}

/// The program of an `Exec=` value: the string escapes read (`\s`, `\n`, `\t`, `\r`, `\\`), then
/// the first word, unquoted, and `%%` as `%`. `None` for an empty value or an unclosed quote.
fn exec_program(value: &str) -> Option<String> {
    let mut unescaped = String::with_capacity(value.len());
    let mut chars = value.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            unescaped.push(c);
            continue;
        }
        match chars.next() {
            Some('s') => unescaped.push(' '),
            Some('n') => unescaped.push('\n'),
            Some('t') => unescaped.push('\t'),
            Some('r') => unescaped.push('\r'),
            Some('\\') => unescaped.push('\\'),
            Some(other) => {
                unescaped.push('\\');
                unescaped.push(other);
            }
            None => unescaped.push('\\'),
        }
    }
    let text = unescaped.trim_start();
    let mut word = String::new();
    if let Some(rest) = text.strip_prefix('"') {
        let mut chars = rest.chars();
        loop {
            match chars.next()? {
                '"' => break,
                '\\' => word.push(chars.next()?),
                c => word.push(c),
            }
        }
    } else {
        word.push_str(text.split([' ', '\t']).next()?);
    }
    let word = word.replace("%%", "%");
    (!word.is_empty()).then_some(word)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_windows_argument_reads_back_as_command_line_to_argv_reads_it() {
        // Each case against the rules of `CommandLineToArgvW`, read back by a second, plain
        // parser of those rules.
        fn parse(line: &str) -> Vec<String> {
            let mut out = Vec::new();
            let mut chars = line.chars().peekable();
            loop {
                while chars.peek() == Some(&' ') {
                    chars.next();
                }
                if chars.peek().is_none() {
                    return out;
                }
                let (mut word, mut quoted) = (String::new(), false);
                while let Some(&c) = chars.peek() {
                    if c == ' ' && !quoted {
                        break;
                    }
                    chars.next();
                    if c == '\\' {
                        let mut n = 1;
                        while chars.peek() == Some(&'\\') {
                            chars.next();
                            n += 1;
                        }
                        if chars.peek() == Some(&'"') {
                            word.extend(std::iter::repeat_n('\\', n / 2));
                            if n % 2 == 1 {
                                chars.next();
                                word.push('"');
                            }
                        } else {
                            word.extend(std::iter::repeat_n('\\', n));
                        }
                    } else if c == '"' {
                        quoted = !quoted;
                    } else {
                        word.push(c);
                    }
                }
                out.push(word);
            }
        }
        for arg in [
            "--tray",
            "",
            "a b",
            "say \"hi\"",
            r"C:\dir\",
            r"C:\my dir\",
            r#"a\"b"#,
            r"\\",
            "tab\there",
            "ünïcode ok",
        ] {
            let mut line = String::from("x ");
            windows_arg(arg, &mut line);
            assert_eq!(
                parse(&line),
                vec!["x".to_owned(), arg.to_owned()],
                "{arg:?}"
            );
        }
    }

    #[test]
    fn a_windows_path_is_absolute_only_with_a_drive_and_a_slash_or_as_a_share() {
        for yes in [r"C:\x.exe", "c:/x.exe", r"\\server\share\x.exe"] {
            assert!(windows_absolute(yes), "{yes}");
        }
        for no in ["x.exe", r"C:x.exe", r"\x.exe", "/usr/bin/x", "", "C:"] {
            assert!(!windows_absolute(no), "{no}");
        }
    }

    #[test]
    fn a_run_values_program_is_the_quoted_text_or_the_first_word() {
        assert_eq!(
            run_value_program(r#""C:\A B\x.exe" --tray"#).as_deref(),
            Some(r"C:\A B\x.exe")
        );
        assert_eq!(
            run_value_program(r"C:\x.exe --tray").as_deref(),
            Some(r"C:\x.exe")
        );
        assert_eq!(
            run_value_program("  C:\\x.exe").as_deref(),
            Some(r"C:\x.exe")
        );
        for none in ["", "   ", "\"unclosed", "\"\" x"] {
            assert_eq!(run_value_program(none), None, "{none:?}");
        }
    }

    #[test]
    fn a_startup_approved_value_is_off_when_its_first_byte_is_odd() {
        assert!(!approved_off(&[2, 0, 0, 0]));
        assert!(!approved_off(&[6]));
        assert!(approved_off(&[3, 0, 0]));
        assert!(approved_off(&[7]));
        assert!(!approved_off(&[]));
    }

    #[test]
    fn xml_text_reads_back_as_it_was_written() {
        for text in [
            "plain",
            "a & b < c > d \" e ' f",
            "&amp; literally",
            "ü€😀",
            "",
        ] {
            assert_eq!(xml_unescape(&xml_escape(text)).as_deref(), Some(text));
        }
        assert_eq!(xml_unescape("&#65;&#x42;&#X43;").as_deref(), Some("ABC"));
        for bad in ["&", "&nope;", "&#xZZ;", "&#1114112;", "a & b"] {
            assert_eq!(xml_unescape(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn a_plists_program_is_the_first_program_argument_or_the_program_key() {
        let ours = launch_agent("a.b", "/A & B/x", &["--tray"]).unwrap();
        assert_eq!(launch_agent_program(&ours).as_deref(), Some("/A & B/x"));
        let program_key = "<dict><key>Program</key>\n  <string>/bin/y</string></dict>";
        assert_eq!(launch_agent_program(program_key).as_deref(), Some("/bin/y"));
        for none in [
            "",
            "<plist/>",
            "<key>ProgramArguments</key><array/>",
            "<key>ProgramArguments</key><array></array>",
            "<key>ProgramArguments</key><array><string></string></array>",
            "<key>ProgramArguments</key><string>/x</string>",
            "<key>ProgramArguments</key><array><string>/x",
        ] {
            assert_eq!(launch_agent_program(none), None, "{none:?}");
        }
    }

    #[test]
    fn launchctl_lists_a_label_as_disabled_with_true_or_disabled() {
        let out = "disabled services = {\n\t\"com.a.on\" => enabled\n\t\"com.a.off\" => disabled\n\t\"com.a.old\" => true\n\t\"com.a.no\" => false\n}\n";
        assert!(launchctl_disabled(out, "com.a.off"));
        assert!(launchctl_disabled(out, "com.a.old"));
        assert!(!launchctl_disabled(out, "com.a.on"));
        assert!(!launchctl_disabled(out, "com.a.no"));
        assert!(!launchctl_disabled(out, "com.a"));
        assert!(!launchctl_disabled("", "com.a.off"));
        assert!(!launchctl_disabled("garbage => \u{0}", "com.a.off"));
    }

    #[test]
    fn an_exec_word_reads_back_as_the_specification_reads_it() {
        for word in [
            "/usr/bin/x",
            "--tray",
            "",
            "a b",
            "100%",
            "%f",
            r"back\slash",
            "say \"hi\" `now` $HOME",
            "~/x;y|z&(w)*?#<>'",
            "tab\there",
        ] {
            let mut exec = String::new();
            exec_word(word, &mut exec);
            assert_eq!(
                exec_program(&exec).unwrap_or_default(),
                word,
                "{word:?} as {exec}"
            );
        }
    }

    #[test]
    fn an_exec_value_with_escapes_of_its_own_is_read() {
        // `\s` is a space before the words are split, so it ends an unquoted word.
        assert_eq!(exec_program(r"/opt/a\sb --x").as_deref(), Some("/opt/a"));
        assert_eq!(
            exec_program(r#""/opt/a\sb" --x"#).as_deref(),
            Some("/opt/a b")
        );
        assert_eq!(
            exec_program(r#""/opt/a b" --x"#).as_deref(),
            Some("/opt/a b")
        );
        for none in ["", "   ", "\"unclosed", "\"ends in \\\\"] {
            assert_eq!(exec_program(none), None, "{none:?}");
        }
    }

    #[test]
    fn only_the_desktop_entry_group_is_read() {
        let text = "# c\n[Other]\nExec=/no\nHidden=true\n[Desktop Entry]\n Exec = /yes --a \nX-GNOME-Autostart-enabled=true\nbroken line\n";
        let f = desktop_fields(text);
        assert_eq!(f.program.as_deref(), Some("/yes"));
        assert!(!f.hidden);
        assert!(desktop_fields("[Desktop Entry]\nExec=/x\nHidden=true\n").hidden);
        assert!(
            desktop_fields("[Desktop Entry]\nExec=/x\nX-GNOME-Autostart-enabled=false\n").hidden
        );
        assert!(!desktop_fields("[Desktop Entry]\nExec=/x\nHidden=false\n").hidden);
        assert_eq!(desktop_fields("").program, None);
        assert_eq!(desktop_fields("Exec=/outside").program, None);
    }
}
