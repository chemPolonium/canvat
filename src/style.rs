//! Text attributes and cell styles.
//!
//! # Example
//!
//! ```
//! use canvat::{Buffer, Color, Mods, Style};
//!
//! let mut buf = Buffer::new(10, 1);
//! let mut view = buf.view();
//! view.print(
//!     0,
//!     0,
//!     "ok",
//!     Style::new().fg(Color::hex(0x3DD68C)).bold().underline(),
//! );
//! let cell = buf.cell(0, 0);
//! assert_eq!(cell.ch, 'o');
//! assert!(cell.style.mods.contains(Mods::BOLD));
//! assert!(cell.style.mods.contains(Mods::UNDERLINE));
//! ```

use std::ops::BitOr;

use crate::color::Color;

/// A small bitset of character modifiers.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Hash)]
pub struct Mods(u8);

impl Mods {
    /// No modifiers.
    pub const EMPTY: Mods = Mods(0);
    /// Bold / bright text.
    pub const BOLD: Mods = Mods(1 << 0);
    /// Dim / faint text.
    pub const DIM: Mods = Mods(1 << 1);
    /// Italic text.
    pub const ITALIC: Mods = Mods(1 << 2);
    /// Underlined text.
    pub const UNDERLINE: Mods = Mods(1 << 3);
    /// Swapped foreground and background.
    pub const REVERSED: Mods = Mods(1 << 4);

    /// True if all bits of `other` are set.
    pub const fn contains(self, other: Mods) -> bool {
        (self.0 & other.0) == other.0
    }

    /// Union of two modifier sets.
    pub const fn union(self, other: Mods) -> Mods {
        Mods(self.0 | other.0)
    }

    /// Remove all modifiers in `other` from this set.
    pub const fn without(self, other: Mods) -> Mods {
        Mods(self.0 & !other.0)
    }

    /// True if no modifier is set.
    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }

    /// Raw bits.
    pub const fn bits(self) -> u8 {
        self.0
    }
}

impl BitOr for Mods {
    type Output = Mods;

    fn bitor(self, rhs: Mods) -> Mods {
        self.union(rhs)
    }
}

/// The style of a character cell: foreground, background and modifiers.
///
/// In overlaid drawing operations (`print`, lines, braille, ...), `Reset`
/// colors inherit the colors already present in the target cell, so printing
/// colored text on a filled background does not punch holes in it.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Hash)]
pub struct Style {
    /// Foreground (text / glyph) color.
    pub fg: Color,
    /// Background color.
    pub bg: Color,
    /// Text modifiers.
    pub mods: Mods,
}

impl Style {
    /// The default style: default colors, no modifiers.
    pub const DEFAULT: Style = Style {
        fg: Color::Reset,
        bg: Color::Reset,
        mods: Mods::EMPTY,
    };

    /// The default style: default colors, no modifiers.
    pub const fn new() -> Self {
        Self::DEFAULT
    }

    /// Set the foreground color.
    pub const fn fg(mut self, color: Color) -> Self {
        self.fg = color;
        self
    }

    /// Set the background color.
    pub const fn bg(mut self, color: Color) -> Self {
        self.bg = color;
        self
    }

    /// Enable bold.
    pub const fn bold(mut self) -> Self {
        self.mods = self.mods.union(Mods::BOLD);
        self
    }

    /// Enable dim.
    pub const fn dim(mut self) -> Self {
        self.mods = self.mods.union(Mods::DIM);
        self
    }

    /// Enable italic.
    pub const fn italic(mut self) -> Self {
        self.mods = self.mods.union(Mods::ITALIC);
        self
    }

    /// Enable underline.
    pub const fn underline(mut self) -> Self {
        self.mods = self.mods.union(Mods::UNDERLINE);
        self
    }

    /// Swap foreground and background.
    pub const fn reversed(mut self) -> Self {
        self.mods = self.mods.union(Mods::REVERSED);
        self
    }

    /// Replace the modifiers.
    pub const fn with_mods(mut self, mods: Mods) -> Self {
        self.mods = mods;
        self
    }

    /// Overlay `self` on top of `base`: `Reset` fg/bg inherit the base color,
    /// modifiers come from `self`.
    #[inline]
    pub(crate) const fn overlay(self, base: Style) -> Style {
        Style {
            fg: match self.fg {
                Color::Reset => base.fg,
                c => c,
            },
            bg: match self.bg {
                Color::Reset => base.bg,
                c => c,
            },
            mods: self.mods,
        }
    }
}
