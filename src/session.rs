//! One use of wJump, from the hotkey to the click: what is showing, and what a key or a scan result
//! leads to. Pure logic: it returns effects, and `app.rs` carries them out.

use crate::hints::{self, HintMode};
use crate::input::{Key, Press};
use crate::model::{Action, Element, Find, Found, MenuItem, Rect};
use crate::search::{self, Search};
use crate::scroll;

pub enum Mode {
    /// Waiting for a scan; keys typed meanwhile are kept.
    Scanning(Vec<Press>),
    /// Hints on clickable things, or on scroll areas to choose one.
    Hints { mode: HintMode, purpose: Find },
    Search(Search),
    /// Scrolling this area.
    Scroll(Rect),
}

#[derive(Debug, PartialEq)]
pub enum Effect {
    /// New hints: place their badges, then draw.
    PlaceHints,
    Redraw,
    /// Close everything.
    End,
    /// Close everything and show why.
    Fail(&'static str),
    Click(Action, (i32, i32)),
    /// A click that probably opens a menu, whose items get hints next.
    OpenMenu(Action, (i32, i32)),
    Drag((i32, i32), (i32, i32)),
    RunMenu(u32),
    /// Put the cursor into the scroll area and draw.
    StartScroll((i32, i32)),
    ScrollVertical(i32),
    ScrollHorizontal(i32),
    /// Hide the hints and scan again, this time for text.
    ReadText,
}

impl Effect {
    fn is_final(&self) -> bool {
        use Effect::*;
        matches!(self, End | Fail(_) | Click(..) | OpenMenu(..) | Drag(..) | RunMenu(_))
    }
}

pub struct Session {
    /// Number of the scan being waited for. Answers to earlier ones are dropped.
    pub scan: u32,
    /// The target window, used when an app doesn't say what can be scrolled.
    window: Rect,
    pub elements: Vec<Element>,
    pub menu: Vec<MenuItem>,
    pub mode: Mode,
}

impl Session {
    pub fn new(window: Rect) -> Self {
        Self { scan: 0, window, elements: vec![], menu: vec![], mode: Mode::Scanning(vec![]) }
    }

    pub fn wait_for(&mut self, scan: u32) {
        self.scan = scan;
        self.mode = Mode::Scanning(vec![]);
    }

    /// Takes a scan result, then replays the keys typed while waiting for it.
    pub fn scanned(
        &mut self,
        scan: u32,
        find: Find,
        found: Option<Found>,
        letters: &str,
        step: i32,
    ) -> Vec<Effect> {
        let Mode::Scanning(pending) = &mut self.mode else { return vec![] };
        if scan != self.scan {
            return vec![];
        }
        let pending = std::mem::take(pending);
        let mut effects = vec![self.show(find, found, letters)];
        for press in pending {
            if effects.last().is_some_and(Effect::is_final) {
                break;
            }
            effects.extend(self.key(press, step));
        }
        effects
    }

    fn show(&mut self, find: Find, found: Option<Found>, letters: &str) -> Effect {
        let found = match (found, find) {
            (Some(f), _) => f,
            // Not knowing the scroll areas is fine, the middle of the window usually works.
            (None, Find::ScrollAreas) => Found::default(),
            (None, Find::Text) => return Effect::Fail("Windows can't read text here"),
            (None, Find::Clickable | Find::Opened) => return Effect::Fail("This window can't be read"),
        };
        self.elements = found.elements;
        self.menu = found.menu;
        match find {
            Find::ScrollAreas if self.elements.len() <= 1 => self.start_scroll(0),
            Find::Text if self.elements.is_empty() => Effect::Fail("No text found here"),
            Find::Clickable if self.elements.is_empty() && self.menu.is_empty() => {
                Effect::Fail("Nothing to click here")
            }
            // Only a closed menu to offer: that needs search.
            Find::Clickable if self.elements.is_empty() => self.start_search(Action::Click),
            _ => {
                let mode = HintMode::new(self.elements.len(), letters);
                self.mode = Mode::Hints { mode, purpose: find };
                Effect::PlaceHints
            }
        }
    }

    fn start_search(&mut self, action: Action) -> Effect {
        let names = self.elements.iter().map(|e| e.name.clone());
        let paths = self.menu.iter().map(|m| m.path.clone());
        self.mode = Mode::Search(Search::new(names.chain(paths), action));
        Effect::Redraw
    }

    fn start_scroll(&mut self, area: usize) -> Effect {
        let rect = self.elements.get(area).map_or(self.window, |e| e.rect);
        self.mode = Mode::Scroll(rect);
        Effect::StartScroll(rect.center())
    }

    /// None if the key means nothing here.
    pub fn key(&mut self, press: Press, step: i32) -> Option<Effect> {
        match &mut self.mode {
            Mode::Scanning(_) if press.key == Key::Escape => Some(Effect::End),
            Mode::Scanning(pending) => {
                pending.push(press);
                None
            }
            Mode::Hints { mode, purpose: Find::ScrollAreas } => match press.key {
                Key::Letter(_) | Key::Backspace | Key::Escape => match mode.key(press) {
                    hints::Outcome::Run { index, .. } => Some(self.start_scroll(index)),
                    hints::Outcome::Redraw => Some(Effect::Redraw),
                    hints::Outcome::Cancel => Some(Effect::End),
                    _ => None,
                },
                _ => None, // choosing an area is all there is to do
            },
            Mode::Hints { mode, .. } => match mode.key(press) {
                hints::Outcome::Ignore => None,
                hints::Outcome::Redraw => Some(Effect::Redraw),
                hints::Outcome::Cancel => Some(Effect::End),
                hints::Outcome::Run { index, action } => self.run(index, action),
                hints::Outcome::Drag { from, to } => {
                    let at = |i: usize| self.elements[i].rect.center();
                    Some(Effect::Drag(at(from), at(to)))
                }
                hints::Outcome::Search => {
                    let action = match mode.action() {
                        Action::Drag => Action::Click,
                        a => a,
                    };
                    Some(self.start_search(action))
                }
                hints::Outcome::ReadText => Some(Effect::ReadText),
            },
            Mode::Search(search) => match search.key(press) {
                search::Outcome::Ignore => None,
                search::Outcome::Redraw => Some(Effect::Redraw),
                search::Outcome::Cancel => Some(Effect::End),
                search::Outcome::Run { index, action } => self.run(index, action),
            },
            Mode::Scroll(_) => match scroll::key(press, step) {
                scroll::Outcome::Ignore => None,
                scroll::Outcome::Cancel => Some(Effect::End),
                scroll::Outcome::Vertical(n) => Some(Effect::ScrollVertical(n)),
                scroll::Outcome::Horizontal(n) => Some(Effect::ScrollHorizontal(n)),
            },
        }
    }

    /// The items are the elements on the screen, followed by the entries of closed menus.
    fn run(&self, index: usize, action: Action) -> Option<Effect> {
        if let Some(e) = self.elements.get(index) {
            let menu = action == Action::RightClick || (action == Action::Click && e.opens_menu);
            let effect = if menu { Effect::OpenMenu } else { Effect::Click };
            return Some(effect(action, e.rect.center()));
        }
        self.menu.get(index - self.elements.len()).map(|m| Effect::RunMenu(m.command))
    }

    /// The name shown for an item in the search results.
    pub fn item_name(&self, index: usize) -> &str {
        match self.elements.get(index) {
            Some(e) => &e.name,
            None => self.menu.get(index - self.elements.len()).map_or("", |m| &m.path),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::input::Mods;
    use Effect::*;

    const LETTERS: &str = "ASDF";
    const STEP: i32 = 3;

    /// 20x20 elements in a row: element i has its centre at (100 * i + 10, 10).
    fn found(names: &[&str], menu: &[(&str, u32)]) -> Found {
        let element = |(i, n): (usize, &&str)| Element {
            rect: Rect::new(100 * i as i32, 0, 100 * i as i32 + 20, 20),
            name: n.to_string(),
            kind: 0,
            invokable: true,
            opens_menu: n.ends_with("..."),
        };
        Found {
            elements: names.iter().enumerate().map(element).collect(),
            menu: menu.iter().map(|&(p, command)| MenuItem { path: p.into(), command }).collect(),
        }
    }

    fn press(c: char) -> Press {
        let (key, text) = match c {
            '\t' => (Key::Tab, None),
            '\n' => (Key::Enter, None),
            '\x1b' => (Key::Escape, None),
            '\x08' => (Key::Backspace, None),
            ' ' => (Key::Space, Some(' ')),
            '/' => (Key::Slash, Some('/')),
            c => (Key::Letter(c.to_ascii_uppercase()), Some(c)),
        };
        Press { key, text, mods: Mods { ctrl: false, shift: c.is_ascii_uppercase() }, repeat: false }
    }

    fn keys(s: &mut Session, text: &str) -> Vec<Effect> {
        text.chars().filter_map(|c| s.key(press(c), STEP)).collect()
    }

    fn waiting() -> Session {
        let mut s = Session::new(Rect::new(0, 0, 1000, 600));
        s.wait_for(1);
        s
    }

    fn showing(find: Find, f: Found) -> (Session, Vec<Effect>) {
        let mut s = waiting();
        let effects = s.scanned(1, find, Some(f), LETTERS, STEP);
        (s, effects)
    }

    fn clickable(names: &[&str], menu: &[(&str, u32)]) -> Session {
        let (s, effects) = showing(Find::Clickable, found(names, menu));
        assert_eq!(effects, [PlaceHints]);
        s
    }

    #[test]
    fn a_hint_clicks_its_element() {
        assert_eq!(keys(&mut clickable(&["One", "Two"], &[]), "s"), [Click(Action::Click, (110, 10))]);
        assert_eq!(keys(&mut clickable(&["One", "Two"], &[]), "S"), [OpenMenu(Action::RightClick, (110, 10))]);
        let tab = keys(&mut clickable(&["One", "Two"], &[]), "\ta");
        assert_eq!(tab, [Redraw, Click(Action::DoubleClick, (10, 10))]);
    }

    #[test]
    fn a_menu_button_opens_a_menu_only_when_clicked() {
        let more = || clickable(&["One", "More..."], &[]);
        assert_eq!(keys(&mut more(), "s"), [OpenMenu(Action::Click, (110, 10))]);
        assert_eq!(keys(&mut more(), "/more\n").last(), Some(&OpenMenu(Action::Click, (110, 10))));
        assert_eq!(keys(&mut more(), "\ts"), [Redraw, Click(Action::DoubleClick, (110, 10))]);
    }

    #[test]
    fn hints_on_an_opened_menu_work_like_the_first_ones() {
        let (mut s, effects) = showing(Find::Opened, found(&["Rename", "More..."], &[]));
        assert_eq!(effects, [PlaceHints]);
        assert_eq!(keys(&mut s, "s"), [OpenMenu(Action::Click, (110, 10))]);
    }

    #[test]
    fn drag_goes_from_the_first_hint_to_the_second() {
        let mut s = clickable(&["One", "Two", "Three"], &[]);
        assert_eq!(keys(&mut s, "\t\t\tad"), [Redraw, Redraw, Redraw, Redraw, Drag((10, 10), (210, 10))]);
    }

    #[test]
    fn search_clicks_the_match_or_runs_a_closed_menu() {
        let menu = [("File > Save", 7), ("File > Close", 8)];
        let mut s = clickable(&["Alpha", "Beta"], &menu);
        assert_eq!(keys(&mut s, "/bet\n").last(), Some(&Click(Action::Click, (110, 10))));
        let mut s = clickable(&["Alpha", "Beta"], &menu);
        assert_eq!(keys(&mut s, "/clo\n").last(), Some(&RunMenu(8)));
        assert_eq!((s.item_name(1), s.item_name(3)), ("Beta", "File > Close"));
    }

    #[test]
    fn search_started_while_dragging_clicks() {
        let mut s = clickable(&["Alpha", "Beta"], &[]);
        assert_eq!(keys(&mut s, "\t\t\t/alp\n").last(), Some(&Click(Action::Click, (10, 10))));
    }

    #[test]
    fn a_window_with_only_a_closed_menu_opens_search() {
        let (mut s, effects) = showing(Find::Clickable, found(&[], &[("File > Save", 7)]));
        assert_eq!(effects, [Redraw]);
        assert_eq!(keys(&mut s, "save\n").last(), Some(&RunMenu(7)));
    }

    #[test]
    fn keys_typed_during_the_scan_are_replayed_until_the_click() {
        let mut s = waiting();
        assert!(keys(&mut s, "sa").is_empty());
        let effects = s.scanned(1, Find::Clickable, Some(found(&["One", "Two"], &[])), LETTERS, STEP);
        assert_eq!(effects, [PlaceHints, Click(Action::Click, (110, 10))], "the second key must not act");
    }

    #[test]
    fn late_results_are_dropped() {
        let mut s = waiting();
        s.wait_for(2);
        assert!(s.scanned(1, Find::Clickable, Some(found(&["Old"], &[])), LETTERS, STEP).is_empty());
        assert!(matches!(s.mode, Mode::Scanning(_)) && s.elements.is_empty());
        assert_eq!(s.scanned(2, Find::Clickable, Some(found(&["New"], &[])), LETTERS, STEP), [PlaceHints]);
        assert!(s.scanned(2, Find::Clickable, Some(found(&["Twice"], &[])), LETTERS, STEP).is_empty());
        assert_eq!(s.elements[0].name, "New");
    }

    #[test]
    fn escape_ends_every_mode() {
        assert_eq!(keys(&mut waiting(), "\x1b"), [End]);
        assert_eq!(keys(&mut clickable(&["One"], &[]), "\x1b"), [End]);
        assert_eq!(keys(&mut clickable(&["One"], &[]), "/o\x1b").last(), Some(&End));
        let (mut s, _) = showing(Find::ScrollAreas, found(&["List"], &[]));
        assert_eq!(keys(&mut s, "\x1b"), [End]);
    }

    #[test]
    fn one_scroll_area_is_scrolled_at_once() {
        let (mut s, effects) = showing(Find::ScrollAreas, found(&["List"], &[]));
        assert_eq!(effects, [StartScroll((10, 10))]);
        assert_eq!(keys(&mut s, "jkL"), [ScrollVertical(3), ScrollVertical(-3), ScrollHorizontal(3)]);
    }

    #[test]
    fn several_scroll_areas_are_chosen_with_a_hint_and_nothing_else() {
        let (mut s, effects) = showing(Find::ScrollAreas, found(&["List", "Page"], &[]));
        assert_eq!(effects, [PlaceHints]);
        assert!(keys(&mut s, "\t\t\t/ ").is_empty(), "no drag, search or text here");
        assert_eq!(keys(&mut s, "sj"), [StartScroll((110, 10)), ScrollVertical(3)]);
    }

    #[test]
    fn unknown_scroll_areas_fall_back_to_the_middle_of_the_window() {
        let mut s = waiting();
        assert_eq!(s.scanned(1, Find::ScrollAreas, None, LETTERS, STEP), [StartScroll((500, 300))]);
    }

    #[test]
    fn space_reads_text_and_hints_it() {
        let mut s = clickable(&["One"], &[]);
        assert_eq!(keys(&mut s, " "), [ReadText]);
        s.wait_for(2);
        assert_eq!(s.scanned(2, Find::Text, Some(found(&["Painted", "Words"], &[])), LETTERS, STEP), [PlaceHints]);
        assert_eq!(keys(&mut s, "s"), [Click(Action::Click, (110, 10))]);
    }

    #[test]
    fn failures_say_why_and_ignore_waiting_keys() {
        for (find, result) in
            [(Find::Clickable, None), (Find::Clickable, Some(Found::default())), (Find::Text, None), (Find::Text, Some(Found::default()))]
        {
            let mut s = waiting();
            keys(&mut s, "as");
            assert!(matches!(s.scanned(1, find, result, LETTERS, STEP)[..], [Fail(_)]));
        }
    }
}
