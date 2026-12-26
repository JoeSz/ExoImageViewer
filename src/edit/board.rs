// The drawing while it is being made (round 3, task 28): what the mouse and the keys do with the elements until OK.
// Without any window code, so all of it is tested here. Places are image pixels.

use super::bubble::usual_place;
use super::drawing::{regular, straight, Item, Point, Tool, ToolStyle, TURNING_HANDLE};

/// What the pressed mouse button is doing.
#[derive(Debug, Clone, PartialEq)]
enum Action {
    Nothing,
    /// A new element; `under`: the element that was there before (a click without moving selects it).
    New {
        under: Option<usize>,
    },
    Move {
        start: Point,
        original: Item,
    },
    Pull {
        handle: usize,
        original: Item,
    },
    Turn {
        start: Point,
        original: Item,
    },
}

/// What a running change of the selected element is about: typing a word or pulling a slider is one step back.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Change {
    Text,
    Color,
    Size,
    Shadow,
    Opacity,
    Head,
    Fill,
    Angle,
}

/// What is under the mouse (for its cursor).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Under {
    Nothing,
    Element,
    Handle,
    /// The handle to turn it.
    Turning,
}

/// What undo and redo go back to.
struct Step {
    items: Vec<Item>,
    /// Not a change of the drawing but of the image below it (an effect that was applied meanwhile).
    of_image: bool,
}

pub struct Board {
    items: Vec<Item>,
    selected: Option<usize>,
    /// None: only selecting and moving.
    tool: Option<Tool>,
    undo: Vec<Step>,
    redo: Vec<Step>,
    /// The elements before the mouse button went down.
    before: Vec<Item>,
    action: Action,
    last_change: Option<(usize, Change)>,
}

impl Board {
    pub fn new(tool: Option<Tool>) -> Board {
        Board {
            items: Vec::new(),
            selected: None,
            tool,
            undo: Vec::new(),
            redo: Vec::new(),
            before: Vec::new(),
            action: Action::Nothing,
            last_change: None,
        }
    }

    pub fn items(&self) -> &[Item] {
        &self.items
    }

    pub fn tool(&self) -> Option<Tool> {
        self.tool
    }

    pub fn selected(&self) -> Option<&Item> {
        self.items.get(self.selected?)
    }

    pub fn selected_index(&self) -> Option<usize> {
        self.selected.filter(|index| *index < self.items.len())
    }

    pub fn has_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn has_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    /// Nothing that would be seen on the image.
    pub fn is_empty(&self) -> bool {
        !self.items.iter().any(is_visible)
    }

    /// The finished drawing.
    pub fn finish(self) -> Vec<Item> {
        self.items.into_iter().filter(is_visible).collect()
    }

    pub fn choose_tool(&mut self, tool: Option<Tool>) {
        self.deselect();
        self.tool = tool;
    }

    pub fn deselect(&mut self) {
        self.selected = None;
        self.last_change = None;
        self.items.retain(is_visible);
    }

    fn remember(&mut self, before: Vec<Item>) {
        if before != self.items {
            self.undo.push(Step { items: before, of_image: false });
            self.redo.clear();
        }
    }

    /// The image below the drawing got a step: undo comes to it in its turn.
    pub fn image_step(&mut self) {
        self.undo.push(Step { items: self.items.clone(), of_image: true });
        self.redo.clear();
        self.last_change = None;
    }

    /// The next undo (or redo) is one of the image.
    pub fn is_image_next(&self, back: bool) -> bool {
        let now = seen(&self.items);
        let steps = if back { &self.undo } else { &self.redo };
        steps
            .iter()
            .rev()
            .find(|step| step.of_image || seen(&step.items) != now)
            .is_some_and(|step| step.of_image)
    }

    fn topmost(&self, p: Point, slack: f64) -> Option<usize> {
        self.items.iter().rposition(|item| item.is_hit(p, slack))
    }

    fn handle_at(&self, p: Point, slack: f64) -> Option<usize> {
        let near = |h: &Point| (h.0 - p.0).abs() <= slack && (h.1 - p.1).abs() <= slack;
        self.selected()?.handles().iter().position(near)
    }

    /// On the handle to turn the selected element.
    fn is_on_turning(&self, p: Point, slack: f64) -> bool {
        // (`slack` is 6 logical pixels.)
        let handle = self.selected().and_then(|item| item.turning_handle(TURNING_HANDLE / 6.0 * slack));
        handle.is_some_and(|(h, _)| (h.0 - p.0).hypot(h.1 - p.1) <= slack * 1.3)
    }

    pub fn under(&self, p: Point, slack: f64) -> Under {
        if self.handle_at(p, slack).is_some() {
            return Under::Handle;
        }
        if self.is_on_turning(p, slack) {
            return Under::Turning;
        }
        let hit = self.topmost(p, slack);
        let movable = match self.tool {
            None => hit.is_some(),
            Some(tool @ (Tool::Text | Tool::Number | Tool::Bubble)) => {
                hit.is_some_and(|i| self.items[i].tool == tool)
            }
            Some(tool) => !tool.is_freehand() && hit.is_some() && hit == self.selected,
        };
        if movable {
            Under::Element
        } else {
            Under::Nothing
        }
    }

    /// Left button down. `slack`: how far beside an element still counts (image pixels); `style`: for a new element,
    /// its size already in image pixels.
    pub fn press(&mut self, p: Point, slack: f64, style: ToolStyle) {
        if let (Some(handle), Some(item)) = (self.handle_at(p, slack), self.selected()) {
            self.action = Action::Pull { handle, original: item.clone() };
            self.before = self.items.clone();
            return;
        }
        if let (true, Some(item)) = (self.is_on_turning(p, slack), self.selected()) {
            self.action = Action::Turn { start: p, original: item.clone() };
            self.before = self.items.clone();
            return;
        }
        // An empty text goes away as soon as something else is done.
        if !self.selected().is_some_and(is_visible) {
            self.deselect();
        }
        self.last_change = None;
        self.before = self.items.clone();

        let hit = self.topmost(p, slack);
        let grabbed = match self.tool {
            None => {
                self.selected = hit;
                if hit.is_none() {
                    self.action = Action::Nothing;
                    return;
                }
                hit
            }
            Some(tool @ (Tool::Text | Tool::Number | Tool::Bubble)) => {
                hit.filter(|i| self.items[*i].tool == tool)
            }
            Some(tool) if tool.is_freehand() => None,
            Some(_) => hit.filter(|i| Some(*i) == self.selected),
        };
        if let Some(index) = grabbed {
            self.selected = Some(index);
            self.action = Action::Move { start: p, original: self.items[index].clone() };
            return;
        }
        let Some(tool) = self.tool else { return };
        let points = match tool {
            Tool::Text => vec![(p.0, p.1 - f64::from(style.size) / 2.0)],
            // (Its area is looked for in the image, then it comes by `insert`.)
            Tool::Fill => {
                self.action = Action::Nothing;
                return;
            }
            Tool::Number => vec![p],
            tool if tool.is_freehand() => vec![p],
            _ => vec![p, p],
        };
        let item = Item::new(tool, points, &style);
        self.items.push(item.clone());
        self.selected = Some(self.items.len() - 1);
        self.action = match tool {
            // Placed at once; it can still be moved before the button is let go.
            Tool::Text | Tool::Number => Action::Move { start: p, original: item },
            _ => Action::New { under: hit },
        };
    }

    /// The mouse moved with the button down; `step`: freehand points closer than this are left out. True: something
    /// changed.
    pub fn drag(&mut self, p: Point, shift: bool, step: f64) -> bool {
        let Some(index) = self.selected else { return false };
        let Some(item) = self.items.get_mut(index) else { return false };
        match &self.action {
            Action::Nothing => return false,
            Action::Move { start, original } => *item = original.moved(p.0 - start.0, p.1 - start.1),
            Action::Pull { handle, original } => *item = original.pulled(*handle, p, shift),
            Action::Turn { start, original } => *item = original.turned_by_hand(*start, p, shift),
            Action::New { .. } => {
                let first = item.points[0];
                match item.tool {
                    tool if tool.is_freehand() && shift => item.points = vec![first, straight(first, p)],
                    tool if tool.is_freehand() => {
                        let last = item.points.last().copied().unwrap_or(first);
                        if (p.0 - last.0).hypot(p.1 - last.1) < step {
                            return false;
                        }
                        item.points.push(p);
                    }
                    Tool::Bubble => item.points[1] = p,
                    Tool::Arrow | Tool::Line => item.points[1] = if shift { straight(first, p) } else { p },
                    _ => item.points[1] = if shift { regular(first, p) } else { p },
                }
            }
        }
        true
    }

    /// The button was let go. `smallest`: a new element below this size was only a click (image pixels).
    pub fn release(&mut self, smallest: f64) {
        let action = std::mem::replace(&mut self.action, Action::Nothing);
        self.last_change = None;
        if let (Action::New { .. }, Some(item)) = (&action, self.selected.and_then(|i| self.items.get_mut(i)))
        {
            // A click: its box still needs a place.
            if let (Tool::Bubble, [tip, middle]) = (item.tool, &mut item.points[..]) {
                if (middle.0 - tip.0).hypot(middle.1 - tip.1) < smallest {
                    *middle = usual_place(*tip, item.size);
                }
            }
        }
        if let (Action::New { under }, Some(item)) = (&action, self.selected()) {
            let (l, t, r, b) = item.bounds();
            let tool = item.tool;
            // (A click with the pen or the eraser is a dot.)
            if (r - l).max(b - t) < smallest && !matches!(tool, Tool::Pen | Tool::Eraser | Tool::Bubble) {
                self.items.pop();
                self.selected = *under;
            } else if tool.is_freehand() {
                // The next stroke follows at once: no frame in the way.
                self.selected = None;
            }
        }
        let before = std::mem::take(&mut self.before);
        if action != Action::Nothing {
            self.remember(before);
        }
    }

    /// Changes the element `index` as part of the last step (a filled area after its tolerance).
    pub fn follow_up(&mut self, index: usize, f: impl FnOnce(&mut Item)) {
        if let Some(item) = self.items.get_mut(index) {
            f(item);
        }
    }

    /// Changes the selected element (colour, size, text ...).
    pub fn change(&mut self, what: Change, f: impl FnOnce(&mut Item)) {
        let Some(index) = self.selected else { return };
        let before = self.items.clone();
        let Some(item) = self.items.get_mut(index) else { return };
        f(item);
        item.keep_start(&before[index]);
        if before == self.items {
            return;
        }
        if self.last_change != Some((index, what)) {
            self.remember(before);
        }
        self.last_change = Some((index, what));
    }

    /// Adds a finished element (a picture, a filled area); it is selected.
    pub fn insert(&mut self, item: Item) {
        self.deselect();
        let before = self.items.clone();
        self.items.push(item);
        self.selected = Some(self.items.len() - 1);
        self.remember(before);
    }

    pub fn delete_selected(&mut self) {
        if let Some(index) = self.selected.filter(|i| *i < self.items.len()) {
            let before = self.items.clone();
            self.items.remove(index);
            self.remember(before);
        }
        self.deselect();
    }

    pub fn undo(&mut self) {
        Self::step(&mut self.items, &mut self.undo, &mut self.redo);
        self.deselect();
    }

    pub fn redo(&mut self) {
        Self::step(&mut self.items, &mut self.redo, &mut self.undo);
        self.deselect();
    }

    /// One visible step (an empty text that came and went is none).
    fn step(items: &mut Vec<Item>, from: &mut Vec<Step>, to: &mut Vec<Step>) {
        let now = seen(items);
        while let Some(Step { items: other, of_image }) = from.pop() {
            let other = seen(&other);
            if of_image || other != now {
                if !of_image {
                    *items = other;
                }
                to.push(Step { items: now, of_image });
                return;
            }
        }
    }
}

fn seen(items: &[Item]) -> Vec<Item> {
    items.iter().filter(|item| is_visible(item)).cloned().collect()
}

fn is_visible(item: &Item) -> bool {
    !item.tool.has_text() || !item.text.trim().is_empty()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn board(tool: Option<Tool>) -> Board {
        Board::new(tool)
    }

    fn style() -> ToolStyle {
        ToolStyle { color: [1, 2, 3], size: 4.0, shadow: true, opacity: 100, head: 100, fill: false }
    }

    fn drag(b: &mut Board, from: Point, to: Point) {
        b.press(from, 3.0, style());
        b.drag(to, false, 1.0);
        b.release(3.0);
    }

    #[test]
    fn a_picture_is_an_element() {
        let picture = crate::edit::Picture::new(image::RgbaImage::new(40, 20));
        let mut b = board(None);
        let item = Item {
            tool: Tool::Picture,
            points: vec![(10.0, 10.0), (50.0, 30.0)],
            text: String::new(),
            color: [0; 3],
            size: 8.0,
            shadow: false,
            opacity: 100,
            head: 100,
            fill: false,
            picture,
            angle: 0.0,
        };
        b.insert(item);
        // Moved, then pulled at its lower right corner: the proportions stay; with Shift they do not.
        drag(&mut b, (30.0, 20.0), (40.0, 25.0));
        assert_eq!(b.selected().unwrap().bounds(), (20.0, 15.0, 60.0, 35.0));
        drag(&mut b, (60.0, 35.0), (100.0, 36.0));
        assert_eq!(b.selected().unwrap().bounds(), (20.0, 15.0, 100.0, 55.0));
        b.press((100.0, 55.0), 3.0, style());
        b.drag((60.0, -500.0), true, 1.0);
        b.release(3.0);
        assert_eq!(b.selected().unwrap().bounds(), (20.0, 15.0, 60.0, 19.0));
        (0..3).for_each(|_| b.undo());
        assert_eq!(b.items()[0].bounds(), (10.0, 10.0, 50.0, 30.0));
        b.undo();
        assert!(b.is_empty());
        b.redo();
        assert_eq!(b.finish().len(), 1);
    }

    #[test]
    fn a_bubble_is_pulled_away_from_its_place() {
        let mut b = board(Some(Tool::Bubble));
        drag(&mut b, (100.0, 200.0), (300.0, 100.0));
        assert_eq!(b.selected().unwrap().points, [(100.0, 200.0), (300.0, 100.0)]);
        b.change(Change::Text, |item| item.text = "Hello".into());
        // Pulled at its box: the tip stays.
        drag(&mut b, (300.0, 100.0), (320.0, 90.0));
        assert_eq!(b.items()[0].points, [(100.0, 200.0), (320.0, 90.0)]);
        // Only a click: the box gets a place beside it. Without a text it goes away again.
        b.press((100.0, 400.0), 3.0, style());
        b.release(3.0);
        assert_eq!(b.selected().unwrap().points, [(100.0, 400.0), (108.0, 389.6)]);
        b.deselect();
        assert_eq!(b.finish().len(), 1);
    }

    #[test]
    fn steps_of_the_image_come_in_their_turn() {
        let mut b = board(Some(Tool::Rect));
        drag(&mut b, (10.0, 10.0), (50.0, 60.0));
        b.image_step();
        drag(&mut b, (70.0, 10.0), (90.0, 60.0));
        assert!(!b.is_image_next(true));
        b.undo();
        assert!(b.is_image_next(true) && !b.is_image_next(false));
        b.undo();
        assert_eq!((b.items().len(), b.is_image_next(true), b.is_image_next(false)), (1, false, true));
        b.redo();
        b.redo();
        assert_eq!(b.items().len(), 2);
        // A new element cuts the way forward, also for the image's step.
        b.undo();
        b.undo();
        drag(&mut b, (70.0, 10.0), (90.0, 60.0));
        assert!(!b.has_redo() && !b.is_image_next(false));
    }

    #[test]
    fn turning_is_one_step() {
        let mut b = board(Some(Tool::Rect));
        drag(&mut b, (10.0, 40.0), (50.0, 60.0));
        // The handle stands over the middle: 24 logical pixels, here 12 image pixels.
        assert_eq!(b.under((30.0, 28.0), 3.0), Under::Turning);
        b.press((30.0, 28.0), 3.0, style());
        for to in [(40.0, 28.0), (60.0, 40.0), (52.0, 50.0)] {
            assert!(b.drag(to, false, 1.0));
        }
        b.release(3.0);
        assert_eq!(b.items().len(), 1);
        assert!((b.selected().unwrap().angle - 90.0).abs() < 1e-9);
        // The handle went along, and typing an angle is a step of its own.
        assert_eq!(b.under((52.0, 50.0), 3.0), Under::Turning);
        for angle in [4.0, 45.0] {
            b.change(Change::Angle, |item| *item = item.turned(angle));
        }
        assert_eq!((b.selected().unwrap().angle, b.undo.len()), (45.0, 3));
        b.undo();
        b.undo();
        assert_eq!(b.items()[0].angle, 0.0);
    }

    #[test]
    fn draw_select_move_delete() {
        let mut b = board(Some(Tool::Rect));
        drag(&mut b, (10.0, 10.0), (50.0, 40.0));
        assert_eq!(b.items().len(), 1);
        assert_eq!(b.selected().unwrap().bounds(), (10.0, 10.0, 50.0, 40.0));
        // On the line of the selected one: it moves.
        drag(&mut b, (30.0, 10.0), (35.0, 20.0));
        assert_eq!(b.items().len(), 1);
        assert_eq!(b.items()[0].bounds(), (15.0, 20.0, 55.0, 50.0));
        // Its corner.
        drag(&mut b, (55.0, 50.0), (75.0, 80.0));
        assert_eq!(b.items()[0].bounds(), (15.0, 20.0, 75.0, 80.0));
        // Inside: a new one.
        drag(&mut b, (30.0, 40.0), (40.0, 50.0));
        assert_eq!(b.items().len(), 2);
        b.delete_selected();
        assert_eq!(b.items().len(), 1);
        assert!(b.selected().is_none());
        // Back, step by step.
        b.undo();
        assert_eq!(b.items().len(), 2);
        b.undo();
        b.undo();
        assert_eq!(b.items()[0].bounds(), (15.0, 20.0, 55.0, 50.0));
        b.undo();
        b.undo();
        assert!(b.is_empty() && !b.has_undo());
        b.redo();
        assert_eq!(b.items().len(), 1);
    }

    #[test]
    fn click_selects_and_draws_nothing() {
        let mut b = board(Some(Tool::Line));
        drag(&mut b, (0.0, 0.0), (100.0, 0.0));
        drag(&mut b, (0.0, 50.0), (100.0, 50.0));
        drag(&mut b, (50.0, 0.0), (50.5, 0.0));
        assert_eq!(b.items().len(), 2);
        assert_eq!(b.selected(), Some(&b.items()[0]));
        drag(&mut b, (50.0, 25.0), (50.5, 25.0));
        assert!(b.selected().is_none());
        assert_eq!(b.undo.len(), 2, "clicks are no steps");
    }

    #[test]
    fn select_tool_moves_but_never_draws() {
        let mut b = board(Some(Tool::Redact));
        drag(&mut b, (0.0, 0.0), (20.0, 20.0));
        b.choose_tool(None);
        assert_eq!(b.under((10.0, 10.0), 2.0), Under::Element);
        drag(&mut b, (10.0, 10.0), (15.0, 10.0));
        assert_eq!(b.items()[0].bounds(), (5.0, 0.0, 25.0, 20.0));
        assert_eq!(b.under((25.0, 20.0), 2.0), Under::Handle);
        drag(&mut b, (70.0, 70.0), (90.0, 90.0));
        assert_eq!(b.items().len(), 1);
        assert!(b.selected().is_none());
    }

    #[test]
    fn numbers_are_placed_by_click() {
        let mut b = board(Some(Tool::Number));
        for x in [10.0, 60.0, 110.0] {
            drag(&mut b, (x, 10.0), (x, 10.0));
        }
        assert_eq!(b.items().len(), 3);
        // On an existing one: moved, not another one on top.
        drag(&mut b, (60.0, 10.0), (60.0, 40.0));
        assert_eq!((b.items().len(), b.items()[1].points[0]), (3, (60.0, 40.0)));
    }

    #[test]
    fn text_is_one_step_and_empty_text_disappears() {
        let mut b = board(Some(Tool::Text));
        drag(&mut b, (10.0, 10.0), (10.0, 10.0));
        assert!(b.is_empty() && b.selected().is_some());
        for text in ["a", "ab", "abc"] {
            b.change(Change::Text, |item| item.text = text.into());
        }
        assert!(!b.is_empty());
        // Another click far away: the first stays, a new empty one is there.
        drag(&mut b, (400.0, 400.0), (400.0, 400.0));
        assert_eq!(b.items().len(), 2);
        b.deselect();
        assert_eq!(b.items().len(), 1);
        b.undo();
        assert!(b.is_empty(), "typing was one step");
        b.redo();
        assert_eq!(b.items()[0].text, "abc");
        assert_eq!(b.finish().len(), 1);
    }

    #[test]
    fn freehand_strokes_follow_each_other() {
        let mut b = board(Some(Tool::Pen));
        for y in [10.0, 10.5] {
            b.press((0.0, y), 3.0, style());
            for x in 1..20 {
                b.drag((f64::from(x), y), false, 2.0);
            }
            b.release(3.0);
            assert!(b.selected().is_none());
        }
        assert_eq!(b.items().len(), 2);
        assert_eq!(b.items()[0].points.len(), 10, "points too close are left out");
        // A dot with the pen, nothing with the highlighter.
        drag(&mut b, (50.0, 50.0), (50.0, 50.0));
        b.choose_tool(Some(Tool::Marker));
        drag(&mut b, (80.0, 50.0), (80.0, 50.0));
        assert_eq!(b.items().len(), 3);
        b.press((0.0, 90.0), 3.0, style());
        b.drag((30.0, 95.0), true, 1.0);
        b.release(3.0);
        assert!((b.items()[3].points[1].1 - 90.0).abs() < 1e-6, "straight with Shift");
        assert!(!b.items()[3].shadow);
    }

    #[test]
    fn slider_is_one_step() {
        let mut b = board(Some(Tool::Arrow));
        drag(&mut b, (0.0, 0.0), (50.0, 0.0));
        for size in 5..20 {
            b.change(Change::Size, |item| item.size = size as f32);
        }
        b.change(Change::Color, |item| item.color = [9; 3]);
        assert_eq!(b.undo.len(), 3);
        b.undo();
        b.undo();
        assert_eq!((b.items()[0].size, b.items()[0].color), (4.0, [1, 2, 3]));
    }

    #[test]
    fn a_filled_area_is_one_step_and_stays_in_its_place() {
        let mut b = board(Some(Tool::Fill));
        b.press((5.0, 5.0), 1.0, style());
        assert!(b.items().is_empty());
        b.insert(Item::new(Tool::Fill, vec![(0.0, 0.0), (9.0, 9.0)], &style()));
        b.release(1.0);
        b.change(Change::Size, |item| item.size = 30.0);
        b.follow_up(0, |item| item.points[1] = (20.0, 9.0));
        b.drag((8.0, 8.0), false, 1.0);
        assert_eq!(b.items()[0].points, [(0.0, 0.0), (20.0, 9.0)]);
        assert!(b.items()[0].handles().is_empty());
        b.undo();
        assert_eq!((b.items()[0].size, b.items()[0].points[1]), (4.0, (9.0, 9.0)));
        b.undo();
        assert!(b.is_empty() && !b.has_undo());
    }

    #[test]
    fn a_click_with_the_eraser_is_a_dot() {
        let mut b = board(Some(Tool::Eraser));
        b.press((5.0, 5.0), 1.0, style());
        b.release(4.0);
        assert_eq!(b.items().len(), 1);
        assert!(b.selected().is_none());
    }
}
