//! The Rich editor on screen: the note with its formatting, edited in place.
//!
//! The page is a contenteditable element that shows the note as `rustynotes-rich`
//! has it. What the user does is done to the note, and then the page is made
//! to show that. Only typing goes the other way: the browser puts the text in
//! the page and the note follows, so that spell checking, accents, dictation
//! and input methods work as everywhere else.

mod colours;
mod draw;
mod drawings;
mod input;
mod keys;
mod mouse;
mod options;
mod places;
mod popup;
mod table_menu;

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use leptos::prelude::{Effect, GetUntracked, Memo, Track, Update, With};
use rustynotes_common::TaskChange;
use rustynotes_rich::html::Look;
use rustynotes_rich::outline::Heading;
use rustynotes_rich::{Action, Kind, Node, Pos, Rich, Selection, Slice};
use wasm_bindgen::JsCast;
use web_sys::HtmlElement;

use super::dom::{document, element, now, Listener};
use super::note_view::NoteView;
use super::FOCUS_MARGIN;
use crate::components::place;
use crate::format::Answer;
use crate::shortcuts::Press;
use crate::state::{AppState, Place};
use colours::{code_of, Code, Colours};
use draw::Draw;
use drawings::Drawings;

/// Space kept between the cursor and the edge when scrolling to it.
const SCROLL_MARGIN: f64 = 24.0;

pub struct RichView {
    view: Rc<View>,
    _listeners: Vec<Listener>,
}

struct View {
    root: HtmlElement,
    /// Scrolls.
    parent: HtmlElement,
    state: RefCell<State>,
    on_change: Box<dyn Fn(String)>,
    mac: bool,
    app: AppState,
    /// For diagrams.
    colors: Memo<HashMap<String, String>>,
}

struct State {
    rich: Rich,
    /// The tree that the page shows.
    drawn: Node,
    /// The elements of its leaves.
    leaves: Vec<HtmlElement>,
    colours: Colours,
    drawings: Drawings,
    popup: Option<popup::Popup>,
    table_menu: table_menu::TableMenu,
    /// The mouse is being pressed in the page. Nothing may move then.
    pressing: bool,
    /// The leaf that an input method is writing in.
    composing: Option<HtmlElement>,
    /// What was last copied, and its plain text.
    copied: Option<(String, Slice)>,
    /// Something in this editor is being dragged.
    dragging: bool,
    /// The line that is selected.
    rule: Option<HtmlElement>,
}

impl NoteView for RichView {
    fn open(app: AppState, parent: &HtmlElement, note: &str, on_change: impl Fn(String) + 'static) -> Self {
        let root: HtmlElement = element("div", "rich-text");
        for (name, value) in [
            ("contenteditable", "true"),
            ("role", "textbox"),
            ("aria-label", "Note"),
            ("aria-multiline", "true"),
            ("spellcheck", "true"),
        ] {
            let _ = root.set_attribute(name, value);
        }
        let _ = parent.append_child(&root);
        let mac = web_sys::window()
            .and_then(|w| w.navigator().platform().ok())
            .is_some_and(|platform| platform.contains("Mac"));
        let rich = Rich::new(note);
        let state = State {
            drawn: rich.root().clone(),
            rich,
            leaves: Vec::new(),
            colours: Colours::default(),
            drawings: Drawings::default(),
            popup: None,
            table_menu: Default::default(),
            pressing: false,
            composing: None,
            copied: None,
            dragging: false,
            rule: None,
        };
        let colors = crate::theme::current_colors(&app);
        let view = Rc::new(View {
            root,
            parent: parent.clone(),
            state: RefCell::new(state),
            on_change: Box::new(on_change),
            mac,
            app,
            colors,
        });
        view.draw_all();
        let weak = Rc::downgrade(&view);
        let rendering = Memo::new(move |_| app.app_config.with(|config| config.as_ref().map(|config| config.rendering.clone())));
        Effect::new(move |before: Option<()>| {
            colors.track();
            rendering.track();
            if let Some(view) = weak.upgrade().filter(|_| before.is_some()) {
                view.redraw_drawings();
            }
        });
        let mut listeners = Vec::new();
        view.listen_input(&mut listeners);
        view.listen_mouse(&mut listeners);
        view.listen_popup(&mut listeners);
        view.listen_table(&mut listeners);
        Self { view, _listeners: listeners }
    }

    fn set_note(&self, note: &str) {
        {
            let mut state = self.view.state.borrow_mut();
            if state.rich.note() == note {
                return;
            }
            // Undo must not bring one note's text into another.
            state.rich = Rich::new(note);
            state.composing = None;
            state.dragging = false;
            state.drawings.forget_pictures();
            state.popup = None;
        }
        self.view.draw_all();
        self.view.parent.set_scroll_top(0);
    }

    fn show_place(&self, place: &Place) {
        let note = self.view.state.borrow().rich.note();
        place::show(&self.view.parent, &self.view.root, &note, place);
    }

    fn headings_passed(&self, _: &[Heading]) -> usize {
        place::headings_passed(&self.view.parent, &self.view.root)
    }

    fn selected(&self) -> Option<String> {
        self.view.follow_selection();
        self.view.state.borrow().rich.copied_markdown()
    }

    fn change_task(&self, line: usize, source: &str, change: &TaskChange) -> bool {
        self.view.follow_selection();
        let is_set = {
            let mut state = self.view.state.borrow_mut();
            state.rich.now = now();
            state.rich.change_task(line, source, change)
        };
        if is_set {
            self.view.draw();
            self.view.report();
        }
        is_set
    }

    fn write_at_end(&self) {
        let _ = self.view.root.focus();
        let splits = {
            let rich = &mut self.view.state.borrow_mut().rich;
            let last = rich.root().leaf_count().saturating_sub(1);
            let leaf = rich.leaf(last);
            let (at, is_heading) = (leaf.text.len(), matches!(leaf.kind, Kind::Heading(_)) && !leaf.is_blank());
            rich.select(Selection::cursor(Pos::new(last, at)));
            is_heading
        };
        // What is typed shouldn't become part of the heading.
        if !splits || !self.view.edit(|rich| rich.split()) {
            self.view.draw();
            self.view.scroll_to_cursor();
        }
    }

    fn focus(&self) {
        self.view.take_keyboard();
    }

    fn press(&self, keys: &Press) {
        if keys.command && !keys.control {
            self.view.command(&keys.key.to_lowercase(), keys.option, keys.shift);
        }
    }

    fn in_table(&self) -> bool {
        self.view.state.borrow().rich.in_table()
    }

    fn act(&self, action: Action) {
        self.view.act(action);
    }

    fn can(&self, action: Action) -> bool {
        self.view.state.borrow().rich.can(action)
    }

    fn is_on(&self, action: Action) -> bool {
        self.view.state.borrow().rich.is_on(action)
    }

    fn answer(&self, answer: Answer) {
        self.view.answer(answer);
    }

    fn paragraph(&self) -> Option<(f64, f64)> {
        let state = self.view.state.borrow();
        let leaf = state.leaves.get(state.rich.selection().head.leaf)?;
        // Rows of a table and items of a list belong together.
        let block = leaf.closest("tr, li").ok().flatten().unwrap_or_else(|| leaf.clone().into());
        let rect = block.get_bounding_client_rect();
        Some((rect.top(), rect.bottom()))
    }

    fn insert(&self, markdown: &str, at: Option<(f64, f64)>) {
        let to = at.and_then(|(x, y)| self.view.position_at(x as i32, y as i32));
        self.view.follow_selection();
        let _ = self.view.root.focus();
        if let Some(to) = to {
            self.view.state.borrow_mut().rich.select(Selection::cursor(to));
        }
        self.view.edit(|rich| rich.paste_text(markdown));
    }
}

impl Drop for RichView {
    fn drop(&mut self) {
        self.view.root.remove();
    }
}

impl View {
    fn is_focused(&self) -> bool {
        document().active_element().is_some_and(|active| active == *self.root)
    }

    fn take_keyboard(&self) {
        if self.is_focused() {
            return;
        }
        // The page forgets the selection when something else takes the keyboard.
        let selection = self.state.borrow().rich.selection();
        let _ = self.root.focus();
        let mut state = self.state.borrow_mut();
        state.rich.select(selection);
        places::write_selection(&state.leaves, &state.rich);
        self.mark_rule(&mut state);
    }

    /// Make a change to the note and show it. `f` returns whether it did
    /// anything.
    fn edit(self: &Rc<Self>, f: impl FnOnce(&mut Rich) -> bool) -> bool {
        let done = {
            let mut state = self.state.borrow_mut();
            state.rich.now = now();
            state.rich.today = Some(crate::daily::moment());
            f(&mut state.rich)
        };
        if done {
            self.draw();
            self.scroll_to_cursor();
            self.report();
        }
        done
    }

    fn report(&self) {
        let note = self.state.borrow().rich.note();
        (self.on_change)(note);
    }

    /// Make the page show the note, changing as little as possible.
    fn draw(self: &Rc<Self>) {
        self.draw_with(|draw, root, old, new| draw.update(root, old, new));
    }

    /// Show the note from scratch.
    fn draw_all(self: &Rc<Self>) {
        self.draw_with(|draw, root, _, new| draw.replace(root, new));
    }

    fn draw_with(self: &Rc<Self>, f: impl FnOnce(&mut Draw, &HtmlElement, &Node, &Node)) {
        let mut state = self.state.borrow_mut();
        let state = &mut *state;
        self.follow_piece(state);
        let unknown: RefCell<Vec<Code>> = RefCell::default();
        let undrawn: RefCell<Vec<String>> = RefCell::default();
        let colours = |node: &Node| state.colours.of(node, &mut unknown.borrow_mut());
        let drawing = |piece: &str| state.drawings.of(piece, &mut undrawn.borrow_mut());
        let mut draw = Draw {
            look: Look { colours: &colours, drawing: &drawing, cursor: self.cursor_in(state) },
            touched: false,
            moved: false,
            busy: state.composing.as_ref(),
        };
        f(&mut draw, &self.root, &state.drawn, state.rich.root());
        let moved = draw.moved;
        state.drawn = state.rich.root().clone();
        if moved || state.leaves.is_empty() {
            state.leaves = places::leaf_elements(&self.root);
        }
        if state.composing.is_none() {
            self.show_selection(state);
        }
        self.open_piece(state);
        self.place_table_button(state);
        self.ask_for_drawings(state, undrawn.into_inner());
        for code in unknown.into_inner() {
            if state.colours.wants(&code) {
                self.ask_for_colours(code);
            }
        }
        self.app.format.moved.update(|count| *count += 1);
    }

    fn cursor_in(&self, state: &State) -> Option<(*const Node, usize)> {
        self.cursor_place(state).map(|(leaf, at)| (std::ptr::from_ref(state.rich.leaf(leaf)), at))
    }

    /// Bring these leaves up to date, even if the note did not change.
    fn draw_leaves(&self, state: &mut State, which: &[usize]) {
        let known = |node: &Node| state.colours.of(node, &mut Vec::new());
        let drawing = |piece: &str| state.drawings.of(piece, &mut Vec::new());
        let look = Look { colours: &known, drawing: &drawing, cursor: self.cursor_in(state) };
        let mut draw = Draw { look, touched: false, moved: false, busy: state.composing.as_ref() };
        for leaf in which {
            if let Some(element) = state.leaves.get(*leaf) {
                draw.leaf(element, state.rich.leaf(*leaf));
            }
        }
        if draw.touched && state.composing.is_none() {
            self.show_selection(state);
        }
    }

    /// Select in the page what is selected in the note.
    fn show_selection(&self, state: &mut State) {
        if !self.is_focused() {
            return;
        }
        if places::read_selection(&self.root, &state.leaves, &state.rich) != Some(state.rich.selection())
            || !places::is_selection_in_text(&state.rich)
        {
            places::write_selection(&state.leaves, &state.rich);
        }
        self.mark_rule(state);
    }

    /// A line has no text to put a cursor in, so it is marked instead.
    fn mark_rule(&self, state: &mut State) {
        let selection = state.rich.selection();
        let rule = Some(selection.head.leaf)
            .filter(|leaf| selection.is_empty() && state.rich.leaf(*leaf).kind == rustynotes_rich::Kind::Rule)
            .and_then(|leaf| state.leaves.get(leaf).cloned());
        if rule != state.rule {
            if let Some(old) = &state.rule {
                old.set_class_name("");
            }
            if let Some(new) = &rule {
                new.set_class_name("selected");
            }
            state.rule = rule;
        }
    }

    /// The user may have moved the cursor in the page.
    fn follow_selection(&self) {
        let Ok(mut state) = self.state.try_borrow_mut() else { return };
        let state = &mut *state;
        if state.composing.is_some() || !self.is_focused() {
            return;
        }
        if let Some(selection) = places::read_selection(&self.root, &state.leaves, &state.rich) {
            if selection != state.rich.selection() {
                self.app.format.moved.update(|count| *count += 1);
            }
            state.rich.select(selection);
            self.mark_rule(state);
            self.open_piece(state);
            if state.popup.is_some() {
                self.suggest(state);
            }
            self.place_table_button(state);
        }
    }

    fn scroll_to_cursor(&self) {
        if !self.is_focused() {
            return;
        }
        let Some(rect) = self.cursor_rect() else { return };
        let edge = self.parent.get_bounding_client_rect();
        // Focus mode keeps the cursor near the middle.
        let focus = self.app.focus_mode.get_untracked();
        let margin = if focus { edge.height() * FOCUS_MARGIN } else { SCROLL_MARGIN };
        let above = edge.top() + margin - rect.0;
        let below = rect.1 - (edge.bottom() - margin);
        if above > 0.0 {
            self.parent.set_scroll_top(self.parent.scroll_top() - above.ceil() as i32);
        } else if below > 0.0 {
            self.parent.set_scroll_top(self.parent.scroll_top() + below.ceil() as i32);
        }
    }

    /// The top and bottom of the cursor.
    fn cursor_rect(&self) -> Option<(f64, f64)> {
        self.caret().map(|rect| (rect.top(), rect.bottom()))
    }

    /// Where the cursor is in the window.
    fn caret(&self) -> Option<web_sys::DomRect> {
        let selection = web_sys::window()?.get_selection().ok()??;
        let (node, offset) = (selection.focus_node()?, selection.focus_offset());
        let range = document().create_range().ok()?;
        range.set_start(&node, offset).ok()?;
        range.collapse_with_to_start(true);
        let rects = range.get_client_rects()?;
        if let Some(rect) = rects.item(rects.length().wrapping_sub(1)) {
            return Some(rect);
        }
        // An empty line has no text to measure.
        let near = node.child_nodes().item(offset).and_then(|child| child.dyn_into::<web_sys::Element>().ok());
        let element = near.or_else(|| node.dyn_into().ok())?;
        Some(element.get_bounding_client_rect())
    }

    fn ask_for_colours(self: &Rc<Self>, code: Code) {
        let view = Rc::downgrade(self);
        leptos::task::spawn_local(async move {
            let Ok(colours) = crate::tauri_ipc::highlight_code(&code.0, &code.1).await else { return };
            let Some(view) = view.upgrade() else { return };
            view.learn_colours(code, colours);
        });
    }

    fn learn_colours(&self, code: Code, colours: Vec<(usize, String)>) {
        let mut state = self.state.borrow_mut();
        let state = &mut *state;
        let paths = state.drawn.leaves();
        let codes: Vec<(usize, Code)> =
            paths.iter().enumerate().filter_map(|(leaf, path)| Some((leaf, code_of(state.drawn.at(path))?))).collect();
        let keep: HashSet<Code> = codes.iter().map(|(_, code)| code.clone()).collect();
        state.colours.learn(code.clone(), colours, &keep);
        let changed: Vec<usize> = codes.iter().filter(|(_, found)| *found == code).map(|(leaf, _)| *leaf).collect();
        self.draw_leaves(state, &changed);
    }
}
