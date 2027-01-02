//! The cell buffer and the [`View`] drawing API.
//!
//! A [`Buffer`] is a rectangular grid of [`Cell`]s, each holding one Unicode
//! character (or a zero-width continuation marker) plus a [`Style`]. A
//! [`View`] is a clipped rectangular window into a buffer: all coordinates
//! passed to `View` methods are relative to the view's top-left corner and
//! are always clipped to the view, so drawing can never corrupt cells outside
//! the region.
//!
//! # Example
//!
//! ```
//! use canvat::{Buffer, Color, Rect, Style};
//!
//! let mut buf = Buffer::new(20, 4);
//! {
//!     let mut view = buf.view();
//!     let mut region = view.region(Rect::new(1, 1, 5, 1));
//!     // Coordinates are local to the region and clipped to its bounds.
//!     region.print(0, 0, "hello world", Style::new().fg(Color::hex(0xFF9F1C)).bold());
//! }
//! assert_eq!(buf.cell(1, 1).ch, 'h');
//! assert_eq!(buf.cell(5, 1).ch, 'o');
//! assert_eq!(buf.cell(6, 1).ch, ' '); // clipped at the region edge
//! ```

use crate::big_text::BigTextLayer;
use crate::color::{Color, mix};
use crate::lines::Line;
use crate::rect::{Align, Rect};
use crate::style::Style;
use crate::text_layer::TextLayer;
use crate::vector::VectorLayer;

/// Built-in force-wide square glyph used by the 2-cell resize grip helper
/// (U+25FC BLACK MEDIUM SQUARE). It remains single-width in normal text
/// (`char_width == 1`); only a stored lead + `'\0'` continuation pair renders
/// as a 2-cell square.
pub(crate) const GRIP_SQUARE: char = '◼';

/// One character cell.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Cell {
    /// The character in the cell. `'\0'` marks the second half of a wide
    /// character; renderers must skip it.
    pub ch: char,
    /// The style of the cell.
    pub style: Style,
}

impl Cell {
    /// A blank cell with the default style.
    pub const BLANK: Cell = Cell {
        ch: ' ',
        style: Style::DEFAULT,
    };

    /// A cell with the default style.
    pub const fn new(ch: char) -> Self {
        Self {
            ch,
            style: Style::DEFAULT,
        }
    }

    /// A cell with an explicit style.
    pub const fn styled(ch: char, style: Style) -> Self {
        Self { ch, style }
    }
}

impl Default for Cell {
    fn default() -> Self {
        Cell::BLANK
    }
}

/// Display width of a character in cells: `0` for control / zero-width
/// combining characters, `2` for East Asian wide characters (CJK, fullwidth
/// forms, most emoji), `1` otherwise.
#[inline]
pub fn char_width(ch: char) -> u16 {
    let c = ch as u32;
    // Fast path: printable ASCII is always one cell wide.
    if (0x20..0x7F).contains(&c) {
        return 1;
    }
    if c < 0x20 || (0x7F..0xA0).contains(&c) {
        return 0;
    }
    if is_zero_width(c) {
        return 0;
    }
    if is_wide(c) { 2 } else { 1 }
}

/// Total display width of a string in cells.
#[inline]
pub fn text_width(text: &str) -> u16 {
    if text.is_ascii() {
        let mut w: u32 = 0;
        for &b in text.as_bytes() {
            if (0x20..0x7F).contains(&b) {
                w += 1;
            }
        }
        return w.min(u16::MAX as u32) as u16;
    }
    let mut w: u32 = 0;
    for ch in text.chars() {
        w += char_width(ch) as u32;
    }
    w.min(u16::MAX as u32) as u16
}

fn is_zero_width(c: u32) -> bool {
    matches!(c,
        0x0300..=0x036F | 0x0483..=0x0489 | 0x0591..=0x05BD | 0x05BF | 0x05C1..=0x05C2
        | 0x05C4..=0x05C5 | 0x05C7 | 0x0610..=0x061A | 0x064B..=0x065F | 0x0670
        | 0x06D6..=0x06DC | 0x06DF..=0x06E4 | 0x06E7..=0x06E8 | 0x06EA..=0x06ED
        | 0x0711 | 0x0730..=0x074A | 0x07A6..=0x07B0 | 0x07EB..=0x07F3
        | 0x0816..=0x0819 | 0x081B..=0x0823 | 0x0825..=0x0827 | 0x0829..=0x082D
        | 0x0859..=0x085B | 0x08D3..=0x08E1 | 0x08E3..=0x0902 | 0x093A | 0x093C
        | 0x0941..=0x0948 | 0x094D | 0x0951..=0x0957 | 0x0962..=0x0963 | 0x0981
        | 0x09BC | 0x09C1..=0x09C4 | 0x09CD | 0x09E2..=0x09E3 | 0x0A01..=0x0A02
        | 0x0A3C | 0x0A41..=0x0A42 | 0x0A47..=0x0A48 | 0x0A4B..=0x0A4D | 0x0A51
        | 0x0A70..=0x0A71 | 0x0A75 | 0x0A81..=0x0A82 | 0x0ABC | 0x0AC1..=0x0AC5
        | 0x0AC7..=0x0AC8 | 0x0ACD | 0x0AE2..=0x0AE3 | 0x0B01 | 0x0B3C | 0x0B3F
        | 0x0B41..=0x0B44 | 0x0B4D | 0x0B56 | 0x0B62..=0x0B63 | 0x0B82 | 0x0BC0
        | 0x0BCD | 0x0C00 | 0x0C04 | 0x0C3E..=0x0C40 | 0x0C46..=0x0C48
        | 0x0C4A..=0x0C4D | 0x0C55..=0x0C56 | 0x0C62..=0x0C63 | 0x0C81 | 0x0CBC
        | 0x0CBF | 0x0CC6 | 0x0CCC..=0x0CCD | 0x0CE2..=0x0CE3 | 0x0D00..=0x0D01
        | 0x0D3B..=0x0D3C | 0x0D41..=0x0D44 | 0x0D4D | 0x0D62..=0x0D63 | 0x0DCA
        | 0x0DD2..=0x0DD4 | 0x0DD6 | 0x0E31 | 0x0E34..=0x0E3A | 0x0E47..=0x0E4E
        | 0x0EB1 | 0x0EB4..=0x0EBC | 0x0EC8..=0x0ECD | 0x0F18..=0x0F19 | 0x0F35
        | 0x0F37 | 0x0F39 | 0x0F71..=0x0F7E | 0x0F80..=0x0F84 | 0x0F86..=0x0F87
        | 0x0F8D..=0x0FBC | 0x0FC6 | 0x102D..=0x1030 | 0x1032..=0x1037
        | 0x1039..=0x103A | 0x103D..=0x103E | 0x1058..=0x1059 | 0x105E..=0x1060
        | 0x1071..=0x1074 | 0x1082 | 0x1085..=0x1086 | 0x108D | 0x109D
        | 0x135D..=0x135F | 0x1712..=0x1714 | 0x1732..=0x1734 | 0x1752..=0x1753
        | 0x1772..=0x1773 | 0x17B4..=0x17B5 | 0x17B7..=0x17BD | 0x17C6
        | 0x17C9..=0x17D3 | 0x17DD | 0x180B..=0x180D | 0x1885..=0x1886 | 0x18A9
        | 0x1920..=0x1922 | 0x1927..=0x1928 | 0x1932 | 0x1939..=0x193B
        | 0x1A17..=0x1A18 | 0x1A1B | 0x1A56 | 0x1A58..=0x1A5E | 0x1A60 | 0x1A62
        | 0x1A65..=0x1A6C | 0x1A73..=0x1A7C | 0x1A7F | 0x1AB0..=0x1ABE
        | 0x1B00..=0x1B03 | 0x1B34 | 0x1B36..=0x1B3A | 0x1B3C | 0x1B42
        | 0x1B6B..=0x1B73 | 0x1B80..=0x1B81 | 0x1BA2..=0x1BA5 | 0x1BA8..=0x1BA9
        | 0x1BAB..=0x1BAD | 0x1BE6 | 0x1BE8..=0x1BE9 | 0x1BED | 0x1BEF..=0x1BF1
        | 0x1C2C..=0x1C33 | 0x1C36..=0x1C37 | 0x1CD0..=0x1CD2 | 0x1CD4..=0x1CE0
        | 0x1CE2..=0x1CE8 | 0x1CED | 0x1CF4 | 0x1CF8..=0x1CF9 | 0x1DC0..=0x1DFF
        | 0x200B..=0x200F | 0x202A..=0x202E | 0x2060..=0x2064 | 0x2066..=0x206F
        | 0x20D0..=0x20F0 | 0x2CEF..=0x2CF1 | 0x2D7F | 0x2DE0..=0x2DFF
        | 0x302A..=0x302D | 0x3099..=0x309A | 0xA66F..=0xA672 | 0xA674..=0xA67D
        | 0xA69E..=0xA69F | 0xA6F0..=0xA6F1 | 0xA802 | 0xA806 | 0xA80B
        | 0xA825..=0xA826 | 0xA8C4..=0xA8C5 | 0xA8E0..=0xA8F1 | 0xA926..=0xA92D
        | 0xA947..=0xA951 | 0xA980..=0xA982 | 0xA9B3 | 0xA9B6..=0xA9B9 | 0xA9BC
        | 0xA9E5 | 0xAA29..=0xAA2E | 0xAA31..=0xAA32 | 0xAA35..=0xAA36 | 0xAA43
        | 0xAA4C | 0xAA7C | 0xAAB0 | 0xAAB2..=0xAAB4 | 0xAAB7..=0xAAB8
        | 0xAABE..=0xAABF | 0xAAC1 | 0xAAEC..=0xAAED | 0xAAF6 | 0xABE5 | 0xABE8
        | 0xABED | 0xFB1E | 0xFE00..=0xFE0F | 0xFE20..=0xFE2F | 0xFEFF
        | 0x101FD | 0x102E0 | 0x10376..=0x1037A | 0x10A01..=0x10A03
        | 0x10A05..=0x10A06 | 0x10A0C..=0x10A0F | 0x10A38..=0x10A3A | 0x10A3F
        | 0x10AE5..=0x10AE6 | 0x11001 | 0x11038..=0x11046 | 0x1107F..=0x11081
        | 0x110B3..=0x110B6 | 0x110B9..=0x110BA | 0x11100..=0x11102
        | 0x11127..=0x1112B | 0x1112D..=0x11134 | 0x11173 | 0x11180..=0x11181
        | 0x111B6..=0x111BE | 0x111CA..=0x111CC | 0x1122F..=0x11231 | 0x11234
        | 0x11236..=0x11237 | 0x112DF | 0x112E3..=0x112EA | 0x11300..=0x11301
        | 0x1133C | 0x11340 | 0x11366..=0x1136C | 0x11370..=0x11374
        | 0x114B3..=0x114B8 | 0x114BA | 0x114BF..=0x114C0 | 0x114C2..=0x114C3
        | 0x115B2..=0x115B5 | 0x115BC..=0x115BD | 0x115BF..=0x115C0
        | 0x115DC..=0x115DD | 0x11633..=0x1163A | 0x1163D | 0x1163F..=0x11640
        | 0x116AB | 0x116AD | 0x116B0..=0x116B5 | 0x116B7 | 0x1171D..=0x1171F
        | 0x11722..=0x11725 | 0x11727..=0x1172B | 0x16AF0..=0x16AF4
        | 0x16B30..=0x16B36 | 0x16F8F..=0x16F92 | 0x1BC9D..=0x1BC9E
        | 0x1D167..=0x1D169 | 0x1D17B..=0x1D182 | 0x1D185..=0x1D18B
        | 0x1D1AA..=0x1D1AD | 0x1D242..=0x1D244 | 0x1DA00..=0x1DA36
        | 0x1DA3B..=0x1DA6C | 0x1DA75 | 0x1DA84 | 0x1DA9B..=0x1DA9F
        | 0x1DAA1..=0x1DAAF | 0x1E000..=0x1E02A | 0x1E130..=0x1E136
        | 0x1E2EC..=0x1E2EF | 0x1E8D0..=0x1E8D6
        | 0xE0001 | 0xE0020..=0xE007F | 0xE0100..=0xE01EF
    )
}

fn is_wide(c: u32) -> bool {
    matches!(c,
        0x1100..=0x115F | 0x231A..=0x231B | 0x2329..=0x232A | 0x23E9..=0x23EC
        | 0x23F0 | 0x23F3 | 0x25FD..=0x25FE | 0x2614..=0x2615 | 0x2648..=0x2653
        | 0x267F | 0x2693 | 0x26A1 | 0x26AA..=0x26AB | 0x26BD..=0x26BE
        | 0x26C4..=0x26C5 | 0x26CE | 0x26D4 | 0x26EA | 0x26F2..=0x26F3 | 0x26F5
        | 0x26FA | 0x26FD | 0x2705 | 0x270A..=0x270B | 0x2728 | 0x274C | 0x274E
        | 0x2753..=0x2755 | 0x2757 | 0x2795..=0x2797 | 0x27B0 | 0x27BF
        | 0x2B1B..=0x2B1C | 0x2B50 | 0x2B55 | 0x2E80..=0x2E99 | 0x2E9B..=0x2EF3
        | 0x2F00..=0x2FD5 | 0x2FF0..=0x303E | 0x3041..=0x3096 | 0x309B..=0x30FF
        | 0x3105..=0x312F | 0x3131..=0x318E | 0x3190..=0x31E3 | 0x31F0..=0x321E
        | 0x3220..=0x3247 | 0x3250..=0x4DBF | 0x4E00..=0xA48C | 0xA490..=0xA4C6
        | 0xA960..=0xA97C | 0xAC00..=0xD7A3 | 0xF900..=0xFAFF | 0xFE10..=0xFE19
        | 0xFE30..=0xFE52 | 0xFE54..=0xFE66 | 0xFE68..=0xFE6B | 0xFF01..=0xFF60
        | 0xFFE0..=0xFFE6 | 0x16FE0..=0x16FE4 | 0x16FF0..=0x16FF1
        | 0x17000..=0x187F7 | 0x18800..=0x18CD5 | 0x18D00..=0x18D08
        | 0x1B000..=0x1B122 | 0x1B132 | 0x1B150..=0x1B152 | 0x1B155
        | 0x1B164..=0x1B167 | 0x1B170..=0x1B2FB | 0x1F004 | 0x1F0CF
        | 0x1F18E | 0x1F191..=0x1F19A | 0x1F200..=0x1F202 | 0x1F210..=0x1F23B
        | 0x1F240..=0x1F248 | 0x1F250..=0x1F251 | 0x1F260..=0x1F265
        | 0x1F300..=0x1F320 | 0x1F32D..=0x1F335 | 0x1F337..=0x1F37C
        | 0x1F37E..=0x1F393 | 0x1F3A0..=0x1F3CA | 0x1F3CF..=0x1F3D3
        | 0x1F3E0..=0x1F3F0 | 0x1F3F4 | 0x1F3F8..=0x1F43E | 0x1F440
        | 0x1F442..=0x1F4FC | 0x1F4FF..=0x1F53D | 0x1F54B..=0x1F54E
        | 0x1F550..=0x1F567 | 0x1F57A | 0x1F595..=0x1F596 | 0x1F5A4
        | 0x1F5FB..=0x1F64F | 0x1F680..=0x1F6C5 | 0x1F6CC | 0x1F6D0..=0x1F6D2
        | 0x1F6D5..=0x1F6D7 | 0x1F6DC..=0x1F6DF | 0x1F6EB..=0x1F6EC
        | 0x1F6F4..=0x1F6FC | 0x1F7E0..=0x1F7EB | 0x1F7F0 | 0x1F90C..=0x1F93A
        | 0x1F93C..=0x1F945 | 0x1F947..=0x1F9FF | 0x1FA70..=0x1FA7C
        | 0x1FA80..=0x1FA88 | 0x1FA90..=0x1FABD | 0x1FABF..=0x1FAC5
        | 0x1FACE..=0x1FADB | 0x1FAE0..=0x1FAE8 | 0x1FAF0..=0x1FAF8
        | 0x20000..=0x2FFFD | 0x30000..=0x3FFFD
    )
}

/// A rectangular grid of character cells plus the grid-rule layer.
///
/// Grid rules (see [`crate::lines`]) live on cell *boundaries*, separately
/// from cells: a vertical boundary coordinate `0..=width` separates it from
/// its neighbouring columns, a horizontal boundary coordinate `0..=height`
/// separates rows. Rules never occupy a character cell.
#[derive(Clone, Debug)]
pub struct Buffer {
    width: u16,
    height: u16,
    cells: Vec<Cell>,
    /// Vertical boundary rules: `height` rows × `width + 1` boundaries.
    v_rules: Vec<Option<Line>>,
    /// Horizontal boundary rules: `height + 1` boundaries × `width` cols.
    h_rules: Vec<Option<Line>>,
    /// Real vector-graphics layers, in draw order.
    pub(crate) vectors: Vec<VectorLayer>,
    /// Large pixel-rendered text layers, in draw order.
    pub(crate) big_text: Vec<BigTextLayer>,
    /// Pixel-positioned text layers, in draw order.
    pub(crate) text_layers: Vec<TextLayer>,
    /// Preferred IME anchor cell `(col, row)` reported by the frame through
    /// [`View::set_ime_position`].
    ime_position: Option<(u16, u16)>,
    /// Borderless integrated-caption drag rectangles registered through
    /// [`View::add_window_drag_rect`] / [`View::set_window_drag_rect`], in
    /// absolute buffer cell coordinates.
    window_drag_rects: Vec<Rect>,
    /// Framework window-controls rectangle in application-grid coordinates,
    /// set by the native window backend before `App::draw`.
    window_controls_rect: Option<Rect>,
}

impl Buffer {
    /// Create a blank buffer.
    pub fn new(width: u16, height: u16) -> Self {
        Self {
            width,
            height,
            cells: vec![Cell::BLANK; width as usize * height as usize],
            v_rules: vec![None; (width as usize + 1) * height as usize],
            h_rules: vec![None; (height as usize + 1) * width as usize],
            vectors: Vec::new(),
            big_text: Vec::new(),
            text_layers: Vec::new(),
            ime_position: None,
            window_drag_rects: Vec::new(),
            window_controls_rect: None,
        }
    }

    /// Buffer width in cells.
    #[inline]
    pub fn width(&self) -> u16 {
        self.width
    }

    /// Buffer height in cells.
    #[inline]
    pub fn height(&self) -> u16 {
        self.height
    }

    /// All cells in row-major order.
    #[inline]
    pub fn cells(&self) -> &[Cell] {
        &self.cells
    }

    /// Get a cell, if `(x, y)` is inside the buffer.
    #[inline]
    pub fn get(&self, x: u16, y: u16) -> Option<&Cell> {
        if x < self.width && y < self.height {
            Some(&self.cells[y as usize * self.width as usize + x as usize])
        } else {
            None
        }
    }

    /// Get a cell, returning a blank cell outside the buffer.
    #[inline]
    pub fn cell(&self, x: u16, y: u16) -> Cell {
        self.get(x, y).copied().unwrap_or(Cell::BLANK)
    }

    /// Resize the buffer, keeping the overlapping top-left cells and rules.
    ///
    /// Vector layers keep their absolute cell rectangles unchanged; backends
    /// clip them to the new buffer bounds while rendering.
    pub fn resize(&mut self, width: u16, height: u16) {
        if width == self.width && height == self.height {
            return;
        }
        let old_w = self.width;
        let old_h = self.height;
        let copy_w = old_w.min(width) as usize;
        let copy_h = old_h.min(height) as usize;
        // Track forced-wide grip pairs whose continuation is truncated at the
        // new right edge so the orphaned leader is blanked like a wide char.
        let mut cut_forced = vec![false; height as usize];
        if old_w > width && width > 0 {
            for (y, cut) in cut_forced.iter_mut().enumerate().take(copy_h) {
                let li = y * old_w as usize + width as usize - 1;
                if self.cells[li].ch == GRIP_SQUARE && self.cells[li + 1].ch == '\0' {
                    *cut = true;
                }
            }
        }
        let mut next = vec![Cell::BLANK; width as usize * height as usize];
        for y in 0..copy_h {
            let src = y * old_w as usize;
            let dst = y * width as usize;
            next[dst..dst + copy_w].copy_from_slice(&self.cells[src..src + copy_w]);
        }

        // Keep vertical rules: rows 0..min(h) × boundaries 0..=min(w).
        let mut next_v = vec![None; (width as usize + 1) * height as usize];
        let copy_bx = old_w.min(width) as usize + 1;
        for row in 0..copy_h {
            let src = row * (old_w as usize + 1);
            let dst = row * (width as usize + 1);
            next_v[dst..dst + copy_bx].copy_from_slice(&self.v_rules[src..src + copy_bx]);
        }
        // Keep horizontal rules: boundaries 0..=min(h) × cols 0..min(w).
        let mut next_h = vec![None; (height as usize + 1) * width as usize];
        if copy_w > 0 {
            for by in 0..=copy_h {
                let src = by * old_w as usize;
                let dst = by * width as usize;
                next_h[dst..dst + copy_w].copy_from_slice(&self.h_rules[src..src + copy_w]);
            }
        }

        self.width = width;
        self.height = height;
        self.cells = next;
        self.v_rules = next_v;
        self.h_rules = next_h;
        self.window_drag_rects.clear();
        self.window_controls_rect = None;
        // A wide character (or forced-wide grip pair) cut in half at the right
        // edge becomes blank.
        if width > 0 {
            for y in 0..height {
                let idx = y as usize * width as usize + width as usize - 1;
                let forced = cut_forced.get(y as usize).copied().unwrap_or(false);
                if char_width(self.cells[idx].ch) == 2 || forced {
                    self.cells[idx].ch = ' ';
                }
            }
        }
    }

    /// Reset every cell to a blank cell with the default style and clear all
    /// grid rules, vector layers, big-text layers, pixel text layers and the
    /// IME anchor.
    pub fn clear(&mut self) {
        self.cells.fill(Cell::BLANK);
        self.v_rules.fill(None);
        self.h_rules.fill(None);
        self.vectors.clear();
        self.big_text.clear();
        self.text_layers.clear();
        self.ime_position = None;
        self.window_drag_rects.clear();
        self.window_controls_rect = None;
    }

    /// Preferred IME anchor cell `(col, row)` for the current frame, set via
    /// [`View::set_ime_position`].
    ///
    /// The window backend anchors the IME composition and candidate windows
    /// here.
    pub fn ime_position(&self) -> Option<(u16, u16)> {
        self.ime_position
    }

    /// Borderless integrated-caption drag rectangles registered for the
    /// current frame through [`View::add_window_drag_rect`] /
    /// [`View::set_window_drag_rect`], in absolute buffer cell coordinates.
    pub fn window_drag_rects(&self) -> &[Rect] {
        &self.window_drag_rects
    }

    /// Framework window-controls rectangle in application-grid coordinates,
    /// set by the native window backend before `App::draw` in integrated
    /// borderless mode. Use [`View::window_controls_rect`] instead of calling
    /// this directly.
    pub fn window_controls_rect(&self) -> Option<Rect> {
        self.window_controls_rect
    }

    #[cfg(all(feature = "window", windows))]
    pub(crate) fn set_window_controls_rect(&mut self, rect: Option<Rect>) {
        self.window_controls_rect = rect;
    }

    /// The real vector-graphics layers in draw order (see [`crate::vector`]).
    pub fn vectors(&self) -> &[VectorLayer] {
        &self.vectors
    }

    /// The big-text layers in draw order (see [`crate::big_text`]).
    pub fn big_texts(&self) -> &[BigTextLayer] {
        &self.big_text
    }

    /// The pixel-positioned text layers in draw order (see
    /// [`crate::text_layer`]).
    pub fn text_layers(&self) -> &[TextLayer] {
        &self.text_layers
    }

    /// Raw horizontal boundary rules: `height + 1` boundary rows × `width`
    /// columns.
    #[cfg(all(feature = "window", windows))]
    pub(crate) fn h_rules_slice(&self) -> &[Option<Line>] {
        &self.h_rules
    }

    /// Raw vertical boundary rules: `height` rows × `width + 1` boundaries.
    #[cfg(all(feature = "window", windows))]
    pub(crate) fn v_rules_slice(&self) -> &[Option<Line>] {
        &self.v_rules
    }

    /// The horizontal rule on boundary row `boundary_y` (0..=height) above /
    /// below cell column `col`. Horizontal rules are the lines between rows of
    /// characters.
    pub fn horizontal_rule(&self, col: u16, boundary_y: u16) -> Option<Line> {
        if col < self.width && boundary_y <= self.height {
            self.h_rules[boundary_y as usize * self.width as usize + col as usize]
        } else {
            None
        }
    }

    /// The vertical rule on boundary column `boundary_x` (0..=width) beside
    /// cell row `row`. Vertical rules are the lines between columns of
    /// characters.
    pub fn vertical_rule(&self, boundary_x: u16, row: u16) -> Option<Line> {
        if boundary_x <= self.width && row < self.height {
            self.v_rules[row as usize * (self.width as usize + 1) + boundary_x as usize]
        } else {
            None
        }
    }

    /// A full-buffer drawing view.
    pub fn view(&mut self) -> View<'_> {
        let area = Rect::new(0, 0, self.width, self.height);
        View { buf: self, area }
    }

    fn idx(&self, x: u16, y: u16) -> usize {
        y as usize * self.width as usize + x as usize
    }

    pub(crate) fn set_h_rules_range(&mut self, abs_y: u16, x0: u16, x1: u16, line: Line) {
        let w = self.width as usize;
        let start = abs_y as usize * w + x0 as usize;
        let end = abs_y as usize * w + x1 as usize;
        if end <= self.h_rules.len() {
            self.h_rules[start..end].fill(Some(line));
        }
    }

    fn clear_rules_in(&mut self, mask: Rect) {
        let w = self.width as usize;
        let h = self.height as usize;
        let x0 = (mask.x as usize).min(w);
        let x1 = (mask.right() as usize).min(w);
        let y0 = (mask.y as usize).min(h);
        let y1 = (mask.bottom() as usize).min(h);
        if x0 >= x1 || y0 >= y1 {
            return;
        }
        for by in y0..=y1 {
            let row = by * w;
            if row + w > self.h_rules.len() {
                break;
            }
            self.h_rules[row + x0..row + x1].fill(None);
        }
        let stride = w + 1;
        for row in y0..y1 {
            let base = row * stride;
            for bx in x0..=x1 {
                if let Some(slot) = self.v_rules.get_mut(base + bx) {
                    *slot = None;
                }
            }
        }
    }

    fn darken_rules(&mut self, mask: Rect, factor: f32) {
        let w = self.width as usize;
        let h = self.height as usize;
        let x0 = (mask.x as usize).min(w);
        let x1 = (mask.right() as usize).min(w);
        let y0 = (mask.y as usize).min(h);
        let y1 = (mask.bottom() as usize).min(h);
        if x0 >= x1 || y0 >= y1 {
            return;
        }
        // Horizontal boundaries touching masked cells: top ..= bottom.
        for by in y0..=y1 {
            let row = by * w;
            if row + w > self.h_rules.len() {
                break;
            }
            for line in self.h_rules[row + x0..row + x1].iter_mut().flatten() {
                line.color =
                    crate::color::scale_color(line.color, crate::color::DEFAULT_RULE, factor);
            }
        }
        // Vertical boundaries touching masked cells: left ..= right.
        let b0 = x0.min(w);
        let b1 = x1.min(w);
        let stride = w + 1;
        for row in y0..y1 {
            let base = row * stride;
            for bx in b0..=b1 {
                if let Some(line) = self.v_rules.get_mut(base + bx).and_then(|r| r.as_mut()) {
                    line.color =
                        crate::color::scale_color(line.color, crate::color::DEFAULT_RULE, factor);
                }
            }
        }
    }

    pub(crate) fn set_v_rules_range(&mut self, abs_x: u16, y0: u16, y1: u16, line: Line) {
        let stride = self.width as usize + 1;
        let ax = abs_x as usize;
        if ax >= stride {
            return;
        }
        for row in y0 as usize..y1 as usize {
            let i = row * stride + ax;
            if i < self.v_rules.len() {
                self.v_rules[i] = Some(line);
            }
        }
    }

    /// Whether `(x, y)` starts a forced-wide grip pair (`◼` + `'\0'`).
    #[inline]
    fn is_forced_wide_lead_at(&self, x: u16, y: u16) -> bool {
        y < self.height
            && x < self.width.saturating_sub(1)
            && self.cell(x, y).ch == GRIP_SQUARE
            && self.cell(x + 1, y).ch == '\0'
    }

    /// If `(x, y)` is part of a wide character (or forced-wide grip pair,
    /// either half), blank both halves, preserving their styles.
    fn clear_wide_at(&mut self, x: u16, y: u16) {
        let Some(cell) = self.get(x, y).copied() else {
            return;
        };
        if cell.ch == '\0' {
            if x > 0 {
                let left = self.cell(x - 1, y);
                if char_width(left.ch) == 2 || left.ch == GRIP_SQUARE {
                    let i = self.idx(x - 1, y);
                    self.cells[i] = Cell::styled(' ', left.style);
                }
            }
            let i = self.idx(x, y);
            self.cells[i] = Cell::styled(' ', cell.style);
        } else {
            let forced_lead = cell.ch == GRIP_SQUARE && self.is_forced_wide_lead_at(x, y);
            if (char_width(cell.ch) == 2 || forced_lead) && x + 1 < self.width {
                let right = self.cell(x + 1, y);
                let i = self.idx(x + 1, y);
                self.cells[i] = Cell::styled(' ', right.style);
            }
        }
    }

    /// Write a glyph of width 1 or 2 at `(x, y)`; `x..x+width` must be in
    /// bounds.
    pub(crate) fn write_glyph(&mut self, x: u16, y: u16, ch: char, style: Style, width: u16) {
        debug_assert!(width == 1 || width == 2);
        debug_assert!(x + width <= self.width && y < self.height);
        let base = self.idx(x, y);
        // Only touch neighbours when overwriting a wide character or one of
        // its halves; the common single-width-over-single-width case writes
        // the cell directly.
        let mut px = x;
        let mut i = base;
        while px < x + width {
            let old = self.cells[i];
            let forced = self.is_forced_wide_lead_at(px, y);
            if old.ch == '\0' || (old.ch as u32 >= 0x80 && char_width(old.ch) == 2) || forced {
                self.clear_wide_at(px, y);
            }
            px += 1;
            i += 1;
        }
        self.cells[base] = Cell::styled(ch, style);
        if width == 2 {
            self.cells[base + 1] = Cell::styled('\0', style);
        }
    }

    /// Write a forced-wide two-cell grip pair with independent overlay styles
    /// for the leader (`ch` in one cell + `'\0'` continuation) while clearing
    /// any overlapping wide glyphs/halves first.
    pub(crate) fn write_forced_pair(
        &mut self,
        x: u16,
        y: u16,
        ch: char,
        lead_style: Style,
        cont_style: Style,
    ) {
        debug_assert!(x + 1 < self.width && y < self.height);
        for px in x..=x + 1 {
            let i = self.idx(px, y);
            let old = self.cells[i];
            let forced = self.is_forced_wide_lead_at(px, y);
            if old.ch == '\0' || (old.ch as u32 >= 0x80 && char_width(old.ch) == 2) || forced {
                self.clear_wide_at(px, y);
            }
        }
        let base = self.idx(x, y);
        self.cells[base] = Cell::styled(ch, lead_style);
        self.cells[base + 1] = Cell::styled('\0', cont_style);
    }

    /// Write a single-width cell exactly (used by fills and images); any wide
    /// glyph overlapping it is cleared first.
    pub(crate) fn put_single(&mut self, x: u16, y: u16, ch: char, style: Style) {
        debug_assert!(char_width(ch) <= 1);
        let i = self.idx(x, y);
        let old = self.cells[i];
        let forced = self.is_forced_wide_lead_at(x, y);
        if old.ch == '\0' || (old.ch as u32 >= 0x80 && char_width(old.ch) == 2) || forced {
            self.clear_wide_at(x, y);
        }
        self.cells[i] = Cell::styled(ch, style);
    }

    /// Clear wide-character neighbours straddling the left/right edges of a
    /// row range `ax0..ax1` on row `y` before overwriting that range with
    /// single-width cells.
    #[inline]
    fn clear_wide_edges(&mut self, y: usize, ax0: usize, ax1: usize) {
        let stride = self.width as usize;
        let base = y * stride;
        let first = self.cells[base + ax0];
        if first.ch == '\0' && ax0 > 0 {
            let li = base + ax0 - 1;
            let lead = self.cells[li].ch;
            if char_width(lead) == 2 || lead == GRIP_SQUARE {
                let st = self.cells[li].style;
                self.cells[li] = Cell::styled(' ', st);
            }
        }
        let last_i = base + ax1 - 1;
        let last = self.cells[last_i];
        let wide_right = (last.ch as u32) >= 0x80 && char_width(last.ch) == 2;
        let forced_right =
            last.ch == GRIP_SQUARE && ax1 < stride && self.cells[base + ax1].ch == '\0';
        if (wide_right || forced_right) && ax1 < stride {
            let st = self.cells[base + ax1].style;
            self.cells[base + ax1] = Cell::styled(' ', st);
        }
    }
}

/// A clipped, offset drawing surface into a [`Buffer`].
///
/// All coordinates are relative to the view's top-left corner. Drawing methods
/// silently clip to the view's rectangle. Create sub-regions with
/// [`View::region`].
pub struct View<'a> {
    pub(crate) buf: &'a mut Buffer,
    pub(crate) area: Rect,
}

impl<'a> View<'a> {
    /// View width in cells.
    pub fn width(&self) -> u16 {
        self.area.w
    }

    /// View height in cells.
    pub fn height(&self) -> u16 {
        self.area.h
    }

    /// The view's local rectangle: always `Rect::new(0, 0, width, height)`.
    pub fn rect(&self) -> Rect {
        Rect::new(0, 0, self.area.w, self.area.h)
    }

    /// The view's rectangle in absolute buffer coordinates.
    pub fn abs_rect(&self) -> Rect {
        self.area
    }

    /// Mark the IME anchor cell (for example the text caret) in this view's
    /// local coordinates.
    ///
    /// The native window backend moves the IME composition and candidate
    /// windows to this cell, so Chinese/Japanese/Korean candidate windows
    /// follow the caret. Coordinates are clamped to this view and stored in
    /// absolute buffer coordinates for the current frame.
    pub fn set_ime_position(&mut self, x: u16, y: u16) {
        if self.area.w == 0 || self.area.h == 0 {
            return;
        }
        let x = x.min(self.area.w - 1);
        let y = y.min(self.area.h - 1);
        self.buf.ime_position = Some((self.area.x + x, self.area.y + y));
    }

    /// Mark a local rectangle of the current frame as a draggable window
    /// caption region for borderless integrated mode.
    ///
    /// The rectangle is clipped to this view, accumulated for the current
    /// frame (cleared by [`Buffer::clear`] / [`Buffer::fill`] and on resize),
    /// and applied by the native window backend on the next hit test/frame:
    /// pointer presses there become native caption drags (move, drag-to-top
    /// maximize, edge snapping, double-click maximize/restore). Window-control
    /// buttons and resize edges still take precedence; cells not registered
    /// remain normal application cells (menu hover/click). Coordinates are in
    /// this view's local cell grid, which matches the application grid in
    /// integrated borderless mode.
    pub fn add_window_drag_rect(&mut self, rect: Rect) {
        let r = rect.intersect(self.rect());
        if r.is_empty() {
            return;
        }
        self.buf
            .window_drag_rects
            .push(Rect::new(self.area.x + r.x, self.area.y + r.y, r.w, r.h));
    }

    /// Replace the current frame's borderless caption drag rectangles with
    /// `rect` (clipped to this view). See [`View::add_window_drag_rect`].
    pub fn set_window_drag_rect(&mut self, rect: Rect) {
        self.buf.window_drag_rects.clear();
        self.add_window_drag_rect(rect);
    }

    /// Clear all borderless caption drag rectangles registered for the
    /// current frame.
    pub fn clear_window_drag_rects(&mut self) {
        self.buf.window_drag_rects.clear();
    }

    /// Rectangle reserved by the framework for window controls in the
    /// application grid (integrated borderless mode, not fullscreen), already
    /// set for the frame being drawn. Returned coordinates are application
    /// grid coordinates, the same coordinate space as the root `App::draw`
    /// view. Returns `None` for framed/fullscreen/standalone/none modes.
    pub fn window_controls_rect(&self) -> Option<Rect> {
        self.buf.window_controls_rect
    }

    /// Create a sub-region. `rect` is in this view's local coordinates; the
    /// result is clipped to this view, and its own `(0, 0)` is the top-left
    /// corner of the (clipped) region.
    pub fn region(&mut self, rect: Rect) -> View<'_> {
        let abs = Rect::new(
            self.area.x.saturating_add(rect.x),
            self.area.y.saturating_add(rect.y),
            rect.w,
            rect.h,
        );
        let half = Rect::new(0, 0, self.buf.width, self.buf.height);
        let area = abs.intersect(self.area).intersect(half);
        View {
            buf: &mut *self.buf,
            area,
        }
    }

    /// Write a single-cell glyph exactly, ignoring the previous contents.
    pub(crate) fn put_exact(&mut self, lx: u16, ly: u16, ch: char, style: Style) {
        if lx < self.area.w && ly < self.area.h {
            self.buf
                .put_single(self.area.x + lx, self.area.y + ly, ch, style);
        }
    }

    /// Read a cell at local coordinates (returns a blank cell when clipped).
    pub(crate) fn cell_at(&self, lx: u16, ly: u16) -> Cell {
        if lx >= self.area.w || ly >= self.area.h {
            return Cell::BLANK;
        }
        self.buf.cell(self.area.x + lx, self.area.y + ly)
    }

    /// Write a glyph with overlay semantics (`Reset` colors inherit the cell's
    /// existing colors). Returns `false` if it does not fit.
    pub(crate) fn put_overlay(&mut self, lx: u16, ly: u16, ch: char, style: Style) -> bool {
        let width = char_width(ch);
        if width == 0 {
            return false;
        }
        if lx >= self.area.w || ly >= self.area.h || lx + width > self.area.w {
            return false;
        }
        let ax = self.area.x + lx;
        let ay = self.area.y + ly;
        let i = ay as usize * self.buf.width as usize + ax as usize;
        let base = self.buf.cells[i].style;
        let eff = style.overlay(base);
        self.buf.write_glyph(ax, ay, ch, eff, width);
        true
    }

    /// Write a forced-wide two-cell glyph (used by the resize grip helper)
    /// with overlay semantics, preserving each covered cell's background.
    /// Returns `false` when the two-cell span does not fit in this view.
    pub(crate) fn put_forced_wide_glyph(
        &mut self,
        lx: u16,
        ly: u16,
        ch: char,
        style: Style,
    ) -> bool {
        if ly >= self.area.h || lx >= self.area.w || lx.saturating_add(1) >= self.area.w {
            return false;
        }
        let ax = self.area.x + lx;
        let ay = self.area.y + ly;
        let i = ay as usize * self.buf.width as usize + ax as usize;
        let lead_style = style.overlay(self.buf.cells[i].style);
        let cont_style = style.overlay(self.buf.cells[i + 1].style);
        self.buf
            .write_forced_pair(ax, ay, ch, lead_style, cont_style);
        true
    }

    // ----------------------------------------------------------------- text

    /// Print a single line of text with overlay style semantics.
    ///
    /// Returns the number of columns consumed (clipped to the right edge).
    /// Control and zero-width characters are skipped; wide (CJK) characters
    /// occupy two cells and a wide character that does not fit is dropped.
    pub fn print(&mut self, x: u16, y: u16, text: &str, style: Style) -> u16 {
        self.print_spans(x, y, &[(text, style)])
    }

    /// Print multiple styled spans on one line.
    pub fn print_spans(&mut self, x: u16, y: u16, spans: &[(&str, Style)]) -> u16 {
        if y >= self.area.h || x >= self.area.w {
            return 0;
        }
        let area_w = self.area.w as usize;
        let stride = self.buf.width as usize;
        let row_base = (self.area.y + y) as usize * stride + self.area.x as usize;
        let abs_y = self.area.y + y;
        let mut cx = x as usize;
        'outer: for (text, style) in spans {
            if text.is_ascii() {
                // Fast path: printable ASCII is single-width and needs no
                // width lookup or wide-character cleanup for ASCII cells.
                for &b in text.as_bytes() {
                    if b < 0x20 || b == 0x7F {
                        continue;
                    }
                    if cx >= area_w {
                        break 'outer;
                    }
                    let i = row_base + cx;
                    let old = self.buf.cells[i];
                    let eff = style.overlay(old.style);
                    let ax = (self.area.x as usize + cx) as u16;
                    if old.ch == '\0'
                        || ((old.ch as u32) >= 0x80 && char_width(old.ch) == 2)
                        || self.buf.is_forced_wide_lead_at(ax, abs_y)
                    {
                        self.buf.clear_wide_at(ax, abs_y);
                    }
                    self.buf.cells[i] = Cell::styled(b as char, eff);
                    cx += 1;
                }
            } else {
                for ch in text.chars() {
                    let w = char_width(ch) as usize;
                    if w == 0 {
                        continue;
                    }
                    if cx + w > area_w {
                        break 'outer;
                    }
                    if !self.put_overlay(cx as u16, y, ch, *style) {
                        break 'outer;
                    }
                    cx += w;
                }
            }
        }
        (cx - x as usize) as u16
    }

    /// Print a single line clipped to `max_width` columns starting at `x`.
    pub fn print_clipped(
        &mut self,
        x: u16,
        y: u16,
        max_width: u16,
        text: &str,
        style: Style,
    ) -> u16 {
        let mut v = self.region(Rect::new(x, y, max_width, 1));
        v.print(0, 0, text, style)
    }

    /// Print a single line inside `x..x+width`, aligned horizontally. Text
    /// longer than `width` is clipped on the right; the whole output is then
    /// clipped to the view like every other drawing operation.
    pub fn print_aligned(
        &mut self,
        x: u16,
        y: u16,
        width: u16,
        text: &str,
        align: Align,
        style: Style,
    ) -> u16 {
        let tw = text_width(text).min(width);
        let off = match align {
            Align::Left => 0,
            Align::Center => (width - tw) / 2,
            Align::Right => width - tw,
        };
        let mut v = self.region(Rect::new(x, y, width, 1));
        v.print(off, 0, text, style)
    }

    // -------------------------------------------------------- fills / backgrounds

    /// Clear the whole view to blank cells with the given style.
    pub fn clear_style(&mut self, style: Style) {
        let r = self.rect();
        self.fill_char(r, ' ', style);
    }

    /// Set the exact style of every existing cell in `rect` (characters are
    /// kept).
    pub fn fill_style(&mut self, rect: Rect, style: Style) {
        let r = rect.intersect(self.rect());
        if r.is_empty() {
            return;
        }
        let stride = self.buf.width as usize;
        let ax0 = (self.area.x + r.x) as usize;
        let len = r.w as usize;
        for ly in r.y..r.bottom() {
            let base = (self.area.y + ly) as usize * stride + ax0;
            for cell in &mut self.buf.cells[base..base + len] {
                cell.style = style;
            }
        }
    }

    /// Set the exact background color of every cell in `rect` (characters
    /// and foreground colors are kept).
    pub fn fill_bg(&mut self, rect: Rect, color: Color) {
        let r = rect.intersect(self.rect());
        if r.is_empty() {
            return;
        }
        let stride = self.buf.width as usize;
        let ax0 = (self.area.x + r.x) as usize;
        let len = r.w as usize;
        for ly in r.y..r.bottom() {
            let base = (self.area.y + ly) as usize * stride + ax0;
            for cell in &mut self.buf.cells[base..base + len] {
                cell.style.bg = color;
            }
        }
    }

    /// Replace characters in `rect` with spaces while preserving each cell's
    /// existing style. Wide-character halves straddling the rect edges are
    /// cleared too (their styles are preserved). Used by table rendering to
    /// erase stale glyphs without disturbing row/selection backgrounds.
    pub(crate) fn clear_glyphs(&mut self, rect: Rect) {
        let r = rect.intersect(self.rect());
        if r.is_empty() {
            return;
        }
        let stride = self.buf.width as usize;
        let ax0 = (self.area.x + r.x) as usize;
        let len = r.w as usize;
        for ly in r.y..r.bottom() {
            let ay = (self.area.y + ly) as usize;
            let base = ay * stride;
            self.buf.clear_wide_edges(ay, ax0, ax0 + len);
            for cell in &mut self.buf.cells[base + ax0..base + ax0 + len] {
                cell.ch = ' ';
            }
        }
    }

    /// Fill `rect` with a repeated single-cell character and exact style.
    pub fn fill_char(&mut self, rect: Rect, ch: char, style: Style) {
        debug_assert!(char_width(ch) <= 1);
        let r = rect.intersect(self.rect());
        if r.is_empty() {
            return;
        }
        let stride = self.buf.width as usize;
        let ax0 = (self.area.x + r.x) as usize;
        let ax1 = ax0 + r.w as usize;
        let cell = Cell::styled(ch, style);
        for ly in r.y..r.bottom() {
            let ay = (self.area.y + ly) as usize;
            self.buf.clear_wide_edges(ay, ax0, ax1);
            let base = ay * stride;
            self.buf.cells[base + ax0..base + ax1].fill(cell);
        }
    }

    /// Multiply the RGB colors of all content covered by `rect` by `factor`
    /// (`0.0` black, `1.0` unchanged), keeping characters and modifiers.
    ///
    /// Applies to cell foreground/background colors, boundary rules
    /// (`h_rules` / `v_rules`), vector layers, big-text layers and pixel text
    /// layers in the covered area; layers partially covered by the mask are
    /// split so only the intersection is darkened. Content drawn after
    /// [`View::darken`] (for example the modal dialog itself) is not affected.
    ///
    /// Useful for modal backdrop masks: dim the base frame, then draw the
    /// modal layer above it. `Color::Reset` resolves to the framework default
    /// foreground/background/rule/vector colors before scaling so
    /// default-styled content dims too.
    pub fn darken(&mut self, rect: Rect, factor: f32) {
        if !factor.is_finite() {
            return;
        }
        let f = factor.clamp(0.0, 1.0);
        if (f - 1.0).abs() < f32::EPSILON {
            return;
        }
        let r = rect.intersect(self.rect());
        if r.is_empty() {
            return;
        }
        let stride = self.buf.width as usize;
        for ly in r.y..r.bottom() {
            let base = (self.area.y + ly) as usize * stride + (self.area.x + r.x) as usize;
            for cell in &mut self.buf.cells[base..base + r.w as usize] {
                cell.style.fg =
                    crate::color::scale_color(cell.style.fg, crate::color::DEFAULT_FG, f);
                cell.style.bg =
                    crate::color::scale_color(cell.style.bg, crate::color::DEFAULT_BG, f);
            }
        }
        let abs = Rect::new(self.area.x + r.x, self.area.y + r.y, r.w, r.h);
        self.buf.darken_rules(abs, f);
        let mut layers = std::mem::take(&mut self.buf.vectors);
        let mut out = Vec::with_capacity(layers.len());
        for layer in layers.drain(..) {
            out.extend(layer.darkened_by(abs, f));
        }
        self.buf.vectors = out;
        let mut big = std::mem::take(&mut self.buf.big_text);
        let mut big_out = Vec::with_capacity(big.len());
        for layer in big.drain(..) {
            big_out.extend(layer.darkened_by(abs, f));
        }
        self.buf.big_text = big_out;
        let mut texts = std::mem::take(&mut self.buf.text_layers);
        let mut text_out = Vec::with_capacity(texts.len());
        for layer in texts.drain(..) {
            text_out.extend(layer.darkened_by(abs, f));
        }
        self.buf.text_layers = text_out;
    }

    /// Opaque backdrop cover: replace every cell in `rect` with a space styled
    /// by `style`, clear boundary rules touching the rectangle, and remove
    /// vector-layer portions inside the rectangle. Content drawn afterwards is
    /// unaffected. Used by [`Backdrop::Opaque`](crate::Backdrop::Opaque) to
    /// completely hide underlying UI.
    pub fn cover(&mut self, rect: Rect, style: Style) {
        let r = rect.intersect(self.rect());
        if r.is_empty() {
            return;
        }
        self.fill_char(r, ' ', style);
        let abs = Rect::new(self.area.x + r.x, self.area.y + r.y, r.w, r.h);
        self.buf.clear_rules_in(abs);
        let mut layers = std::mem::take(&mut self.buf.vectors);
        let mut out = Vec::with_capacity(layers.len());
        for layer in layers.drain(..) {
            out.extend(layer.clipped_out(abs));
        }
        self.buf.vectors = out;
        let mut big = std::mem::take(&mut self.buf.big_text);
        let mut big_out = Vec::with_capacity(big.len());
        for layer in big.drain(..) {
            big_out.extend(layer.clipped_out(abs));
        }
        self.buf.big_text = big_out;
        let mut texts = std::mem::take(&mut self.buf.text_layers);
        let mut text_out = Vec::with_capacity(texts.len());
        for layer in texts.drain(..) {
            text_out.extend(layer.clipped_out(abs));
        }
        self.buf.text_layers = text_out;
    }

    /// Fill `rect` using a callback that produces a cell for each position.
    ///
    /// The callback receives view-local `(x, y)` coordinates. This is the
    /// most general background primitive: solid fills, patterns, dithering,
    /// checkerboards, custom grids, ...
    ///
    /// The produced cell must contain a single-width character.
    pub fn fill_with(&mut self, rect: Rect, f: impl Fn(u16, u16) -> Cell) {
        let r = rect.intersect(self.rect());
        if r.is_empty() {
            return;
        }
        let stride = self.buf.width as usize;
        let ax0 = (self.area.x + r.x) as usize;
        let ax1 = ax0 + r.w as usize;
        for ly in r.y..r.bottom() {
            let ay = (self.area.y + ly) as usize;
            self.buf.clear_wide_edges(ay, ax0, ax1);
            let base = ay * stride;
            for lx in r.x..r.right() {
                let cell = f(lx, ly);
                debug_assert!(char_width(cell.ch) <= 1);
                self.buf.cells[base + (self.area.x + lx) as usize] = cell;
            }
        }
    }

    /// Fill `rect` with a horizontal two-color background gradient.
    pub fn fill_gradient_h(&mut self, rect: Rect, left: Color, right: Color) {
        let r = rect.intersect(self.rect());
        if r.is_empty() {
            return;
        }
        let a = left.resolve((0, 0, 0));
        let b = right.resolve((0, 0, 0));
        let stride = self.buf.width as usize;
        let ax0 = (self.area.x + r.x) as usize;
        let len = r.w as usize;
        let denom = if r.w <= 1 { 1.0 } else { (r.w - 1) as f32 };
        // Precompute one color per column.
        let mut colors = Vec::with_capacity(len);
        for lx in r.x..r.right() {
            let t = if r.w <= 1 {
                0.0
            } else {
                (lx - r.x) as f32 / denom
            };
            let (cr, cg, cb) = mix(a, b, t);
            colors.push(Color::Rgb(cr, cg, cb));
        }
        for ly in r.y..r.bottom() {
            let base = (self.area.y + ly) as usize * stride + ax0;
            for (cell, color) in self.buf.cells[base..base + len]
                .iter_mut()
                .zip(colors.iter())
            {
                cell.style.bg = *color;
            }
        }
    }

    /// Fill `rect` with a vertical two-color background gradient.
    pub fn fill_gradient_v(&mut self, rect: Rect, top: Color, bottom: Color) {
        let r = rect.intersect(self.rect());
        if r.is_empty() {
            return;
        }
        let a = top.resolve((0, 0, 0));
        let b = bottom.resolve((0, 0, 0));
        let stride = self.buf.width as usize;
        let ax0 = (self.area.x + r.x) as usize;
        let len = r.w as usize;
        let denom = if r.h <= 1 { 1.0 } else { (r.h - 1) as f32 };
        for ly in r.y..r.bottom() {
            let t = if r.h <= 1 {
                0.0
            } else {
                (ly - r.y) as f32 / denom
            };
            let (cr, cg, cb) = mix(a, b, t);
            let color = Color::Rgb(cr, cg, cb);
            let base = (self.area.y + ly) as usize * stride + ax0;
            for cell in &mut self.buf.cells[base..base + len] {
                cell.style.bg = color;
            }
        }
    }

    /// Reset every cell in the view to blank default-styled cells.
    ///
    /// This resets the cell layer only; grid rules, vector layers, big-text
    /// layers and pixel text layers are separate layers and are not modified.
    /// Use [`Buffer::clear`] to reset the whole buffer including rules,
    /// vectors, big text and pixel text layers.
    pub fn clear(&mut self) {
        self.clear_style(Style::DEFAULT);
    }
}

impl Buffer {
    /// Fill every cell with `ch` and `style`, and clear the grid-rule,
    /// vector, big-text and pixel text layers. This replaces the whole buffer
    /// (equivalent to [`Buffer::clear`] followed by a single-cell fill).
    ///
    /// `ch` must be a single-width character.
    pub fn fill(&mut self, ch: char, style: Style) {
        debug_assert!(char_width(ch) <= 1);
        self.cells.fill(Cell::styled(ch, style));
        self.v_rules.fill(None);
        self.h_rules.fill(None);
        self.vectors.clear();
        self.big_text.clear();
        self.text_layers.clear();
        self.ime_position = None;
        self.window_drag_rects.clear();
        self.window_controls_rect = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::style::Mods;

    #[test]
    fn print_and_overlay_inherit_colors() {
        let mut buf = Buffer::new(10, 3);
        {
            let mut v = buf.view();
            v.fill_bg(v.rect(), Color::rgb(1, 2, 3));
            v.print(1, 1, "hi", Style::new().fg(Color::rgb(250, 0, 0)));
        }
        let c = buf.cell(1, 1);
        assert_eq!(c.ch, 'h');
        assert_eq!(c.style.fg, Color::rgb(250, 0, 0));
        // Reset bg in the overlay inherited the filled background.
        assert_eq!(c.style.bg, Color::rgb(1, 2, 3));
    }

    #[test]
    fn print_clips_at_view_region() {
        let mut buf = Buffer::new(8, 2);
        {
            let mut v = buf.view();
            let mut sub = v.region(Rect::new(2, 0, 4, 2));
            let n = sub.print(0, 0, "abcdef", Style::new());
            assert_eq!(n, 4);
            sub.print_clipped(0, 1, 3, "xyz!", Style::new());
        }
        assert_eq!(buf.cell(2, 0).ch, 'a');
        assert_eq!(buf.cell(5, 0).ch, 'd');
        assert_eq!(buf.cell(6, 0).ch, ' ');
        assert_eq!(buf.cell(4, 1).ch, 'z');
        assert_eq!(buf.cell(5, 1).ch, ' ');
    }

    #[test]
    fn print_aligned_clips_and_aligns() {
        let mut buf = Buffer::new(6, 1);
        {
            let mut v = buf.view();
            v.print_aligned(0, 0, 6, "ab", Align::Right, Style::new());
        }
        assert_eq!(buf.cell(4, 0).ch, 'a');
        assert_eq!(buf.cell(5, 0).ch, 'b');
    }

    #[test]
    fn wide_chars_occupy_two_cells_and_are_cleaned_on_overwrite() {
        let mut buf = Buffer::new(6, 1);
        {
            let mut v = buf.view();
            let n = v.print(1, 0, "中文", Style::new());
            assert_eq!(n, 4);
        }
        assert_eq!(buf.cell(1, 0).ch, '中');
        assert_eq!(buf.cell(2, 0).ch, '\0');
        assert_eq!(buf.cell(3, 0).ch, '文');
        assert_eq!(buf.cell(4, 0).ch, '\0');
        // Overwrite the second half of the wide char: the leading half must
        // be blanked too.
        {
            let mut v = buf.view();
            v.print(2, 0, "X", Style::new());
        }
        assert_eq!(buf.cell(1, 0).ch, ' ');
        assert_eq!(buf.cell(2, 0).ch, 'X');
        // Overwrite the first half: the continuation must be blanked.
        {
            let mut v = buf.view();
            v.print(3, 0, "Y", Style::new());
        }
        assert_eq!(buf.cell(3, 0).ch, 'Y');
        assert_eq!(buf.cell(4, 0).ch, ' ');
    }

    #[test]
    fn black_squares_stay_single_width_and_forced_grip_pair_cleans_up() {
        use crate::split::{ResizeGripState, render_resize_grip};

        assert_eq!(char_width('■'), 1);
        assert_eq!(text_width("■"), 1);
        assert_eq!(char_width('◼'), 1);
        assert_eq!(text_width("◼"), 1);
        assert_eq!(text_width("a■◼b"), 4);

        let mut buf = Buffer::new(6, 1);
        {
            let mut v = buf.view();
            let n = v.print(0, 0, "◼■", Style::new());
            assert_eq!(n, 2);
        }
        assert_eq!(buf.cell(0, 0).ch, '◼');
        assert_eq!(buf.cell(1, 0).ch, '■');
        assert_eq!(buf.cell(2, 0).ch, ' ');

        // The resize-grip helper is the only path that writes a forced-wide
        // U+25FC pair (lead + '\0' continuation) spanning two cells; its
        // overlay preserves underlying cell backgrounds.
        let bg = Color::rgb(7, 8, 9);
        let mut grip_buf = Buffer::new(6, 1);
        {
            let mut v = grip_buf.view();
            v.fill_char(v.rect(), 'X', Style::new().bg(bg));
            assert!(render_resize_grip(
                &mut v,
                Rect::new(2, 0, 2, 1),
                ResizeGripState::Normal
            ));
        }
        assert_eq!(grip_buf.cell(2, 0).ch, '◼');
        assert_eq!(grip_buf.cell(3, 0).ch, '\0');
        assert_eq!(grip_buf.cell(2, 0).style.bg, bg);
        assert_eq!(grip_buf.cell(3, 0).style.bg, bg);
        assert_eq!(grip_buf.cell(1, 0).ch, 'X');
        assert_eq!(grip_buf.cell(4, 0).ch, 'X');

        // Overwriting the continuation half clears the leader half.
        {
            let mut v = grip_buf.view();
            v.print(3, 0, "Y", Style::new());
        }
        assert_eq!(grip_buf.cell(2, 0).ch, ' ');
        assert_eq!(grip_buf.cell(2, 0).style.bg, bg);
        assert_eq!(grip_buf.cell(3, 0).ch, 'Y');

        // Overwriting the leader half clears the continuation half.
        {
            let mut v = grip_buf.view();
            assert!(render_resize_grip(
                &mut v,
                Rect::new(2, 0, 2, 1),
                ResizeGripState::Normal
            ));
            v.print(2, 0, "Z", Style::new());
        }
        assert_eq!(grip_buf.cell(2, 0).ch, 'Z');
        assert_eq!(grip_buf.cell(3, 0).ch, ' ');
        assert_eq!(grip_buf.cell(3, 0).style.bg, bg);
    }

    #[test]
    fn fill_with_and_gradients() {
        let mut buf = Buffer::new(5, 2);
        {
            let mut v = buf.view();
            v.fill_with(Rect::new(0, 0, 5, 2), |x, y| {
                Cell::styled(
                    if (x + y) % 2 == 0 { '#' } else { '.' },
                    Style::new().bg(Color::hex(0x102030)),
                )
            });
            v.fill_gradient_h(
                Rect::new(0, 0, 5, 1),
                Color::hex(0x000000),
                Color::hex(0xFFFFFF),
            );
        }
        assert_eq!(buf.cell(0, 0).ch, '#');
        assert_eq!(buf.cell(0, 1).ch, '.');
        assert_eq!(buf.cell(1, 1).ch, '#');
        assert_eq!(buf.cell(0, 0).style.bg, Color::rgb(0, 0, 0));
        assert_eq!(buf.cell(2, 0).style.bg, Color::rgb(128, 128, 128));
        assert_eq!(buf.cell(4, 0).style.bg, Color::rgb(255, 255, 255));
    }

    #[test]
    fn ime_position_is_frame_metadata_in_absolute_cells() {
        let mut buf = Buffer::new(10, 4);
        assert_eq!(buf.ime_position(), None);
        {
            let mut v = buf.view();
            let mut sub = v.region(Rect::new(3, 1, 4, 2));
            sub.set_ime_position(1, 1);
        }
        assert_eq!(buf.ime_position(), Some((4, 2)));
        // Clamped to the view and later reset by clear/fill.
        {
            let mut v = buf.view();
            v.set_ime_position(99, 99);
        }
        assert_eq!(buf.ime_position(), Some((9, 3)));
        buf.clear();
        assert_eq!(buf.ime_position(), None);
        {
            let mut v = buf.view();
            v.set_ime_position(2, 2);
        }
        buf.fill(' ', Style::default());
        assert_eq!(buf.ime_position(), None);
    }

    #[test]
    fn window_drag_and_controls_rects_are_frame_metadata() {
        let mut buf = Buffer::new(12, 3);
        assert!(buf.window_drag_rects().is_empty());
        assert_eq!(buf.window_controls_rect(), None);
        buf.set_window_controls_rect(Some(Rect::new(3, 0, 9, 1)));
        {
            let mut v = buf.view();
            assert_eq!(v.window_controls_rect(), Some(Rect::new(3, 0, 9, 1)));
            // Clipped to the view and stored in absolute cells.
            v.add_window_drag_rect(Rect::new(10, 0, 10, 1));
        }
        assert_eq!(buf.window_drag_rects(), &[Rect::new(10, 0, 2, 1)]);
        {
            let mut v = buf.view();
            let mut sub = v.region(Rect::new(2, 0, 4, 2));
            sub.add_window_drag_rect(Rect::new(1, 0, 6, 1));
            assert_eq!(sub.window_controls_rect(), Some(Rect::new(3, 0, 9, 1)));
        }
        assert_eq!(
            buf.window_drag_rects(),
            &[Rect::new(10, 0, 2, 1), Rect::new(3, 0, 3, 1)]
        );
        {
            let mut v = buf.view();
            let mut sub = v.region(Rect::new(2, 0, 4, 2));
            sub.set_window_drag_rect(Rect::new(0, 0, 1, 1));
        }
        assert_eq!(buf.window_drag_rects(), &[Rect::new(2, 0, 1, 1)]);
        buf.clear();
        assert!(buf.window_drag_rects().is_empty());
        assert_eq!(buf.window_controls_rect(), None);
        {
            let mut v = buf.view();
            v.set_window_drag_rect(Rect::new(0, 0, 2, 1));
        }
        assert_eq!(buf.window_drag_rects(), &[Rect::new(0, 0, 2, 1)]);
        buf.fill(' ', Style::default());
        assert!(buf.window_drag_rects().is_empty());
    }

    #[test]
    fn resize_keeps_content_and_repairs_split_wide_char() {
        let mut buf = Buffer::new(4, 1);
        {
            let mut v = buf.view();
            v.print(0, 0, "中a", Style::new());
        }
        buf.resize(2, 1);
        // '中' occupied cells 0..2 before; resizing to width 2 keeps it whole.
        assert_eq!(buf.cell(0, 0).ch, '中');
        assert_eq!(buf.cell(1, 0).ch, '\0');
        buf.resize(1, 1);
        assert_eq!(buf.cell(0, 0).ch, ' ');
    }

    #[test]
    fn buffer_fill_replaces_all_layers() {
        let mut buf = Buffer::new(5, 2);
        {
            let mut v = buf.view();
            v.hline(0, 1, 5, Line::thin(Color::rgb(9, 9, 9)));
            let mut chart = v.vector(Rect::new(0, 0, 5, 2));
            chart.line(
                0.0,
                0.0,
                5.0,
                2.0,
                crate::Stroke::new(Color::rgb(1, 2, 3), 1.0),
            );
        }
        assert!(buf.horizontal_rule(0, 1).is_some());
        assert_eq!(buf.vectors().len(), 1);
        buf.fill('x', Style::new().bg(Color::rgb(4, 5, 6)));
        assert_eq!(buf.cell(4, 1).ch, 'x');
        assert_eq!(buf.cell(0, 0).style.bg, Color::rgb(4, 5, 6));
        assert!(buf.horizontal_rule(0, 1).is_none());
        assert!(buf.vectors().is_empty());
    }

    #[test]
    fn rect_fills_clear_wide_halves_at_edges() {
        // Overwriting the continuation half of a wide char clears its leader.
        let mut buf = Buffer::new(6, 1);
        let fg = Color::rgb(10, 20, 30);
        {
            let mut v = buf.view();
            v.print(1, 0, "中", Style::new().fg(fg));
            v.fill_char(Rect::new(2, 0, 1, 1), '.', Style::new());
        }
        assert_eq!(buf.cell(1, 0).ch, ' ');
        assert_eq!(buf.cell(1, 0).style.fg, fg); // style preserved
        assert_eq!(buf.cell(2, 0).ch, '.');

        // Overwriting only the leading half clears the continuation outside.
        let mut buf = Buffer::new(6, 1);
        let bg = Color::rgb(1, 2, 3);
        {
            let mut v = buf.view();
            v.print(2, 0, "中", Style::new().bg(bg));
            v.fill_with(Rect::new(1, 0, 2, 1), |_, _| {
                Cell::styled('#', Style::new())
            });
        }
        assert_eq!(buf.cell(1, 0).ch, '#');
        assert_eq!(buf.cell(2, 0).ch, '#');
        assert_eq!(buf.cell(3, 0).ch, ' ');
        assert_eq!(buf.cell(3, 0).style.bg, bg);
        assert_eq!(buf.cell(4, 0).ch, ' ');
    }

    #[test]
    fn ascii_fast_paths_match_general_behavior() {
        assert_eq!(char_width('A'), 1);
        assert_eq!(char_width(' '), 1);
        assert_eq!(char_width('\0'), 0);
        assert_eq!(char_width('\n'), 0);
        assert_eq!(char_width('中'), 2);
        assert_eq!(text_width("ab\ncd"), 4);
        assert_eq!(text_width("a\0中"), 3); // NUL is a zero-width control char

        let mut buf = Buffer::new(8, 1);
        {
            let mut v = buf.view();
            v.fill_bg(Rect::new(0, 0, 8, 1), Color::rgb(5, 6, 7));
            v.print_spans(
                0,
                0,
                &[
                    ("ab", Style::new().fg(Color::rgb(1, 2, 3))),
                    ("cd", Style::new().bold()),
                ],
            );
        }
        assert_eq!(buf.cell(0, 0).ch, 'a');
        assert_eq!(buf.cell(0, 0).style.bg, Color::rgb(5, 6, 7));
        assert_eq!(buf.cell(2, 0).ch, 'c');
        assert!(buf.cell(2, 0).style.mods.contains(Mods::BOLD));
    }

    #[test]
    fn darken_scales_cells_rules_and_partial_vectors() {
        use crate::vector::{Fill, VectorOp};
        let mut buf = Buffer::new(10, 5);
        let (fill, rule) = (Color::rgb(100, 200, 80), Color::rgb(120, 100, 80));
        {
            let mut v = buf.view();
            v.fill_bg(v.rect(), Color::rgb(100, 200, 100));
            v.outline(Rect::new(0, 0, 10, 5), Line::thin(rule));
            v.hline(0, 2, 10, Line::thin(rule));
            let mut c = v.vector(Rect::new(3, 1, 5, 2));
            c.fill_rect(0.0, 0.0, 5.0, 2.0, Fill::new(fill));
        }
        {
            let mut v = buf.view();
            v.darken(Rect::new(0, 0, 6, 5), 0.5);
        }
        // Cells inside vs outside the mask.
        assert_eq!(buf.cell(0, 0).style.bg, Color::rgb(50, 100, 50));
        assert_eq!(buf.cell(7, 0).style.bg, Color::rgb(100, 200, 100));
        // Rules: segments under the mask are scaled, outside ones untouched.
        assert_eq!(
            buf.horizontal_rule(0, 0).unwrap().color,
            Color::rgb(60, 50, 40)
        );
        assert_eq!(buf.horizontal_rule(7, 0).unwrap().color, rule);
        assert_eq!(
            buf.vertical_rule(0, 2).unwrap().color,
            Color::rgb(60, 50, 40)
        );
        assert_eq!(buf.vertical_rule(10, 2).unwrap().color, rule);
        // Partially covered vector layer is split: one untouched piece and
        // one darkened piece.
        assert_eq!(buf.vectors().len(), 2);
        let pieces = buf.vectors();
        assert!(pieces.iter().any(|l| l.clip() == Rect::new(6, 1, 2, 2)));
        assert!(pieces.iter().any(|l| l.clip() == Rect::new(3, 1, 3, 2)));
        for layer in pieces {
            let color = match &layer.ops[0] {
                VectorOp::Fill { fill, .. } => fill.color,
                other => panic!("unexpected op: {other:?}"),
            };
            let expected = if layer.clip().x == 6 {
                fill
            } else {
                Color::rgb(50, 100, 40)
            };
            assert_eq!(color, expected);
        }
    }

    #[test]
    fn cover_replaces_cells_rules_and_clips_vectors() {
        use crate::vector::{Fill, VectorOp};
        let mut buf = Buffer::new(10, 5);
        {
            let mut v = buf.view();
            v.fill_char(v.rect(), 'x', Style::new().bg(Color::rgb(100, 200, 100)));
            v.outline(Rect::new(0, 0, 10, 5), Line::thin(Color::rgb(1, 2, 3)));
            v.hline(0, 2, 10, Line::thin(Color::rgb(1, 2, 3)));
            let mut c = v.vector(Rect::new(3, 1, 5, 2));
            c.fill_rect(0.0, 0.0, 5.0, 2.0, Fill::new(Color::rgb(10, 20, 30)));
        }
        {
            let mut v = buf.view();
            v.cover(Rect::new(0, 0, 6, 5), Style::new().bg(Color::rgb(5, 9, 16)));
        }
        assert_eq!(buf.cell(0, 0).ch, ' ');
        assert_eq!(buf.cell(0, 0).style.bg, Color::rgb(5, 9, 16));
        assert_eq!(buf.cell(7, 0).ch, 'x');
        assert_eq!(buf.horizontal_rule(0, 0), None);
        assert_eq!(
            buf.horizontal_rule(7, 0).unwrap().color,
            Color::rgb(1, 2, 3)
        );
        // Vector layer clipped to the outside piece Rect(6,1,2,2).
        assert_eq!(buf.vectors().len(), 1);
        assert_eq!(buf.vectors()[0].clip(), Rect::new(6, 1, 2, 2));
        match &buf.vectors()[0].ops[0] {
            VectorOp::Fill { fill, .. } => assert_eq!(fill.color, Color::rgb(10, 20, 30)),
            other => panic!("unexpected op: {other:?}"),
        }
    }
}
