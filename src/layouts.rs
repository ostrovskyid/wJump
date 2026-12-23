//! What a text would be if it was typed in another keyboard layout. Pure logic.

/// What each key types, without and with Shift. The keys are in the same order in every layout.
pub type Layout = Vec<[Option<char>; 2]>;

/// The other readings of a text, best first, each with the number of its layout. Those that change
/// nothing are left out.
pub fn readings(text: &str, layouts: &[Layout]) -> Vec<(String, usize)> {
    let Some(from) = typed_in(text, layouts) else { return vec![] };
    let mut others: Vec<usize> = (0..layouts.len()).filter(|&i| i != from).collect();
    // Two layouts with one alphabet are rarely mixed up: "руддщ" is meant to be "hello".
    others.sort_by_key(|&i| script(&layouts[i]) == script(&layouts[from]));
    let mut out: Vec<(String, usize)> = vec![];
    for to in others {
        let new = convert(text, &layouts[from], &layouts[to]);
        if new != text && out.iter().all(|(o, _)| *o != new) {
            out.push((new, to));
        }
    }
    out
}

/// The layout that has the most of these characters. None if it has none of the letters.
pub fn typed_in(text: &str, layouts: &[Layout]) -> Option<usize> {
    let count = |l: &Layout, letters: bool| {
        text.chars().filter(|&c| !letters || c.is_alphabetic()).filter(|&c| find(l, c).is_some()).count()
    };
    let score = |i: &usize| (count(&layouts[*i], true), count(&layouts[*i], false));
    // Of equal ones the first.
    (0..layouts.len()).rev().max_by_key(score).filter(|i| score(i).1 > 0)
}

fn find(layout: &Layout, c: char) -> Option<(usize, usize)> {
    layout.iter().enumerate().find_map(|(i, key)| Some((i, key.iter().position(|&k| k == Some(c))?)))
}

fn convert(text: &str, from: &Layout, to: &Layout) -> String {
    let other = |c| find(from, c).and_then(|(key, shift)| to[key][shift]);
    text.chars().map(|c| other(c).unwrap_or(c)).collect()
}

/// Latin, Cyrillic and so on, told by the middle letter key.
fn script(layout: &Layout) -> Option<u32> {
    let letter = layout.iter().filter_map(|k| k[0]).filter(|c| c.is_alphabetic()).max()?;
    Some(letter as u32 >> 8)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn layout(plain: &str, shifted: &str) -> Layout {
        plain.chars().zip(shifted.chars()).map(|(p, s)| [Some(p), Some(s)]).collect()
    }
    fn three() -> [Layout; 3] {
        [
            layout("qwertyuiop[]asdfghjkl;'zxcvbnm,./", "QWERTYUIOP{}ASDFGHJKL:\"ZXCVBNM<>?"),
            layout("йцукенгшщзхїфівапролджєячсмитьбю.", "ЙЦУКЕНГШЩЗХЇФІВАПРОЛДЖЄЯЧСМИТЬБЮ,"),
            layout("йцукенгшщзхъфывапролджэячсмитьбю.", "ЙЦУКЕНГШЩЗХЪФЫВАПРОЛДЖЭЯЧСМИТЬБЮ,"),
        ]
    }

    #[test]
    fn text_is_read_in_the_other_layouts() {
        let of = |text| readings(text, &three());
        assert_eq!(of("ghbdsn"), [("привіт".into(), 1), ("привыт".into(), 2)]);
        assert_eq!(of("ghbdtn"), [("привет".into(), 1)], "the same in both");
        assert_eq!(of("Ghbdsn? zr cghfdb&").first().unwrap().0, "Привіт, як справи&");
        assert_eq!(of(";bnnz")[0].0, "життя");
        assert_eq!(of("руддщ"), [("hello".into(), 0)]);
        assert_eq!(of("Руддщб цщкдв ")[0].0, "Hello, world ");
        assert_eq!(of("ршіекн")[0], ("histry".into(), 0), "another alphabet comes first");
        assert_eq!(of("123 !"), []);
        assert_eq!(of(""), []);
        assert_eq!(readings("abc", &[]), []);
    }
}
