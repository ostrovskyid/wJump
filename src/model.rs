//! Data shared by scanners, modes and actions. No Windows types here.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl Rect {
    pub fn new(left: i32, top: i32, right: i32, bottom: i32) -> Self {
        Self { left, top, right, bottom }
    }
    pub fn width(&self) -> i32 {
        self.right - self.left
    }
    pub fn height(&self) -> i32 {
        self.bottom - self.top
    }
    pub fn center(&self) -> (i32, i32) {
        (self.left + self.width() / 2, self.top + self.height() / 2)
    }
    pub fn intersect(&self, o: &Rect) -> Option<Rect> {
        let r = Rect::new(
            self.left.max(o.left),
            self.top.max(o.top),
            self.right.min(o.right),
            self.bottom.min(o.bottom),
        );
        (r.width() > 0 && r.height() > 0).then_some(r)
    }
    pub fn union(&self, o: &Rect) -> Rect {
        Rect::new(
            self.left.min(o.left),
            self.top.min(o.top),
            self.right.max(o.right),
            self.bottom.max(o.bottom),
        )
    }
}

/// Something clickable. `name` and `kind` are what a future search mode will match on.
#[derive(Clone, Debug)]
pub struct Element {
    pub rect: Rect,
    pub name: String,
    pub kind: i32,
    pub invokable: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Click,
    DoubleClick,
    RightClick,
}

/// Drops elements covering practically the same area (e.g. a list item and the link filling it).
pub fn dedup(elements: Vec<Element>) -> Vec<Element> {
    const TOLERANCE: i32 = 4;
    let near = |a: i32, b: i32| (a - b).abs() <= TOLERANCE;
    let mut out: Vec<Element> = Vec::with_capacity(elements.len());
    for e in elements {
        let twin = out.iter_mut().find(|o| {
            near(o.rect.left, e.rect.left)
                && near(o.rect.top, e.rect.top)
                && near(o.rect.right, e.rect.right)
                && near(o.rect.bottom, e.rect.bottom)
        });
        match twin {
            Some(t) if t.name.is_empty() => *t = e,
            Some(_) => {}
            None => out.push(e),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn el(l: i32, name: &str) -> Element {
        Element { rect: Rect::new(l, 0, l + 50, 20), name: name.into(), kind: 0, invokable: true }
    }

    #[test]
    fn dedup_merges_twins_and_keeps_the_name() {
        let out = dedup(vec![el(0, ""), el(2, "Save"), el(100, "Open")]);
        let names: Vec<_> = out.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, ["Save", "Open"]);
    }

    #[test]
    fn intersect_rejects_disjoint() {
        assert!(Rect::new(0, 0, 5, 5).intersect(&Rect::new(5, 0, 9, 5)).is_none());
    }
}
