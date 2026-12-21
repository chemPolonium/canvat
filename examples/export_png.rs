//! Off-screen Buffer → PNG export without opening a window.
//!
//! Run (Windows, with `window` + `image` features):
//!   cargo run --example export_png -- export.png
//!
//! Builds a small `Buffer` with cell text, a vector chart, BigText and boundary
//! rules, then renders it with Direct2D + DirectWrite and writes a PNG file.

#[cfg(all(windows, feature = "window", feature = "image"))]
fn main() -> canvat::Result<()> {
    use canvat::{
        Align, BigTextOptions, Buffer, Color, Fill, Line, Rect, RenderOptions, Stroke, Style,
        TextLayerOptions, VAlign,
    };

    let mut buf = Buffer::new(64, 18);
    {
        let mut view = buf.view();
        view.fill_bg(view.rect(), Color::hex(0x070B12));
        view.outline(Rect::new(1, 1, 62, 16), Line::thin(Color::hex(0x2C4664)));
        view.print(
            3,
            2,
            "OFF-SCREEN EXPORT · canvat",
            Style::new().fg(Color::hex(0xE8EEF7)).bold(),
        );

        let area = Rect::new(3, 4, 34, 11);
        {
            let mut chart = view.vector(area);
            chart.fill_rect(0.0, 0.0, 34.0, 11.0, Fill::new(Color::hex(0x0D1522)));
            for y in (0..=11).step_by(2) {
                chart.line(
                    0.0,
                    y as f32,
                    34.0,
                    y as f32,
                    Stroke::new(Color::hex(0x1D2B40), 1.0),
                );
            }
            let pts = [
                (0.0, 8.5),
                (5.0, 7.0),
                (10.0, 8.0),
                (15.0, 5.0),
                (20.0, 6.0),
                (25.0, 3.0),
                (30.0, 4.0),
                (34.0, 1.5),
            ];
            chart.polyline(&pts, Stroke::new(Color::hex(0x5AD2FF), 1.8));
            chart.fill_circle(25.0, 3.0, 0.6, Fill::new(Color::hex(0xFFC857)));
        }

        let opts = BigTextOptions::new()
            .align(Align::Center)
            .valign(VAlign::Middle);
        view.big_text(
            Rect::new(40, 4, 20, 4),
            "42.7",
            Style::new().fg(Color::hex(0xFFC857)).bold(),
            &opts,
        );
        view.print(42, 9, "VALUE", Style::new().fg(Color::hex(0x97ADC7)).bold());
        view.print(
            42,
            11,
            "LIVE · 64×18 cells",
            Style::new().fg(Color::hex(0x4EDD96)),
        );
        view.vector_text(
            44.0,
            13.0,
            "9px pixel text layer",
            Style::new().fg(Color::hex(0x97ADC7)),
            &TextLayerOptions::new()
                .size(9.0)
                .align(Align::Left)
                .background(Style::new().bg(Color::hex(0x0D1522))),
        );
        view.print(
            3,
            16,
            "render_buffer / render_buffer_png on Windows (window feature)",
            Style::new().fg(Color::hex(0x6F829E)),
        );
    }

    let path = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "export.png".to_string());
    let options = RenderOptions::new()
        .font_height(16)
        .background(Color::hex(0x070B12));
    canvat::save_buffer_png(&buf, &options, &path)?;
    let image = canvat::render_buffer(&buf, &options)?;
    println!(
        "wrote {path} ({}×{} px, {}×{} cells)",
        image.width(),
        image.height(),
        buf.width(),
        buf.height()
    );
    Ok(())
}

#[cfg(not(all(windows, feature = "window", feature = "image")))]
fn main() {
    eprintln!("export_png requires Windows with the `window` and `image` features enabled");
}
