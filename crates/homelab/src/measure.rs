//! Title measurement with Inter's advance widths, so the task column knows
//! whether a title wraps to a second line.

use std::sync::LazyLock;

use skrifa::instance::{LocationRef, Size};
use skrifa::{FontRef, GlyphId, MetadataProvider};

/// Share of the line width kept free, so a title that nearly fills the line
/// is treated as wrapping.
pub(crate) const MARGIN: f32 = 0.04;

static FONT: LazyLock<FontRef<'static>> = LazyLock::new(|| {
    FontRef::new(include_bytes!("../../../assets/fonts/Inter.ttf")).expect("Inter.ttf parses")
});

/// Inter's tabular digits (`zero.tf` to `nine.tf`): the template sets
/// `font-variant-numeric: tabular-nums`, so every digit is drawn this wide.
static TABULAR_DIGITS: LazyLock<[Option<GlyphId>; 10]> = LazyLock::new(|| {
    const NAMES: [&str; 10] = [
        "zero", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine",
    ];
    let names = FONT.glyph_names();
    NAMES.map(|n| {
        let tf = format!("{n}.tf");
        names
            .iter()
            .find(|(_, name)| name.as_str() == tf)
            .map(|(g, _)| g)
    })
});

/// Sum of Inter advance widths at `font_px` and the given `wght`, digits as
/// tabular figures. The optical size follows the font size, as the renderer
/// sets it: Inter's `opsz` axis (14 to 32) draws larger text tighter.
pub(crate) fn text_width(s: &str, font_px: f32, weight: f32) -> f32 {
    let font = &*FONT;
    let location = font
        .axes()
        .location([("wght", weight), ("opsz", font_px.clamp(14.0, 32.0))]);
    let metrics = font.glyph_metrics(Size::new(font_px), LocationRef::from(&location));
    let charmap = font.charmap();
    let fallback = charmap.map('0');
    let digits = &*TABULAR_DIGITS;
    s.chars()
        .map(|c| {
            c.to_digit(10)
                .and_then(|d| digits[d as usize])
                .or_else(|| charmap.map(c))
                .or(fallback)
                .and_then(|g| metrics.advance_width(g))
                .unwrap_or(0.0)
        })
        .sum()
}

/// Lines a title needs at weight 400: `1` or `2`. Greedy wrap on ASCII spaces;
/// a word wider than the line counts as a wrap, since the template breaks it.
pub(crate) fn lines(s: &str, font_px: f32, width: f32) -> u8 {
    let avail = width * (1.0 - MARGIN);
    let space = text_width(" ", font_px, 400.0);
    let mut used = 0.0;
    for word in s.split(' ').filter(|w| !w.is_empty()) {
        let w = text_width(word, font_px, 400.0);
        if w > avail {
            return 2;
        }
        if used == 0.0 {
            used = w;
        } else if used + space + w <= avail {
            used += space + w;
        } else {
            return 2;
        }
    }
    1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wider_text_measures_wider() {
        assert!(text_width("WWW", 21.0, 400.0) > text_width("iii", 21.0, 400.0));
    }

    #[test]
    fn width_scales_with_size() {
        let a = text_width("Zamówić kawę", 32.0, 400.0);
        let b = text_width("Zamówić kawę", 64.0, 400.0);
        assert!((b - 2.0 * a).abs() < 0.5, "{a} vs {b}");
    }

    #[test]
    fn optical_size_follows_font_size() {
        // At 23 px Inter's opsz axis draws about 5% tighter than at 14.
        let small = text_width("Zamówić kawę", 14.0, 400.0) / 14.0;
        let large = text_width("Zamówić kawę", 23.0, 400.0) / 23.0;
        assert!(large < small * 0.97, "{small} vs {large} per px");
    }

    #[test]
    fn digits_are_tabular() {
        // The template draws tabular figures: every digit as wide as `0`'s
        // tabular form, wider than the proportional `1`.
        let one = text_width("1111111111", 21.0, 400.0);
        let zero = text_width("0000000000", 21.0, 400.0);
        assert_eq!(one, zero);
        assert!(
            text_width("1", 21.0, 400.0) > 13.0,
            "{}",
            text_width("1", 21.0, 400.0)
        );
    }

    #[test]
    fn bold_measures_wider() {
        assert!(text_width("18:00", 21.0, 600.0) > text_width("18:00", 21.0, 400.0));
    }

    #[test]
    fn short_title_is_one_line() {
        assert_eq!(lines("Zamówić kawę", 21.0, 375.0), 1);
    }

    #[test]
    fn long_title_is_two_lines() {
        let s =
            "Zadzwonić do hydraulika w sprawie cieknącego zaworu pod zlewem w łazience na górze";
        assert!(s.chars().count() >= 80);
        assert_eq!(lines(s, 21.0, 375.0), 2);
    }

    #[test]
    fn unbreakable_word_counts_as_two_lines() {
        let s = "https://example.com/a/very/long/path/that/never/breaks/anywhere";
        assert!(s.len() >= 60);
        assert_eq!(lines(s, 21.0, 375.0), 2);
    }

    #[test]
    fn margin_tips_near_edge_to_two() {
        let s = "Zamówić kawę";
        let w = text_width(s, 21.0, 400.0) / 0.98;
        assert_eq!(lines(s, 21.0, w), 2);
        assert_eq!(lines(s, 21.0, w / 0.98 * 1.1), 1);
    }
}
