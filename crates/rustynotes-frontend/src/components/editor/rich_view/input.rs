//! Typing, deleting and the clipboard.

use std::rc::Rc;

use rustynotes_rich::{html, Dom, Format, Kind, Pos, Rich, Selection, Slice};
use unicode_segmentation::UnicodeSegmentation;
use wasm_bindgen::{JsCast, JsValue};
use web_sys::{ClipboardEvent, CompositionEvent, DataTransfer, Element, Event, InputEvent, KeyboardEvent, Node};

use super::super::dom::{document, Listener};
use super::super::pictures;
use super::{places, View};

/// What the browser typed: which bytes of `old` were replaced, by what.
/// `caret` is where the cursor is in `new`.
fn compare(old: &str, new: &str, caret: usize) -> Option<(usize, usize, usize)> {
    if old == new {
        return None;
    }
    // What is after the cursor was there before.
    let most = old.len().min(new.len() - caret);
    let mut end = old.bytes().rev().zip(new.bytes().rev()).take(most).take_while(|(a, b)| a == b).count();
    while !old.is_char_boundary(old.len() - end) || !new.is_char_boundary(new.len() - end) {
        end -= 1;
    }
    let most = old.len().min(new.len()) - end;
    let mut start = old.bytes().zip(new.bytes()).take(most).take_while(|(a, b)| a == b).count();
    while !old.is_char_boundary(start) || !new.is_char_boundary(start) {
        start -= 1;
    }
    Some((start, old.len() - end, new.len() - end))
}

impl View {
    pub(super) fn listen_input(self: &Rc<Self>, listeners: &mut Vec<Listener>) {
        macro_rules! on {
            ($target:expr, $event:literal, $type:ty, $handler:expr) => {{
                let weak = Rc::downgrade(self);
                let handler: fn(&Rc<View>, $type) = $handler;
                listeners.push(Listener::new($target, $event, move |event: $type| {
                    if let Some(view) = weak.upgrade() {
                        handler(&view, event);
                    }
                }));
            }};
        }
        on!(&document(), "selectionchange", Event, |view, _| view.follow_selection());
        // What was open closes, and opens again with the cursor.
        for name in ["focus", "blur"] {
            let weak = Rc::downgrade(self);
            listeners.push(Listener::new(&self.root, name, move |_: Event| {
                let Some(view) = weak.upgrade() else { return };
                if let Ok(mut state) = view.state.try_borrow_mut() {
                    view.open_piece(&mut state);
                    if !view.is_focused() {
                        state.popup = None;
                    }
                    view.place_table_button(&mut state);
                };
            }));
        }
        on!(&self.root, "keydown", KeyboardEvent, |view, event| view.key(&event));
        on!(&self.root, "beforeinput", InputEvent, |view, event| view.before_input(&event));
        on!(&self.root, "input", InputEvent, |view, _| view.typed());
        on!(&self.root, "compositionstart", CompositionEvent, |view, _| view.start_composing());
        on!(&self.root, "compositionend", CompositionEvent, |view, _| view.stop_composing());
        on!(&self.root, "copy", ClipboardEvent, |view, event| {
            view.copy(&event);
        });
        on!(&self.root, "cut", ClipboardEvent, |view, event| {
            if view.copy(&event) {
                view.edit(|rich| rich.delete_selection());
            }
        });
        on!(&self.root, "paste", ClipboardEvent, |view, event| {
            event.prevent_default();
            view.follow_selection();
            if let Some(data) = event.clipboard_data() {
                view.paste(&data);
            }
        });
    }

    // ---- Typing ----

    fn before_input(self: &Rc<Self>, event: &InputEvent) {
        let kind = event.input_type();
        if event.is_composing() || kind.contains("Composition") {
            return; // Cannot be prevented, so it is read afterwards.
        }
        self.follow_selection();
        if kind == "insertText" && self.can_type(event) {
            return;
        }
        event.prevent_default();
        match kind.as_str() {
            "insertText" | "insertReplacementText" => {
                let data = event.data().or_else(|| event.data_transfer()?.get_data("text/plain").ok());
                let Some(text) = data else { return };
                let range = self.target(event);
                self.edit(|rich| {
                    if let Some((from, to)) = range.filter(|(from, to)| from.leaf == to.leaf) {
                        rich.select(Selection { anchor: from, head: to });
                    }
                    rich.insert_text(&text)
                });
            }
            "insertParagraph" => {
                self.edit(|rich| rich.split());
            }
            "insertLineBreak" => {
                self.edit(|rich| rich.insert_break());
            }
            "historyUndo" => {
                self.edit(|rich| rich.undo());
            }
            "historyRedo" => {
                self.edit(|rich| rich.redo());
            }
            "formatBold" => {
                self.format(Format::Strong);
            }
            "formatItalic" => {
                self.format(Format::Emphasis);
            }
            "formatStrikeThrough" => {
                self.format(Format::Strike);
            }
            _ if kind.starts_with("delete") => self.delete(&kind, self.target(event)),
            _ => {}
        }
    }

    /// Whether the browser can type this itself.
    fn can_type(&self, event: &InputEvent) -> bool {
        let state = self.state.borrow();
        let selection = state.rich.selection();
        let page = web_sys::window().and_then(|window| window.get_selection().ok()?);
        let in_leaf = page.and_then(|page| page.focus_node()).is_some_and(|node| {
            state.leaves.get(selection.head.leaf).is_some_and(|leaf| leaf.contains(Some(&node)))
        });
        selection.is_empty()
            && in_leaf
            && !state.rich.has_stored_format()
            && !state.rich.is_after_mark()
            && state.rich.leaf(selection.head.leaf).kind != Kind::Rule
            && event.data().is_some_and(|text| !text.contains(['\n', '\r']))
    }

    /// The part of the note that an event is about.
    fn target(&self, event: &InputEvent) -> Option<(Pos, Pos)> {
        let state = self.state.borrow();
        let range = event.get_target_ranges().get(0);
        let get = |name: &str| js_sys::Reflect::get(&range, &JsValue::from_str(name)).ok();
        let pos = |node: &str, offset: &str| {
            let node: Node = get(node)?.dyn_into().ok()?;
            places::position(&self.root, &state.leaves, &state.rich, &node, get(offset)?.as_f64()? as u32)
        };
        Some((pos("startContainer", "startOffset")?, pos("endContainer", "endOffset")?))
    }

    fn delete(self: &Rc<Self>, kind: &str, target: Option<(Pos, Pos)>) {
        let forward = kind.contains("Forward");
        self.edit(|rich| {
            let selection = rich.selection();
            if !selection.is_empty() {
                return rich.delete_selection();
            }
            let at = selection.head;
            let text = rich.leaf(at.leaf).text.text();
            if !forward && at.at == 0 {
                return rich.delete_backward_at_start();
            }
            if forward && at.at == text.len() {
                return rich.delete_forward_at_end();
            }
            // Never past this block, whatever the browser thinks.
            let (from, to) = match target.filter(|(from, to)| from < to) {
                Some((from, to)) if !forward => (from.max(Pos::new(at.leaf, 0)), to.min(at)),
                Some((from, to)) => (from.max(at), to.min(Pos::new(at.leaf, text.len()))),
                None if forward => (at, Pos::new(at.leaf, at.at + text[at.at..].graphemes(true).next().map_or(0, str::len))),
                None => {
                    let len = text[..at.at].graphemes(true).next_back().map_or(0, str::len);
                    (Pos::new(at.leaf, at.at - len), at)
                }
            };
            from < to && rich.delete(from, to)
        });
    }

    /// The browser changed the page: make the same change to the note.
    fn typed(self: &Rc<Self>) {
        let change = {
            let state = self.state.borrow();
            self.read_typed(&state.leaves, &state.rich)
        };
        match change {
            Ok(None) => {}
            Ok(Some((leaf, from, to, text, caret))) => {
                self.edit(|rich| rich.typed(leaf, from..to, &text, caret));
                self.suggest(&mut self.state.borrow_mut());
            }
            // It did something that was not asked of it.
            Err(()) => self.draw_all(),
        }
    }

    #[allow(clippy::type_complexity)]
    fn read_typed(
        &self,
        leaves: &[web_sys::HtmlElement],
        rich: &Rich,
    ) -> Result<Option<(usize, usize, usize, String, usize)>, ()> {
        let page = web_sys::window().and_then(|window| window.get_selection().ok()?).ok_or(())?;
        let node = page.focus_node().ok_or(())?;
        let element = node.dyn_ref::<Element>().cloned().or_else(|| node.parent_element()).ok_or(())?;
        let element = element.closest("[data-leaf]").ok().flatten().ok_or(())?;
        let leaf = places::leaf_index(leaves, &element).ok_or(())?;
        let new = places::text_in(&element);
        let caret = places::offset_in(&leaves[leaf], &new, &node, page.focus_offset());
        let old = rich.leaf(leaf).text.text();
        Ok(compare(&old, &new, caret).map(|(from, to, end)| (leaf, from, to, new[from..end].to_owned(), caret)))
    }

    fn start_composing(self: &Rc<Self>) {
        self.follow_selection();
        let across = {
            let selection = self.state.borrow().rich.selection();
            selection.anchor.leaf != selection.head.leaf
        };
        if across {
            // The browser would join the blocks in its own way.
            self.edit(|rich| rich.delete_selection());
        }
        let mut state = self.state.borrow_mut();
        let leaf = state.rich.selection().head.leaf;
        state.composing = state.leaves.get(leaf).cloned();
        state.rich.composing = true;
    }

    pub(super) fn stop_composing(self: &Rc<Self>) {
        {
            let mut state = self.state.borrow_mut();
            state.composing = None;
            state.rich.composing = false;
        }
        self.typed();
        // It was left alone until now.
        let mut state = self.state.borrow_mut();
        let leaf = state.rich.selection().head.leaf;
        self.draw_leaves(&mut state, &[leaf]);
    }

    // ---- The clipboard ----

    fn copy(&self, event: &ClipboardEvent) -> bool {
        self.follow_selection();
        event.clipboard_data().is_some_and(|data| {
            let done = self.give(&data);
            if done {
                event.prevent_default();
            }
            done
        })
    }

    /// Put the selection in `data`.
    pub(super) fn give(&self, data: &DataTransfer) -> bool {
        let mut state = self.state.borrow_mut();
        let Some(slice) = state.rich.copied() else { return false };
        let text = slice.plain_text();
        let _ = data.set_data("text/plain", &text);
        let _ = data.set_data("text/html", &html::clipboard(&slice));
        state.copied = Some((text, slice));
        true
    }

    pub(super) fn paste(self: &Rc<Self>, data: &DataTransfer) {
        if pictures::paste(&self.app, data) {
            return;
        }
        let get = |kind: &str| data.get_data(kind).unwrap_or_default();
        let (text, html) = (get("text/plain"), get("text/html"));
        // Our own copy says more than the clipboard can.
        let own = self.state.borrow().copied.as_ref().filter(|(copied, _)| *copied == text && !html.is_empty()).map(|(_, slice)| slice.clone());
        if let Some(slice) = own {
            self.edit(|rich| rich.paste(slice));
            return;
        }
        let slice = Slice::from_html(&read_html(&html));
        self.edit(|rich| match slice {
            Some(slice) if !rich.wants_text(&text) => rich.paste(slice),
            _ => !text.is_empty() && rich.paste_text(&text),
        });
    }
}

fn read_html(html: &str) -> Vec<Dom> {
    if html.is_empty() {
        return Vec::new();
    }
    let page = web_sys::DomParser::new().and_then(|parser| parser.parse_from_string(html, web_sys::SupportedType::TextHtml));
    page.ok().and_then(|page| page.body()).map_or_else(Vec::new, |body| children_of(&body))
}

fn children_of(node: &Node) -> Vec<Dom> {
    let mut out = Vec::new();
    let mut child = node.first_child();
    while let Some(node) = child {
        if node.node_type() == Node::TEXT_NODE {
            out.push(Dom::Text(node.node_value().unwrap_or_default()));
        } else if let Some(element) = node.dyn_ref::<Element>() {
            let names = ["href", "class", "style", "alt", "start", "type", "checked", "data-checked"];
            let attributes = names.iter().filter_map(|name| Some((name.to_string(), element.get_attribute(name)?)));
            out.push(Dom::Element {
                tag: element.tag_name().to_lowercase(),
                attributes: attributes.collect(),
                children: children_of(&node),
            });
        }
        child = node.next_sibling();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::compare;

    #[test]
    fn finds_what_was_typed() {
        assert_eq!(compare("ab", "ab", 1), None);
        assert_eq!(compare("ab", "axb", 2), Some((1, 1, 2)));
        // The second of two, not the first.
        assert_eq!(compare("aa", "aaa", 2), Some((1, 1, 2)));
        // An accent on the letter before the cursor.
        assert_eq!(compare("cafe", "café", 5), Some((3, 4, 5)));
        // What is before the cursor may have been typed again.
        assert_eq!(compare("teh ", "the ", 4), Some((1, 4, 4)));
    }
}
