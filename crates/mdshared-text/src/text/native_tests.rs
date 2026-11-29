use super::*;
use crate::text::TextEngine;

#[test]
fn the_environment_switch_understands_on_and_off_and_ignores_the_rest() {
    for on in ["1", "on", "TRUE", " yes "] {
        assert_eq!(parse_switch(Some(on)), Some(true), "{on}");
    }
    for off in ["0", "Off", "false", "no\n"] {
        assert_eq!(parse_switch(Some(off)), Some(false), "{off}");
    }
    for other in ["", "2", "directwrite", "\u{0}"] {
        assert_eq!(parse_switch(Some(other)), None, "{other:?}");
    }
    assert_eq!(parse_switch(None), None);
}

#[test]
fn the_default_is_on_on_windows_only_and_new_engines_follow_it() {
    // Other tests make engines meanwhile; they do not depend on the default. No other test of
    // this crate sets it, so before the calls below it is still the environment's.
    assert_eq!(
        directwrite_default(),
        cfg!(windows) && env_switch().unwrap_or(true)
    );
    set_directwrite_default(false);
    let off = TextEngine::new(1 << 16);
    set_directwrite_default(true);
    let on = TextEngine::new(1 << 16);
    // Whatever the environment holds, the calls win.
    assert!(!off.directwrite());
    assert_eq!(on.directwrite(), cfg!(windows));
    // An engine's own switch wins, and off Windows it cannot be turned on.
    let mut e = TextEngine::new(1 << 16);
    e.set_directwrite(true);
    assert_eq!(e.directwrite(), cfg!(windows));
    e.set_directwrite(false);
    assert!(!e.directwrite());
}

#[test]
fn an_explicit_call_wins_over_the_environment() {
    for env in [None, Some(false), Some(true)] {
        let switch = Switch::new();
        assert_eq!(switch.get(|| env), env.unwrap_or(true), "unset, {env:?}");
        for on in [false, true, false] {
            switch.set(on);
            assert_eq!(switch.get(|| env), on, "set {on}, {env:?}");
        }
    }
}

#[test]
fn nonsense_blend_numbers_are_made_safe() {
    let nonsense = Blend {
        gamma: f32::NAN,
        contrast: f32::INFINITY,
        grey_contrast: -4.0,
        level: 7.0,
    }
    .sane();
    assert_eq!(nonsense.gamma, Blend::DEFAULT.gamma);
    assert_eq!(nonsense.contrast, 10.0);
    assert_eq!(nonsense.grey_contrast, 0.0);
    assert_eq!(nonsense.level, 1.0);
    assert_eq!(Blend::DEFAULT.sane(), Blend::DEFAULT);
    // Tables of nonsense are still tables: no coverage is no ink, full coverage is full ink.
    let t = Blend {
        gamma: f32::NEG_INFINITY,
        ..nonsense
    }
    .tables([1, 128, 255], false);
    for table in t.iter() {
        assert_eq!((table[0], table[255]), (0, 255));
    }
}

#[test]
fn the_tables_rise_with_coverage_and_keep_the_ends() {
    for ink in [[0, 0, 0], [255, 255, 255], [200, 30, 90], [128, 128, 128]] {
        for grey in [false, true] {
            for gamma in [1.0, 1.4, 1.8, 2.2] {
                let b = Blend {
                    gamma,
                    ..Blend::DEFAULT
                };
                let t = b.tables(ink, grey);
                for table in t.iter() {
                    assert_eq!((table[0], table[255]), (0, 255));
                    assert!(
                        table.windows(2).all(|w| w[0] <= w[1]),
                        "{ink:?} {grey} {gamma}"
                    );
                }
                if grey {
                    assert!(t[0] == t[1] && t[1] == t[2]);
                }
            }
        }
    }
}

#[test]
fn gamma_one_without_contrast_is_the_mask_itself() {
    let b = Blend {
        gamma: 1.0,
        contrast: 0.0,
        grey_contrast: 0.0,
        level: 1.0,
    };
    for ink in [[0, 0, 0], [255, 255, 255], [90, 160, 30]] {
        let t = b.tables(ink, false);
        for table in t.iter() {
            assert!(table.iter().enumerate().all(|(i, &v)| v as usize == i));
        }
    }
}

/// A second, plain computation of DirectWrite's blend for one value, in f64 and written out
/// from the published shader, to check the tables against.
fn reference(a: f64, ink: [f64; 3], channel: usize, gamma: f64, contrast: f64) -> f64 {
    let ratios: [f64; 4] = if gamma > 1.6 {
        [0.1469, -0.8911, 1.4644, -0.3234] // 1.8
    } else {
        [0.0739, -0.3963, 0.8167, -0.2287] // 1.4
    };
    let g = [
        ratios[0] / 4.0 * (65536.0 / 65025.0 * 4.0),
        ratios[1] / 4.0 * (256.0 / 255.0 * 4.0),
        ratios[2] / 4.0 * (65536.0 / 65025.0 * 4.0),
        ratios[3] / 4.0 * (256.0 / 255.0 * 4.0),
    ];
    let lightness = ink[0] * 0.30 + ink[1] * 0.59 + ink[2] * 0.11;
    let k = contrast * (4.0 * (0.75 - lightness)).clamp(0.0, 1.0);
    let c = a * (k + 1.0) / (a * k + 1.0);
    let f = ink[channel];
    c + c * (1.0 - c) * ((g[0] * f + g[1]) * c + (g[2] * f + g[3]))
}

#[test]
fn the_tables_are_directwrites_blend() {
    for (gamma, contrast) in [(1.8f32, 0.5f32), (1.4, 1.0)] {
        let b = Blend {
            gamma,
            contrast,
            ..Blend::DEFAULT
        };
        for ink in [[0u8, 0, 0], [255, 255, 255], [30, 120, 220], [250, 200, 0]] {
            let t = b.tables(ink, false);
            let f = ink.map(|c| f64::from(c) / 255.0);
            for (channel, table) in t.iter().enumerate() {
                for i in (0..=255).step_by(5) {
                    let want = reference(
                        i as f64 / 255.0,
                        f,
                        channel,
                        f64::from(gamma),
                        f64::from(contrast),
                    );
                    let want = (want.clamp(0.0, 1.0) * 255.0).round();
                    let got = f64::from(table[i]);
                    assert!(
                        (got - want).abs() <= 1.0,
                        "{ink:?} {channel} {i}: {got} vs {want}"
                    );
                }
            }
        }
    }
}

#[test]
fn light_ink_gets_less_enhanced_contrast_than_dark_ink() {
    // At gamma 1 the alpha correction is nothing, so only the contrast shows.
    let b = Blend {
        gamma: 1.0,
        contrast: 1.0,
        ..Blend::DEFAULT
    };
    let dark = b.tables([0, 0, 0], false);
    let mid = b.tables([180, 180, 180], false);
    let light = b.tables([255, 255, 255], false);
    assert!(dark[0][100] > mid[0][100] && mid[0][100] > light[0][100]);
    assert_eq!(light[0][100], 100);
}
