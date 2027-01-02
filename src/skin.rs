//! Colors for the windows with a page, settings and tutor, from the theme of the lists. Every text stays readable, whatever colors the
//! user chose. No Windows code.

use crate::config::Config;

pub struct Skin {
    /// The variables that the pages use.
    pub css: String,
    pub back: u32,
    pub text: u32,
    pub dark: bool,
}

/// 0 is `a`, 100 is `b`.
fn mix(a: u32, b: u32, percent: u32) -> u32 {
    [16, 8, 0].iter().fold(0, |all, s| all | (((a >> s & 0xFF) * (100 - percent) + (b >> s & 0xFF) * percent + 50) / 100) << s)
}

fn light(rgb: u32) -> f64 {
    let part = |shift: u32| {
        let v = (rgb >> shift & 0xFF) as f64 / 255.0;
        if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
    };
    0.2126 * part(16) + 0.7152 * part(8) + 0.0722 * part(0)
}

/// As the guidelines for the web measure it: 1 to 21, and 4.5 for text.
fn contrast(a: u32, b: u32) -> f64 {
    let (a, b) = (light(a), light(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

/// Black or white, whichever can be read better on this.
fn ink(back: u32) -> u32 {
    if contrast(back, 0) > contrast(back, 0xFFFFFF) { 0 } else { 0xFFFFFF }
}

/// The color itself, or as little as needed of black or white in it, so it can be read on both.
fn readable(color: u32, on: [u32; 2], want: f64) -> u32 {
    let to = ink(on[0]);
    let all = (0..=100).step_by(5).map(|p| mix(color, to, p));
    all.into_iter().find(|&c| on.iter().all(|&b| contrast(c, b) >= want)).unwrap_or(to)
}

pub fn skin(c: &Config) -> Skin {
    let bar = c.bar_color;
    let text = readable(c.bar_text_color, [bar, bar], 7.0);
    let dark = light(bar) < light(text);
    // What is on top is lighter, in both.
    let (back, card) = if dark { (bar, mix(bar, 0xFFFFFF, 6)) } else { (mix(bar, 0, 4), bar) };
    let on = [card, back];
    let accent = readable(c.outline_color, on, 4.5);
    let chosen = c.bar_selected_color;
    let soft = [chosen, mix(back, accent, 15)].into_iter().find(|&s| contrast(s, text) >= 4.5).unwrap_or(card);
    let (bad, good) = if dark { (0xFF9B93, 0x7DDBA4) } else { (0xB3261E, 0x1A7F4B) };
    let good = readable(good, on, 4.5);
    let colors = [
        ("bg", back),
        ("card", card),
        ("line", mix(back, text, 16)),
        ("edge", readable(mix(back, text, 45), on, 3.0)),
        ("text", text),
        ("dim", readable(mix(text, back, 35), on, 4.5)),
        ("accent", accent),
        ("on-accent", ink(accent)),
        ("soft", soft),
        ("field", if dark { back } else { card }),
        ("bad", readable(bad, on, 4.5)),
        ("good", good),
        ("on-good", ink(good)),
    ];
    let colors: String = colors.iter().map(|(name, rgb)| format!("--{name}:#{rgb:06x};")).collect();
    let round = c.bar_corners.clamp(0, 14);
    let css = format!(":root{{color-scheme:{};{colors}--round:{round}px;--round-in:{}px}}", if dark { "dark" } else { "light" }, round.min(8));
    Skin { css, back, text, dark }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn color(css: &str, name: &str) -> u32 {
        let at = css.split(&format!("--{name}:#")).nth(1).unwrap();
        u32::from_str_radix(&at[..6], 16).unwrap()
    }

    #[test]
    fn contrast_is_measured_as_on_the_web() {
        assert_eq!((contrast(0, 0xFFFFFF).round(), contrast(0x123456, 0x123456)), (21.0, 1.0));
        assert!((contrast(0x767676, 0xFFFFFF) - 4.54).abs() < 0.01);
        assert_eq!((mix(0, 0xFFFFFF, 0), mix(0, 0xFFFFFF, 100), mix(0x102030, 0x304050, 50)), (0, 0xFFFFFF, 0x203040));
    }

    #[test]
    fn everything_can_be_read_in_any_theme() {
        let some = [0x000000, 0xFFFFFF, 0x808080, 0x121118, 0xFF0000, 0xFFFF00, 0x0040C0, 0xF7F7F9];
        for bar in some {
            for other in some {
                let c = Config { bar_color: bar, bar_text_color: other, outline_color: other, bar_selected_color: other, ..Config::default() };
                let s = skin(&c);
                for back in ["bg", "card"] {
                    for (name, want) in [("text", 4.5), ("dim", 4.5), ("accent", 4.5), ("bad", 4.5), ("good", 4.5), ("edge", 3.0)] {
                        let found = contrast(color(&s.css, name), color(&s.css, back));
                        assert!(found >= want, "{name} on {back}: {found} with {bar:06x} {other:06x}");
                    }
                }
                for (text, back) in [("on-accent", "accent"), ("on-good", "good"), ("text", "soft")] {
                    assert!(contrast(color(&s.css, text), color(&s.css, back)) >= 4.5, "{text} on {back} with {bar:06x} {other:06x}");
                }
            }
        }
    }

    #[test]
    fn a_good_theme_stays_as_it_is() {
        let c = Config { bar_color: 0x121118, bar_text_color: 0xF6F6F8, outline_color: 0xA99EFF, bar_selected_color: 0x37334D, bar_corners: 14, ..Config::default() };
        let s = skin(&c);
        assert!(s.dark && s.css.contains("--bg:#121118;") && s.css.contains("--accent:#a99eff;") && s.css.contains("--soft:#37334d;"));
        assert!(s.css.starts_with(":root{color-scheme:dark;") && s.css.ends_with("--round:14px;--round-in:8px}"));
    }
}
