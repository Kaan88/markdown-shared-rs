//! Render a scrolling sensor chart without a window, network or application state.
//! Run with cargo run -p mdshared-ui --example live_chart.
use mdshared_text::Bitmap;
use mdshared_ui::{
    anim::{Clock, ManualClock},
    gfx::{Gfx, Painter, Rect},
    live_chart::{Plot, Scroll, draw_line},
    theme::DARK,
};
use std::time::Duration;

fn main() -> std::io::Result<()> {
    let clock = ManualClock::new();
    let scroll = Scroll::new(clock.now(), Duration::from_secs(1), 1.).unwrap();
    clock.advance_ms(500);
    let mut image = Bitmap::new(720, 200);
    let mut gfx = Gfx::new();
    let mut p = Painter::new(&mut image, &mut gfx, 1.);
    p.fill(Rect::new(0., 0., 720., 200.), DARK.pane);
    let plot = Plot {
        area: Rect::new(20., 20., 680., 160.),
        intervals: 240,
        offset: scroll.offset(clock.now(), false),
        min: -1.,
        max: 1.,
    };
    // One extra reading on the left stays in view until the slide ends.
    let values: Vec<_> = (0..242)
        .map(|i| {
            if (70..76).contains(&i) {
                f64::NAN
            } else {
                (i as f64 * 0.12).sin()
            }
        })
        .collect();
    draw_line(&mut p, plot.area, plot, &values, 2., DARK.accent);
    // A window would arm one timer for the next frame, then discard the
    // scroll once it has painted the zero offset.
    println!(
        "Next frame: {:?}",
        scroll.next_frame(clock.now(), 680. / 240., false)
    );
    std::fs::create_dir_all("target/specimen")?;
    image.write_png(std::path::Path::new("target/specimen/live-chart.png"))
}
