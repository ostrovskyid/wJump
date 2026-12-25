//! Where the user was before: windows, and text fields in them. No Windows code.

const KEPT: usize = 50;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Place {
    pub window: isize,
    /// The number of a text field. None for the window as it is.
    pub field: Option<u32>,
}

#[derive(Default)]
pub struct History {
    /// The latest last.
    places: Vec<Place>,
}

impl History {
    pub fn arrive(&mut self, place: Place) {
        if let Some(last) = self.places.last().filter(|p| p.window == place.window) {
            if place.field.is_none() {
                return; // a button has the focus, or nothing new
            }
            if last.field.is_none() {
                self.places.pop();
            }
        }
        self.places.retain(|p| *p != place);
        self.places.push(place);
        if self.places.len() > KEPT {
            self.places.remove(0);
        }
    }

    /// Where to go from here, best first. In another window, its app knows which field had the focus.
    pub fn before(&self, now: Place) -> Vec<Place> {
        let other = |p: &Place| p.window != now.window || (p.field.is_some() && p.field != now.field);
        let places = self.places.iter().rev().copied().filter(other);
        places.map(|p| if p.window == now.window { p } else { Place { field: None, ..p } }).collect()
    }

    pub fn has_field(&self, field: u32) -> bool {
        self.places.iter().any(|p| p.field == Some(field))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(window: isize, field: u32) -> Place {
        Place { window, field: (field > 0).then_some(field) }
    }
    fn after(places: &[(isize, u32)]) -> History {
        let mut h = History::default();
        places.iter().for_each(|&(w, f)| h.arrive(at(w, f)));
        h
    }

    #[test]
    fn back_goes_to_the_other_window_and_again() {
        let mut h = after(&[(1, 0), (2, 0)]);
        assert_eq!(h.before(at(2, 0)), [at(1, 0)]);
        h.arrive(at(1, 0));
        assert_eq!(h.before(at(1, 0)), [at(2, 0)]);
    }

    #[test]
    fn back_goes_to_the_other_field_of_the_window() {
        let mut h = after(&[(1, 0), (1, 5), (1, 6)]);
        assert_eq!(h.before(at(1, 6)), [at(1, 5)]);
        h.arrive(at(1, 5));
        assert_eq!(h.before(at(1, 5)), [at(1, 6)]);
        // From a button, to the field that was used last.
        h.arrive(at(1, 0));
        assert_eq!(h.before(at(1, 0))[0], at(1, 5));
    }

    #[test]
    fn the_latest_of_windows_and_fields_wins() {
        // The field of another window is up to its app.
        assert_eq!(after(&[(1, 5), (1, 6), (2, 7)]).before(at(2, 7))[0], at(1, 0));
        // Away and back by other means: the window is newer than the field.
        assert_eq!(after(&[(1, 5), (1, 6), (2, 0), (1, 0), (1, 6)]).before(at(1, 6))[0], at(2, 0));
        assert_eq!(after(&[]).before(at(1, 0)), []);
    }

    #[test]
    fn it_does_not_grow_forever() {
        let h = after(&(1..200).map(|i| (i, 0)).collect::<Vec<_>>());
        assert_eq!(h.places.len(), KEPT);
        assert!(!h.has_field(5) && after(&[(1, 5)]).has_field(5));
    }
}
