//! Equations, diagrams, pictures and links to notes, which show as what they
//! stand for until the cursor is in them. The backend draws them, a moment
//! later, so until then their markdown shows.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use rustynotes_rich::{html, Kind, Selection};
use wasm_bindgen::JsCast;
use web_sys::{Element, HtmlElement};

use super::super::dom::element;
use super::{places, State, View};
use crate::tauri_ipc;

const MAX_KEPT: usize = 500;

#[derive(Default)]
pub struct Drawings {
    /// By their markdown. `None` for what can't be drawn.
    known: HashMap<String, Option<Rc<str>>>,
    /// Asked for, and not there yet.
    asked: HashSet<String>,
    /// The piece that the cursor is in: its leaf, and which one it is there.
    pub open: Option<(HtmlElement, usize)>,
    /// The markdown of the open piece, and how it looked last. That stays
    /// until there is a new drawing, so that nothing jumps on every key.
    editing: Option<(String, Option<Rc<str>>)>,
}

impl Drawings {
    /// Adds to `unknown` what has to be asked for.
    pub fn of(&self, piece: &str, unknown: &mut Vec<String>) -> Option<Rc<str>> {
        if let Some(known) = self.known.get(piece) {
            return known.clone();
        }
        unknown.push(piece.to_owned());
        self.editing.as_ref().filter(|(markdown, _)| markdown == piece).and_then(|(_, drawing)| drawing.clone())
    }

    /// Say what the markdown of the open piece is now.
    fn edit(&mut self, piece: Option<String>) {
        self.editing = piece.map(|piece| {
            let before = self.editing.take().and_then(|(_, drawing)| drawing);
            let drawing = self.known.get(&piece).cloned().unwrap_or(before);
            (piece, drawing)
        });
    }

    fn learn(&mut self, piece: &str, drawing: Option<Rc<str>>) {
        self.asked.remove(piece);
        if let Some((_, last)) = self.editing.as_mut().filter(|(markdown, _)| markdown == piece) {
            last.clone_from(&drawing);
        }
        self.known.insert(piece.to_owned(), drawing);
    }

    /// Another note can mean another file by the same address.
    pub fn forget_pictures(&mut self) {
        self.known.retain(|piece, _| !piece.starts_with("!["));
        self.asked.clear();
        self.open = None;
        self.editing = None;
    }
}

/// `html` as the browser writes it. The page is compared with that.
fn normal(html: &str) -> Option<Rc<str>> {
    let around: Element = element("span", "");
    around.set_inner_html(html);
    let html = around.inner_html();
    (!html.is_empty()).then(|| html.into())
}

impl View {
    /// The leaf that the cursor is in, and where, if it can open a piece.
    pub(super) fn cursor_place(&self, state: &State) -> Option<(usize, usize)> {
        if !self.is_focused() {
            return None;
        }
        let Selection { anchor, head } = state.rich.selection();
        let node = state.rich.leaf(head.leaf);
        let piece = html::piece_at(node, head.at);
        let is_in = anchor == head || anchor.leaf == head.leaf && piece.is_some() && html::piece_at(node, anchor.at) == piece;
        is_in.then_some((head.leaf, head.at))
    }

    /// Keep track of the markdown that is being edited.
    pub(super) fn follow_piece(&self, state: &mut State) {
        let piece = self.cursor_place(state).and_then(|(leaf, at)| {
            let node = state.rich.leaf(leaf);
            html::pieces(node).into_iter().nth(html::piece_at(node, at)?)
        });
        state.drawings.edit(piece);
    }

    /// Show the markdown of the piece that the cursor is in, and no other.
    pub(super) fn open_piece(&self, state: &mut State) {
        if state.composing.is_some() || state.pressing {
            return;
        }
        let place = self.cursor_place(state);
        let now = place.and_then(|(leaf, at)| {
            Some((state.leaves.get(leaf)?.clone(), html::piece_at(state.rich.leaf(leaf), at)?))
        });
        if now == state.drawings.open {
            return;
        }
        let before = std::mem::replace(&mut state.drawings.open, now.clone());
        self.follow_piece(state);
        let changed: Vec<usize> =
            [before, now].into_iter().flatten().filter_map(|(leaf, _)| places::leaf_index(&state.leaves, &leaf)).collect();
        self.draw_leaves(state, &changed);
    }

    pub(super) fn ask_for_drawings(self: &Rc<Self>, state: &mut State, mut pieces: Vec<String>) {
        pieces.retain(|piece| state.drawings.asked.insert(piece.clone()));
        if pieces.is_empty() {
            return;
        }
        let view = Rc::downgrade(self);
        let (path, colors) = (self.app.active_file_path, self.colors);
        leptos::task::spawn_local(async move {
            use leptos::prelude::GetUntracked;
            let path = path.get_untracked();
            let Some(colors) = colors.try_get_untracked() else { return };
            let drawn = tauri_ipc::draw_pieces(&pieces, path.as_deref(), &colors).await;
            let Some(view) = view.upgrade() else { return };
            if view.app.active_file_path.get_untracked() != path {
                return;
            }
            match drawn {
                Ok(drawn) => view.learn_drawings(pieces.into_iter().zip(drawn).collect()),
                Err(e) => web_sys::console::error_1(&e.into()),
            }
        });
    }

    fn learn_drawings(&self, drawn: HashMap<String, String>) {
        let mut state = self.state.borrow_mut();
        let state = &mut *state;
        for (piece, html) in &drawn {
            state.drawings.learn(piece, normal(html));
        }
        let paths = state.drawn.leaves();
        let pieces: Vec<Vec<String>> = paths.iter().map(|path| html::pieces(state.drawn.at(path))).collect();
        if state.drawings.known.len() > MAX_KEPT {
            let here: HashSet<&String> = pieces.iter().flatten().collect();
            state.drawings.known.retain(|piece, _| here.contains(piece));
        }
        let changed = pieces.iter().enumerate().filter(|(_, pieces)| pieces.iter().any(|piece| drawn.contains_key(piece)));
        let changed: Vec<usize> = changed.map(|(leaf, _)| leaf).collect();
        self.draw_leaves(state, &changed);
    }

    /// The theme changed, which diagrams don't notice by themselves.
    pub(super) fn redraw_diagrams(self: &Rc<Self>) {
        let mut state = self.state.borrow_mut();
        let state = &mut *state;
        let leaves = state.drawn.leaves();
        let pieces = leaves.iter().flat_map(|path| html::pieces(state.drawn.at(path)));
        let mut diagrams: Vec<String> = pieces.filter(|piece| piece.starts_with("~~~~~~mermaid")).collect();
        diagrams.dedup();
        state.drawings.asked.clear();
        self.ask_for_drawings(state, diagrams);
    }

    /// Put the cursor in the markdown of a drawing that was pressed on.
    pub(super) fn enter_drawing(&self, drawing: &HtmlElement) {
        let Some(leaf) = drawing.closest("[data-leaf]").ok().flatten() else { return };
        let _ = self.root.focus();
        let mut state = self.state.borrow_mut();
        let state = &mut *state;
        let Some(index) = places::leaf_index(&state.leaves, &leaf) else { return };
        let node = state.rich.leaf(index);
        // At the end of what a piece of text says, but at the start of a block.
        let at = if node.kind.is_verbatim() {
            0
        } else {
            let text = node.text.text();
            let end = places::offset_in(&state.leaves[index], &text, drawing.unchecked_ref(), 0);
            text[..end].trim_end_matches(['$', ']']).len()
        };
        state.pressing = false;
        state.rich.select(Selection::cursor(rustynotes_rich::Pos::new(index, at)));
        self.open_piece(state);
        self.show_selection(state);
    }

    /// Whether the leaf is a block that shows only as its drawing now, which
    /// the browser's own cursor passes over.
    pub(super) fn is_closed(&self, state: &State, leaf: usize) -> bool {
        let is_block = |leaf: &HtmlElement| {
            leaf.first_element_child().is_some_and(|child| child.class_name() == "source")
        };
        leaf < state.rich.root().leaf_count()
            && matches!(state.rich.leaf(leaf).kind, Kind::Raw(_) | Kind::Code { .. })
            && state.leaves.get(leaf).is_some_and(is_block)
    }

    /// Whether the cursor is on the first or last line of its leaf.
    pub(super) fn is_at_edge(&self, state: &State, last: bool) -> bool {
        let Some(leaf) = state.leaves.get(state.rich.selection().head.leaf) else { return false };
        let (Some((top, bottom)), leaf) = (self.cursor_rect(), leaf.get_bounding_client_rect()) else { return false };
        let space = if last { leaf.bottom() - bottom } else { top - leaf.top() };
        space < (bottom - top) * 0.8
    }
}
