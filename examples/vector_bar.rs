//! Pixel-vector bar primitive demo (`BarStyle`).
//!
//! Shows a horizontal progress meter, a vertical scrollbar thumb, and a
//! multi-segment replay/duration timeline. Run:
//!   cargo run --example vector_bar
//! On Windows with `window` + `image`, pass an output path to also export PNG:
//!   cargo run --features image --example vector_bar -- bars.png

use canvat::{BarOrientation, BarSegment, BarStyle, Buffer, Color, Fill, Rect, Style};

fn build_buffer() -> Buffer {
    let mut buf = Buffer::new(64, 12);
    {
        let mut view = buf.view();
        view.fill_bg(view.rect(), Color::hex(0x070B12));
        view.print(
            2,
            1,
            "canvat BarStyle · pixel-vector bars",
            Style::new().fg(Color::hex(0xE8EEF7)).bold(),
        );

        // Progress meter with a slim inset track and end padding.
        let progress = BarStyle::from_styles(
            Style::new().fg(Color::hex(0x2E3A50)),
            Style::new().fg(Color::hex(0x3DD68C)),
        )
        .inset(0.25)
        .end_padding(0.25);
        progress.draw_progress_value(
            &mut view,
            Rect::new(2, 3, 48, 1),
            BarOrientation::Horizontal,
            42.5,
            100.0,
        );
        view.print(
            2,
            4,
            "Values 42.5 / 100",
            Style::new().fg(Color::hex(0x97ADC7)),
        );

        // Multi-segment total-duration timeline with fractional starts/lengths.
        let timeline = BarStyle::new(
            Fill::new(Color::hex(0x182235)),
            Fill::new(Color::hex(0x5AD2FF)),
        );
        timeline.draw_segments(
            &mut view,
            Rect::new(2, 6, 48, 1),
            BarOrientation::Horizontal,
            &[
                BarSegment::new(0.0, 12.5, Fill::new(Color::hex(0x3D7BFF))),
                BarSegment::new(14.0, 9.25, Fill::new(Color::hex(0x3DD68C))),
                BarSegment::new(25.0, 14.75, Fill::new(Color::hex(0xFFC857))),
                BarSegment::new(45.0, 3.5, Fill::new(Color::hex(0xFF5C7A))),
            ],
        );
        view.print(
            2,
            7,
            "Replay timeline",
            Style::new().fg(Color::hex(0x97ADC7)),
        );

        // Vertical scrollbar-style thumb (fractional start/length in lane cells).
        let scrollbar = BarStyle::from_styles(Style::new().dim(), Style::new().bold());
        scrollbar.draw_thumb(
            &mut view,
            Rect::new(59, 2, 1, 9),
            BarOrientation::Vertical,
            3.25,
            2.5,
        );
    }
    buf
}

fn main() -> canvat::Result<()> {
    let buf = build_buffer();
    println!(
        "built {}x{} buffer with {} vector layer(s)",
        buf.width(),
        buf.height(),
        buf.vectors().len()
    );

    #[cfg(all(windows, feature = "window", feature = "image"))]
    if let Some(path) = std::env::args().nth(1) {
        let options = canvat::RenderOptions::new()
            .font_height(16)
            .background(Color::hex(0x070B12));
        canvat::save_buffer_png(&buf, &options, &path)?;
        println!("wrote {path}");
    }
    Ok(())
}
