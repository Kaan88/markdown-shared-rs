//! How many cells a character takes: one, two for the wide characters of East Asian scripts and
//! for emoji, none for marks that combine with the character before them; and which characters
//! join the one before them into one cluster.
//!
//! The widths are the Unicode data's, from the `unicode-width` crate, which programs written in
//! Rust use too. A cluster is counted as today's full-screen programs and terminals count it: an
//! emoji with a skin tone, one asked for with a variation selector and a family joined by
//! zero-width joiners take two cells each. A program that adds up the widths of single
//! characters instead (many written against the C library do) counts more for these, and its line
//! is then off by the difference.
//!
//! Deliberately not here: the wide reading of characters of ambiguous width (they take one
//! cell), and the flags, whose two letters stay two characters of one cell each.

use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

/// Joins emoji into one.
pub(crate) const ZWJ: char = '\u{200D}';
/// Asks for the emoji form of the character before it.
const VS16: char = '\u{FE0F}';
/// The most bytes that join one character. A family of four with skin tones takes 37.
pub(crate) const MAX_MARKS: usize = 64;

/// The cells `c` takes on a terminal when it stands by itself: 0, 1 or 2. ASCII is answered
/// without a search, its controls as 1 (a screen never prints them); the other controls are 0.
pub fn char_width(c: char) -> u8 {
    if c.is_ascii() {
        return 1;
    }
    c.width().map_or(0, |w| w.min(2) as u8)
}

/// The cells a string takes: the sum over its characters, where a character that joins the one
/// before it (a combining mark, a skin tone, the next emoji after a zero-width joiner) adds
/// nothing, and one asked for in its emoji form takes two. It goes by the rules of the
/// [`Screen`](crate::Screen), one character at a time, also in what a character keeps of a long
/// run of marks, so its time grows with the length of the string only.
pub fn str_width(s: &str) -> usize {
    let (mut total, mut width, mut joiner) = (0, 0u8, false);
    let (mut cluster, mut first) = (String::new(), 0);
    for c in s.chars() {
        let own = char_width(c);
        let after_joiner = std::mem::take(&mut joiner);
        if own == 0 && cluster.is_empty() {
            continue;
        }
        if (own == 0 || after_joiner || is_skin_tone(c))
            && let Some(w) = joined(&cluster, width, c)
        {
            if own == 0 && !is_kept(&cluster, c) {
                continue;
            }
            joiner = c == ZWJ;
            if cluster.len() - first + c.len_utf8() <= MAX_MARKS {
                cluster.push(c);
            }
            width = w;
            continue;
        }
        total += width as usize;
        cluster.clear();
        cluster.push(c);
        (width, first) = (own, c.len_utf8());
    }
    total + width as usize
}

/// A skin tone: a wide character by itself, a part of the emoji it follows.
pub(crate) fn is_skin_tone(c: char) -> bool {
    ('\u{1F3FB}'..='\u{1F3FF}').contains(&c)
}

/// Whether `c` joins `cluster`, a character with what already joined it, that takes `width`
/// cells: the cells the two take together, or `None` when `c` is a character of its own.
pub(crate) fn joined(cluster: &str, width: u8, c: char) -> Option<u8> {
    if cluster.is_empty() {
        return None;
    }
    let own = char_width(c);
    if own == 0 {
        return Some(if c == VS16 && width == 1 && emoji_form(cluster, c) == 2 {
            2
        } else {
            width
        });
    }
    // Only an emoji sequence makes one of two characters that each take room; the crate also
    // counts some letters together (Arabic lam and alef), which programs do not.
    let Some(before) = cluster.strip_suffix(ZWJ) else {
        return (is_skin_tone(c) && emoji_form(cluster, c) < cluster.width() + own as usize)
            .then_some(2);
    };
    // The emoji before the joiner decides, not all that came before it. Both sides have to be
    // emoji: two letters of one cell also make two, and some scripts put a joiner between letters.
    let last = as_emoji(before.rsplit(ZWJ).next().unwrap_or_default())?;
    let next = as_emoji(c.encode_utf8(&mut [0; 4]))?;
    (format!("{last}{ZWJ}{next}").width() == 2).then_some(2)
}

/// `s` as an emoji of two cells, or `None` when it is none. A symbol of one cell (the signs for man
/// and woman, the arrows, the heart) is one only by the selector that follows it, which may not
/// have come yet or was left out: it is given one. ASCII, of which the digits have such a form for
/// the keycaps, is none.
fn as_emoji(s: &str) -> Option<String> {
    let mut emoji = s.to_string();
    if s.width() == 1 && !s.is_ascii() {
        emoji.push(VS16);
    }
    (emoji.width() == 2).then_some(emoji)
}

/// The cells the crate counts for `cluster` and `c` after it.
fn emoji_form(cluster: &str, c: char) -> usize {
    let mut s = String::with_capacity(cluster.len() + 4);
    s.push_str(cluster);
    s.push(c);
    s.width()
}

/// Whether a character of no width is worth keeping on the cluster it joins. Direction marks,
/// zero-width spaces and the other characters that only steer text say nothing in a grid, and
/// what copies the text would carry them along unseen; so would a run of variation selectors, or
/// tags anywhere but on the flag they are for. These are dropped.
pub(crate) fn is_kept(cluster: &str, c: char) -> bool {
    let selector = |c: char| matches!(c, '\u{FE00}'..='\u{FE0F}' | '\u{E0100}'..='\u{E01EF}');
    match c {
        '\u{AD}'
        | '\u{61C}'
        | '\u{180E}'
        | '\u{200B}'
        | '\u{200E}'..='\u{200F}'
        | '\u{2028}'..='\u{202E}'
        | '\u{2060}'..='\u{206F}'
        | '\u{FEFF}'
        | '\u{FFF0}'..='\u{FFFB}' => false,
        // The flags of England, Scotland and Wales: a black flag and tags.
        '\u{E0020}'..='\u{E007F}' => cluster.starts_with('\u{1F3F4}'),
        '\u{E0000}'..='\u{E0FFF}' if !selector(c) => false,
        _ if selector(c) => !cluster.ends_with(selector),
        _ => !c.is_control(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn widths_of_the_usual_characters() {
        for c in [
            'a',
            ' ',
            '~',
            'é',
            'ß',
            'Ж',
            '─',
            '│',
            '→',
            '€',
            '\u{fffd}',
            '\u{1f5a5}',
        ] {
            assert_eq!(char_width(c), 1, "{c}");
        }
        for c in [
            '漢',
            'あ',
            'カ',
            '한',
            '，',
            'Ａ',
            '😀',
            '🚀',
            '🦀',
            '⌚',
            '✅',
            '\u{17000}',
            '🟢',
        ] {
            assert_eq!(char_width(c), 2, "{c}");
        }
        for c in [
            '\u{0301}', '\u{200d}', '\u{fe0f}', '\u{200b}', '\u{feff}', '\u{9c1}', '\u{1161}',
            '\u{85}',
        ] {
            assert_eq!(char_width(c), 0, "{:x}", c as u32);
        }
        assert_eq!(str_width("ab漢字e\u{0301}"), 7);
        assert_eq!(str_width(""), 0);
    }

    #[test]
    fn no_character_takes_more_than_two_cells() {
        for c in (0..=0x10_ffffu32).filter_map(char::from_u32) {
            assert!(char_width(c) <= 2, "{:x}", c as u32);
        }
    }

    #[test]
    fn a_cluster_is_counted_once() {
        for (s, want) in [
            ("\u{1f44d}\u{1f3fd}", 2),                          // thumbs up, skin tone
            ("\u{2764}\u{fe0f}", 2),                            // heart, as an emoji
            ("\u{2764}", 1),                                    // and as text
            ("\u{1f5a5}\u{fe0f}", 2),                           // desktop computer
            ("\u{1f468}\u{200d}\u{1f469}\u{200d}\u{1f467}", 2), // family
            ("\u{2764}\u{fe0f}\u{200d}\u{1f525}", 2),           // heart on fire
            ("1\u{fe0f}\u{20e3}", 2),                           // keycap
            ("\u{1f1f9}\u{1f1f7}", 2),                          // flag, as two letters
            ("\u{1100}\u{1161}\u{11a8}", 2),                    // Korean, decomposed
            ("\u{995}\u{9c1}", 1),                              // Bengali ku
            ("\u{995}\u{9bf}", 2), // Bengali ki: this vowel sign has a cell of its own
            ("\u{644}\u{627}", 2), // Arabic lam, alef
            ("a\u{1f3fd}", 3),     // a skin tone on no emoji
            ("a\u{200d}b", 2),     // a joiner between letters
            ("\u{301}a", 1),       // a mark with nothing before it
            ("\u{1f3fd}", 2),
            ("\u{1f467}\u{200d}1", 3), // a joiner before a digit, a letter, a wide letter
            ("\u{1f467}\u{200d}\u{e9}", 3),
            ("\u{1f467}\u{200d}\u{6f22}", 4),
            ("a\u{200d}\u{2642}\u{fe0f}", 3), // and a sign joined to a letter
            ("\u{6f22}\u{200d}\u{2642}", 3),
        ] {
            assert_eq!(str_width(s), want, "{s:?} {}", s.escape_unicode());
        }
    }

    /// One or more of every kind in Unicode's list of joined emoji, by the part that is a symbol
    /// of one cell by itself. Each takes two cells, with its selectors and without.
    #[test]
    fn joined_emoji_with_signs_for_parts_are_one_character() {
        for s in [
            "\u{1f937}\u{200d}\u{2642}\u{fe0f}",          // man shrugging
            "\u{1f937}\u{1f3fd}\u{200d}\u{2640}\u{fe0f}", // woman, with a skin tone
            "\u{1f468}\u{200d}\u{2695}\u{fe0f}",          // health worker
            "\u{1f469}\u{200d}\u{2696}\u{fe0f}",          // judge
            "\u{1f9d1}\u{200d}\u{2708}\u{fe0f}",          // pilot
            "\u{1f3f4}\u{200d}\u{2620}\u{fe0f}",          // pirate flag
            "\u{1f3f3}\u{fe0f}\u{200d}\u{26a7}\u{fe0f}",  // transgender flag
            "\u{1f3f3}\u{fe0f}\u{200d}\u{1f308}",         // rainbow flag
            "\u{1f43b}\u{200d}\u{2744}\u{fe0f}",          // polar bear
            "\u{1f636}\u{200d}\u{1f32b}\u{fe0f}",         // face in clouds
            "\u{1f441}\u{fe0f}\u{200d}\u{1f5e8}\u{fe0f}", // eye in a speech bubble
            "\u{1f575}\u{fe0f}\u{200d}\u{2642}\u{fe0f}",  // detective
            "\u{26f9}\u{1f3fe}\u{200d}\u{2640}\u{fe0f}",  // a ball, a skin tone, a sign
            "\u{1f642}\u{200d}\u{2194}\u{fe0f}",          // shaking head
            "\u{1f3c3}\u{1f3fd}\u{200d}\u{2640}\u{fe0f}\u{200d}\u{27a1}\u{fe0f}", // runner, right
            "\u{26d3}\u{fe0f}\u{200d}\u{1f4a5}",          // broken chain
            "\u{1f469}\u{200d}\u{2764}\u{fe0f}\u{200d}\u{1f48b}\u{200d}\u{1f468}", // kiss
            "\u{1f9d1}\u{1f3fb}\u{200d}\u{1f91d}\u{200d}\u{1f9d1}\u{1f3ff}", // holding hands
        ] {
            assert_eq!(str_width(s), 2, "{s:?} {}", s.escape_unicode());
            let bare = s.replace(VS16, "");
            assert_eq!(str_width(&bare), 2, "{}", bare.escape_unicode());
            // What comes after it is a character of its own.
            assert_eq!(str_width(&format!("{s}{s}a")), 5, "{}", s.escape_unicode());
        }
    }

    /// Sinhala and Hindi put the joiner between letters in everyday words.
    #[test]
    fn letters_around_a_joiner_stay_characters_of_their_own() {
        for (s, want) in [
            (
                "\u{dbd}\u{d9a}\u{dca}\u{200d}\u{dc2}\u{dca}\u{200d}\u{dba}\u{dba}",
                5,
            ),
            ("\u{dc1}\u{dca}\u{200d}\u{dbb}", 2),
            ("\u{915}\u{94d}\u{200d}\u{937}\u{94d}\u{200d}\u{92f}", 3),
            ("\u{e9}\u{200d}\u{e9}\u{200d}\u{e9}", 3),
            ("\u{2500}\u{200d}\u{2500}", 2),
            ("a\u{200d}\u{e9}", 2),
        ] {
            assert_eq!(str_width(s), want, "{}", s.escape_unicode());
        }
        // No character at all joins a letter behind a joiner.
        for c in (0..=0x10_ffffu32).filter_map(char::from_u32) {
            if char_width(c) > 0 {
                for before in ["\u{e9}\u{200d}", "\u{915}\u{94d}\u{200d}"] {
                    assert_eq!(joined(before, 1, c), None, "{:x}", c as u32);
                }
            }
        }
    }

    #[test]
    fn a_long_run_of_marks_is_counted_in_the_time_its_length_asks() {
        // Millions of steps; were each to read all before it, this would take hours.
        for unit in ["\u{fe0f}", "\u{301}"] {
            let s = format!("\u{1f469}{}", unit.repeat(1_000_000));
            assert_eq!(str_width(&s), 2, "{}", unit.escape_unicode());
        }
        // Past the most one character keeps, the next emoji starts another.
        let s = format!("\u{1f469}{}", "\u{200d}\u{1f469}".repeat(1_000_000));
        assert!((4..2_000_000).contains(&str_width(&s)));
    }

    #[test]
    fn what_only_steers_text_or_hides_in_it_is_not_kept() {
        for c in "\u{ad}\u{200b}\u{200e}\u{202e}\u{2066}\u{feff}\u{85}\u{e0041}\u{e0001}".chars() {
            assert_eq!(char_width(c), 0, "{:x}", c as u32);
            assert!(!is_kept("a", c), "{:x}", c as u32);
        }
        for c in "\u{301}\u{200d}\u{200c}\u{fe0f}\u{20e3}\u{9bf}\u{e0100}".chars() {
            assert!(is_kept("a", c), "{:x}", c as u32);
        }
        // One variation selector, and tags on the black flag only.
        assert!(!is_kept("a\u{fe0f}", '\u{fe00}'));
        assert!(is_kept("\u{1f3f4}", '\u{e0067}'));
    }
}
