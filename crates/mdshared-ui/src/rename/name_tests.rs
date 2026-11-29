//! The name check on both platforms' rules, and the stem.

use super::*;
use Platform::{Unix, Windows};

const BOTH: [Platform; 2] = [Windows, Unix];

fn stem_of(name: &str) -> &str {
    &name[stem(name)]
}

#[test]
fn the_stem_is_the_text_before_the_last_dot() {
    assert_eq!(stem_of("notes.md"), "notes");
    assert_eq!(stem_of("archive.tar.gz"), "archive.tar");
    assert_eq!(stem_of("a.b"), "a");
    assert_eq!(stem_of("my notes (1).txt"), "my notes (1)");
    assert_eq!(stem_of("günlük.md"), "günlük");
    assert_eq!(stem_of("日本語.txt"), "日本語");
    assert_eq!(stem_of(".config.toml"), ".config");
    assert_eq!(stem_of("name."), "name");
    assert_eq!(stem_of("v1.2.3"), "v1.2");
}

#[test]
fn a_dot_file_and_a_name_without_a_dot_are_selected_whole() {
    for name in [".gitignore", "Makefile", "Inbox", "my folder", ".", "", "é"] {
        assert_eq!(stem(name), 0..name.len(), "{name:?}");
    }
    // Only the first dot leads; a second one is an extension's.
    assert_eq!(stem_of(".."), ".");
}

#[test]
fn the_stem_ends_on_a_character_boundary_of_any_text() {
    // A small LCG picks characters, some of them dots and some of several bytes.
    let alphabet = ['a', '.', 'é', '日', ' ', '🙂', '.'];
    let mut seed = 0x2545_f491u32;
    for _ in 0..2000 {
        let mut name = String::new();
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        for i in 0..(seed >> 28) {
            let pick = (seed >> (i * 3 % 24)) as usize % alphabet.len();
            name.push(alphabet[pick]);
        }
        let range = stem(&name);
        assert_eq!(range.start, 0);
        assert!(name.is_char_boundary(range.end), "{name:?}");
        // The plain way: everything before the last dot that is not the first character.
        let plain = name
            .char_indices()
            .filter(|&(i, c)| c == '.' && i > 0)
            .map(|(i, _)| i)
            .next_back()
            .unwrap_or(name.len());
        assert_eq!(range.end, plain, "{name:?}");
    }
}

#[test]
fn ordinary_names_pass_on_every_platform() {
    for name in [
        "notes.md",
        "Inbox",
        ".gitignore",
        "archive.tar.gz",
        "my notes (1).txt",
        "günlük",
        "日本語.txt",
        " leading space",
        "a",
        "...a",
        "console",
        "com",
        "COM10",
        "COM0",
        "LPT",
        "nul_",
        "auxiliary.txt",
        "🙂",
    ] {
        for platform in BOTH {
            assert_eq!(check_name(name, platform), Ok(()), "{name:?} {platform:?}");
        }
    }
}

#[test]
fn an_empty_name_or_one_of_only_spaces_is_refused_everywhere() {
    for name in ["", " ", "   ", "\t", " \u{a0} ", "\u{3000}"] {
        for platform in BOTH {
            assert_eq!(check_name(name, platform), Err(Refusal::Empty), "{name:?}");
        }
    }
}

#[test]
fn dot_and_dot_dot_are_refused_everywhere() {
    for name in [".", ".."] {
        for platform in BOTH {
            assert_eq!(check_name(name, platform), Err(Refusal::Dots));
        }
    }
    // Three dots are a name on Unix, and end with a dot on Windows.
    assert_eq!(check_name("...", Unix), Ok(()));
    assert_eq!(check_name("...", Windows), Err(Refusal::TrailingDot));
}

#[test]
fn a_slash_and_nul_are_refused_everywhere() {
    for platform in BOTH {
        for name in ["a/b", "/", "/a", "a/"] {
            assert_eq!(
                check_name(name, platform),
                Err(Refusal::Forbidden('/')),
                "{name:?}"
            );
        }
        for name in ["a\0b", "\0", "a\0"] {
            assert_eq!(
                check_name(name, platform),
                Err(Refusal::Control),
                "{name:?}"
            );
        }
    }
}

#[test]
fn windows_refuses_its_own_characters_and_unix_takes_them() {
    for c in ['<', '>', ':', '"', '\\', '|', '?', '*'] {
        for name in [format!("a{c}b"), format!("{c}a"), format!("a{c}")] {
            assert_eq!(
                check_name(&name, Windows),
                Err(Refusal::Forbidden(c)),
                "{name:?}"
            );
            assert_eq!(check_name(&name, Unix), Ok(()), "{name:?}");
        }
    }
    // The first refused character is the one reported.
    assert_eq!(check_name("a?b*c", Windows), Err(Refusal::Forbidden('?')));
}

#[test]
fn windows_refuses_every_control_character_and_unix_only_nul() {
    for code in 1u32..0x20 {
        let c = char::from_u32(code).unwrap();
        let name = format!("a{c}b");
        assert_eq!(check_name(&name, Windows), Err(Refusal::Control), "{code}");
        assert_eq!(check_name(&name, Unix), Ok(()), "{code}");
    }
    // DEL is a name's character on both.
    assert_eq!(check_name("a\u{7f}b", Windows), Ok(()));
}

#[test]
fn windows_refuses_a_trailing_dot_or_space_and_unix_takes_them() {
    for (name, why) in [
        ("notes.", Refusal::TrailingDot),
        ("notes..", Refusal::TrailingDot),
        ("notes ", Refusal::TrailingSpace),
        ("notes. ", Refusal::TrailingSpace),
        ("notes .", Refusal::TrailingDot),
    ] {
        assert_eq!(check_name(name, Windows), Err(why), "{name:?}");
        assert_eq!(check_name(name, Unix), Ok(()), "{name:?}");
    }
}

#[test]
fn windows_refuses_device_names_with_or_without_an_extension_in_any_case() {
    let mut names: Vec<String> = ["CON", "PRN", "AUX", "NUL", "CONIN$", "CONOUT$"]
        .iter()
        .map(|s| s.to_string())
        .collect();
    for n in 1..=9 {
        names.push(format!("COM{n}"));
        names.push(format!("LPT{n}"));
    }
    for sup in ['¹', '²', '³'] {
        names.push(format!("COM{sup}"));
        names.push(format!("LPT{sup}"));
    }
    assert_eq!(names.len(), 30);
    for name in &names {
        let lower = name.to_lowercase();
        let mixed: String = name
            .chars()
            .enumerate()
            .map(|(i, c)| {
                if i % 2 == 0 {
                    c.to_ascii_lowercase()
                } else {
                    c
                }
            })
            .collect();
        for form in [
            name.clone(),
            lower,
            mixed,
            format!("{name}.txt"),
            format!("{name}.tar.gz"),
            format!("{name} .txt"),
        ] {
            assert_eq!(
                check_name(&form, Windows),
                Err(Refusal::Reserved),
                "{form:?}"
            );
            assert_eq!(check_name(&form, Unix), Ok(()), "{form:?}");
        }
    }
}

#[test]
fn names_that_only_look_like_device_names_pass_on_windows() {
    for name in [
        "CONSOLE",
        "CON1",
        "COM",
        "COM10",
        "COM0",
        "LPT0",
        "LPT12",
        "NULL",
        "AUX2",
        "PRNT",
        "_CON",
        "a.CON",
        "notes.NUL",
        "COM1x",
        "COMA",
        "CON$",
    ] {
        assert_eq!(check_name(name, Windows), Ok(()), "{name:?}");
    }
}

#[test]
fn the_length_limit_is_utf16_units_on_windows_and_bytes_elsewhere() {
    let ascii = "a".repeat(255);
    for platform in BOTH {
        assert_eq!(check_name(&ascii, platform), Ok(()));
        assert_eq!(
            check_name(&format!("{ascii}a"), platform),
            Err(Refusal::TooLong)
        );
    }
    // "é" is one UTF-16 unit and two bytes.
    let accents = "é".repeat(255);
    assert_eq!(check_name(&accents, Windows), Ok(()));
    assert_eq!(check_name(&accents, Unix), Err(Refusal::TooLong));
    assert_eq!(check_name(&"é".repeat(127), Unix), Ok(()));
    assert_eq!(check_name(&"é".repeat(128), Unix), Err(Refusal::TooLong));
    assert_eq!(check_name(&"é".repeat(256), Windows), Err(Refusal::TooLong));
    // An emoji is two UTF-16 units and four bytes.
    assert_eq!(check_name(&"🙂".repeat(127), Windows), Ok(()));
    assert_eq!(
        check_name(&"🙂".repeat(128), Windows),
        Err(Refusal::TooLong)
    );
    assert_eq!(check_name(&"🙂".repeat(63), Unix), Ok(()));
    assert_eq!(check_name(&"🙂".repeat(64), Unix), Err(Refusal::TooLong));
}

#[test]
fn the_first_reason_in_the_documented_order_is_the_one_given() {
    // A refused character comes before the trailing dot, the device name and the length.
    assert_eq!(check_name("NUL?.", Windows), Err(Refusal::Forbidden('?')));
    assert_eq!(check_name("NUL.", Windows), Err(Refusal::TrailingDot));
    let long_device = format!("NUL.{}", "a".repeat(300));
    assert_eq!(check_name(&long_device, Windows), Err(Refusal::Reserved));
    let long_slash = format!("{}/", "a".repeat(300));
    assert_eq!(check_name(&long_slash, Unix), Err(Refusal::Forbidden('/')));
}

#[test]
fn every_refusal_has_a_sentence_and_a_refused_character_is_named_in_it() {
    let all = [
        Refusal::Empty,
        Refusal::Dots,
        Refusal::Forbidden('?'),
        Refusal::Control,
        Refusal::TrailingDot,
        Refusal::TrailingSpace,
        Refusal::Reserved,
        Refusal::TooLong,
    ];
    let mut seen = std::collections::HashSet::new();
    for refusal in all {
        let message = refusal.message();
        assert!(message.len() > 8, "{refusal:?}");
        assert!(seen.insert(message), "{refusal:?} repeats a sentence");
    }
    assert!(Refusal::Forbidden('|').message().ends_with('|'));
}

#[test]
fn the_host_platform_is_the_one_the_program_was_built_for() {
    assert_eq!(Platform::HOST == Windows, cfg!(windows));
}
