//! Title measurement through the renderer's own layout, so the task column
//! knows whether a title wraps to a second line. The text is laid out with the
//! renderer's fonts and shaping, emoji and their sequences included.

use tablica_core::render::{MeasuredNode, measure};
use tracing::warn;

/// Share of the line width kept free, so a title that nearly fills the line
/// is treated as wrapping.
pub(crate) const MARGIN: f32 = 0.04;

/// What the template sets on every text this module measures: Inter, falling
/// back to Noto Emoji, with tabular figures.
const BASE: &str = "font-family: Inter; font-variant-numeric: tabular-nums;";

/// Width of `s` on one line at `font_px` and the given `wght`, as the
/// renderer draws it. `0` if it cannot be laid out.
pub(crate) fn text_width(s: &str, font_px: f32, weight: f32) -> f32 {
    let html = format!(
        r#"<div style="{BASE} font-size: {font_px}px; font-weight: {weight}; white-space: pre;">{}</div>"#,
        escape(s)
    );
    match measure(&html) {
        Ok(node) => runs(&node).map(|(_, w)| w).sum(),
        Err(e) => {
            warn!(error = %e, "measuring text width");
            0.0
        }
    }
}

/// Lines a title needs at weight 400: `1` or `2`. The renderer wraps it in
/// `width` less the margin, breaking a word too long for the line as the
/// template does (`overflow-wrap: anywhere`). `2` if it cannot be laid out.
pub(crate) fn lines(s: &str, font_px: f32, width: f32) -> u8 {
    let avail = width * (1.0 - MARGIN);
    let html = format!(
        r#"<div style="{BASE} width: {avail}px; font-size: {font_px}px; font-weight: 400; white-space: normal; overflow-wrap: anywhere;">{}</div>"#,
        escape(s)
    );
    match measure(&html) {
        Ok(node) => {
            let mut tops: Vec<f32> = runs(&node).map(|(y, _)| y).collect();
            tops.sort_by(f32::total_cmp);
            tops.dedup_by(|a, b| (*a - *b).abs() < 1.0);
            if tops.len() > 1 { 2 } else { 1 }
        }
        Err(e) => {
            warn!(error = %e, "measuring title lines");
            2
        }
    }
}

/// Every text run under `node`: its top and its width.
fn runs(node: &MeasuredNode) -> Box<dyn Iterator<Item = (f32, f32)> + '_> {
    Box::new(
        node.runs
            .iter()
            .map(|r| (r.y, r.width))
            .chain(node.children.iter().flat_map(runs)),
    )
}

fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            c => out.push(c),
        }
    }
    out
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
        assert!(text_width("Zamówić kawę", 21.0, 600.0) > text_width("Zamówić kawę", 21.0, 400.0));
    }

    #[test]
    fn emoji_measure_wider_than_a_digit() {
        // Inter has no 🎉: it takes Noto Emoji's advance, wider than a digit.
        let party = text_width("🎉", 21.0, 400.0);
        assert!(party > text_width("0", 21.0, 400.0) * 1.5, "{party}");
        assert!(party < 21.0 * 1.5, "{party}");
    }

    #[test]
    fn sequences_the_renderer_does_not_join_measure_as_drawn() {
        // ❤️ comes from Inter, so the renderer cannot join it with 🔥 into
        // Noto Emoji's one glyph: the fire is drawn too.
        let heart = text_width("❤️", 21.0, 400.0);
        let both = text_width("❤️\u{200D}🔥", 21.0, 400.0);
        assert!(both > heart * 1.4, "{both} vs {heart}");
    }

    #[test]
    fn markup_characters_measure_as_text() {
        assert!(text_width("a <b> & c", 21.0, 400.0) > text_width("a b c", 21.0, 400.0));
    }

    #[test]
    fn emoji_sequences_measure_as_one_emoji() {
        let one = text_width("👍", 21.0, 400.0);
        for seq in ["👍🏽", "👨‍👩‍👧", "🇵🇱", "🏳️‍🌈"] {
            let w = text_width(seq, 21.0, 400.0);
            assert!((w - one).abs() < one * 0.5, "{seq}: {w} vs {one}");
        }
    }

    #[test]
    fn emoji_push_a_title_onto_two_lines() {
        let s = "Zgłoszenie do księgowej";
        let w = text_width(s, 21.0, 400.0) / (1.0 - MARGIN) + 1.0;
        assert_eq!(lines(s, 21.0, w), 1);
        assert_eq!(lines(&format!("{s} 🎉🎉"), 21.0, w), 2);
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
