# A scrolling line for regularly sampled values

Use `mdshared_ui::live_chart` for sensor readings or transfer rates. The application
chooses the range, labels, sample interval and colours. A gap is a nonfinite value;
a zero is a reading. Call `draw_line` once per series, oldest sample first.
Use `Plot::point` to place a marker at the same offset as the line.

For a slide, keep the outgoing samples at the left. Start a `Scroll` at the
arrival of a reading. Add the previous remaining offset for an early arrival.
Set the plot offset from `Scroll::offset` at paint time. Pass the plot width
in device pixels divided by the interval count to `next_frame`. Schedule one
redraw at that deadline, not a repeating timer. Clear the scroll only after
painting offset zero. With reduced motion, paint that frame immediately.

Short lines use the painter. Dense lines combine the coverage of round-ended
segments in a temporary mask before blending. This approximates the painter's
antialiasing; it is not pixel identical. Above four megapixels or two million
candidate pixel visits, the painter takes over before the mask is applied.

Run `cargo run --release -p mdshared-ui --example live_chart` for a sensor trace
or `cargo test --release -p mdshared-ui live_chart_sheet -- --ignored` for both
palettes at 100% and 150%.

Windows: 15 Inbound graph tests passed with a local toolkit patch, including
timing, reduced motion, gaps, scrolling and hover. Linux and macOS not
run locally. The new chart has not been reviewed by a person.
