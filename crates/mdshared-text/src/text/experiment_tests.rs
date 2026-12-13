//! These test the toolkit's own rasteriser, so every engine here is made with
//! `TextEngine::toolkit` (DirectWrite off on Windows).

use super::super::tests::paragraph;
use super::super::*;

const WORDS: &str = "Settings il1|O0 Wi-Fi & Bluetooth 0123456789";

/// `WORDS` at `size` device px in `ink` on `ground`, drawn by an engine with `experiment`.
fn draw(experiment: Experiment, size: f32, ink: [u8; 3], ground: [u8; 3]) -> Bitmap {
    let layout = paragraph(WORDS, size, 2000.0, [ink[0], ink[1], ink[2], 255]);
    let mut engine = TextEngine::toolkit(4 << 20);
    engine.set_experiment(experiment);
    let mut fb = Bitmap::new(layout.width().ceil() as u32 + 8, layout.height() as u32 + 8);
    fb.clear(ground);
    engine.draw_layout(&mut fb, &layout, 3.4, 2.0);
    fb
}

/// The sum of the green channel: more light ink on a dark ground makes it grow.
fn green(b: &Bitmap) -> u64 {
    b.pixels.iter().skip(1).step_by(4).map(|&c| c as u64).sum()
}

const DARK_INK: ([u8; 3], [u8; 3]) = ([30, 30, 30], [250, 250, 250]);
const LIGHT_INK: ([u8; 3], [u8; 3]) = ([235, 235, 235], [32, 32, 32]);

#[test]
fn the_default_experiment_is_todays_drawing_and_going_back_to_it_restores_it() {
    for (ink, ground) in [DARK_INK, LIGHT_INK] {
        let today = draw(Experiment::default(), 13.0, ink, ground);
        let layout = paragraph(WORDS, 13.0, 2000.0, [ink[0], ink[1], ink[2], 255]);
        let mut engine = TextEngine::toolkit(4 << 20);
        engine.set_experiment(Experiment {
            whole_pixel_below: 99.0,
            light_below: 99.0,
            darken: 0.5,
            light_blend: Some((2.0, 0.5)),
            blend: Some((1.8, 1.0)),
            cleartype_level: 0.3,
            subpixel: None,
        });
        let mut other = Bitmap::new(today.width, today.height);
        other.clear(ground);
        engine.draw_layout(&mut other, &layout, 3.4, 2.0);
        assert!(other.pixels != today.pixels, "the switches changed nothing");
        engine.set_experiment(Experiment::default());
        assert_eq!(engine.experiment(), Experiment::default());
        assert_eq!(engine.stats.entries, 0, "a change empties the cache");
        other.clear(ground);
        engine.draw_layout(&mut other, &layout, 3.4, 2.0);
        assert!(other.pixels == today.pixels);
    }
}

#[test]
fn whole_pixel_positions_use_phase_zero_only_under_the_size_given() {
    let layout = paragraph(WORDS, 13.0, 2000.0, [0, 0, 0, 255]);
    let phases = |below: f32| {
        let mut engine = TextEngine::toolkit(4 << 20);
        engine.set_experiment(Experiment {
            whole_pixel_below: below,
            ..Experiment::default()
        });
        let mut fb = Bitmap::new(400, 30);
        engine.draw_layout(&mut fb, &layout, 3.4, 2.0);
        let mut subs: Vec<u8> = engine.map.keys().map(|k| k.sub).collect();
        subs.sort_unstable();
        subs.dedup();
        subs
    };
    assert_eq!(phases(14.0), vec![0]);
    assert!(phases(13.0).len() > 1, "13 px is not under 13 px");
    assert!(phases(0.0).len() > 1);
}

#[test]
fn stem_darkening_widens_a_glyph_by_about_the_width_given() {
    let layout = paragraph("l", 40.0, 200.0, [255, 255, 255, 255]);
    let run = layout
        .lines()
        .flat_map(|l| l.items().collect::<Vec<_>>())
        .find_map(|i| match i {
            PositionedLayoutItem::GlyphRun(r) => Some(r),
            _ => None,
        })
        .unwrap();
    let font = run.run().font().clone();
    let glyph = run.positioned_glyphs().next().unwrap().id as u16;
    let ink = |sub: u8| {
        let mut engine = TextEngine::toolkit(4 << 20);
        engine.set_subpixel(Subpixel::None);
        engine.set_experiment(Experiment {
            light_below: 99.0,
            darken: 1.0,
            ..Experiment::default()
        });
        let key = Key {
            font: font.data.id(),
            index: font.index,
            glyph,
            size: 40f32.to_bits(),
            sub,
            coords: 0,
            skew: 0,
        };
        let entry = engine.raster(key, &font, std::iter::empty(), 40.0).unwrap();
        let area = entry.data.iter().map(|&c| f64::from(c)).sum::<f64>() / 3.0 / 255.0;
        let middle = |e: &Entry| {
            let (mut sum, mut weight) = (0.0, 0.0);
            for (i, &c) in e.data.iter().step_by(3).enumerate() {
                let x = (i as u32 % e.w) as f64 + f64::from(e.left) + 0.5;
                sum += x * f64::from(c);
                weight += f64::from(c);
            }
            sum / weight
        };
        (area, entry.h as f64, middle(&entry))
    };
    let (plain, height, plain_middle) = ink(0);
    let (dark, _, dark_middle) = ink(4);
    let added = (dark - plain) / height;
    assert!(
        (0.7..=1.3).contains(&added),
        "1 px of darkening added {added} px of width"
    );
    assert!(
        (dark_middle - plain_middle).abs() < 0.15,
        "the glyph moved from {plain_middle} to {dark_middle}"
    );
}

#[test]
fn the_light_text_switches_leave_dark_text_and_large_text_alone() {
    let light_on = Experiment {
        light_below: 14.0,
        darken: 0.4,
        light_blend: Some((2.0, 0.5)),
        ..Experiment::default()
    };
    let (ink, ground) = DARK_INK;
    assert!(
        draw(light_on, 13.0, ink, ground).pixels
            == draw(Experiment::default(), 13.0, ink, ground).pixels
    );
    let (ink, ground) = LIGHT_INK;
    assert!(
        draw(light_on, 15.0, ink, ground).pixels
            == draw(Experiment::default(), 15.0, ink, ground).pixels
    );
    let today = draw(Experiment::default(), 13.0, ink, ground);
    for experiment in [
        Experiment {
            light_blend: None,
            ..light_on
        },
        Experiment {
            darken: 0.0,
            ..light_on
        },
    ] {
        let got = draw(experiment, 13.0, ink, ground);
        assert!(green(&got) > green(&today), "{experiment:?}");
    }
}

#[test]
fn cleartype_level_zero_is_grey_and_a_blend_changes_the_ink() {
    let (ink, ground) = DARK_INK;
    let grey = draw(
        Experiment {
            cleartype_level: 0.0,
            ..Experiment::default()
        },
        13.0,
        ink,
        ground,
    );
    assert!(
        grey.pixels
            .as_chunks::<4>()
            .0
            .iter()
            .all(|p| p[0] == p[1] && p[1] == p[2])
    );
    let today = draw(Experiment::default(), 13.0, ink, ground);
    let blended = draw(
        Experiment {
            blend: Some((1.8, 1.0)),
            ..Experiment::default()
        },
        13.0,
        ink,
        ground,
    );
    assert!(blended.pixels != today.pixels);
}

#[test]
fn nonsense_switches_draw_as_today() {
    let (ink, ground) = LIGHT_INK;
    let today = draw(Experiment::default(), 13.0, ink, ground);
    for nonsense in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, -3.0] {
        let got = draw(
            Experiment {
                whole_pixel_below: nonsense.min(0.0),
                light_below: nonsense.min(0.0),
                darken: nonsense,
                light_blend: Some((nonsense, nonsense)),
                blend: Some((nonsense, nonsense)),
                cleartype_level: if nonsense.is_nan() { nonsense } else { 1.0 },
                subpixel: None,
            },
            13.0,
            ink,
            ground,
        );
        assert!(got.pixels == today.pixels, "{nonsense}");
    }
}

#[test]
fn a_subpixel_mode_in_the_experiment_switches_the_engine() {
    let mut engine = TextEngine::toolkit(1 << 20);
    engine.set_experiment(Experiment {
        subpixel: Some(Subpixel::Bgr),
        ..Experiment::default()
    });
    assert_eq!(engine.subpixel(), Subpixel::Bgr);
    engine.set_experiment(Experiment::default());
    assert_eq!(
        engine.subpixel(),
        Subpixel::Bgr,
        "None leaves the mode alone"
    );
}
