//! Making the page show the note. Only what differs is touched, because the
//! browser forgets misspelled words, the cursor and more when it is.

use std::rc::Rc;

use rustynotes_rich::html::{self, Colour};
use rustynotes_rich::{Kind, Node};
use wasm_bindgen::JsCast;
use web_sys::{Element, HtmlElement, Text};

pub struct Draw<'a> {
    pub colours: &'a dyn Fn(&Node) -> Vec<Colour>,
    /// Whether anything in the page was changed.
    pub touched: bool,
    /// Whether there may be other leaves in the page now.
    pub moved: bool,
    /// The leaf that an input method is writing in, which has to stay as it is.
    pub busy: Option<&'a HtmlElement>,
}

impl Draw<'_> {
    /// `element` shows `old`, and has to show `new`, which has the same shell.
    pub fn update(&mut self, element: &Element, old: &Node, new: &Node) {
        if new.kind.is_leaf() {
            return self.leaf(element, new);
        }
        let is_table = matches!(new.kind, Kind::Table { .. });
        let parent = match element.first_element_child().filter(|_| is_table) {
            Some(body) => body,
            None => element.clone(),
        };
        // The checkbox of a task comes first.
        let before = u32::from(matches!(new.kind, Kind::Item { task: Some(_), .. }));
        let children = parent.children();
        if children.length() as usize != before as usize + old.children.len() {
            // Something else has been at it.
            self.replace(element, new);
            return;
        }

        let same = |(a, b): &(&Rc<Node>, &Rc<Node>)| Rc::ptr_eq(a, b);
        let (a, b) = (&old.children, &new.children);
        let start = a.iter().zip(b).take_while(same).count();
        let most = a.len().min(b.len()) - start;
        let end = a.iter().rev().zip(b.iter().rev()).take(most).take_while(same).count();
        let (a, b) = (&a[start..a.len() - end], &b[start..b.len() - end]);
        let elements: Vec<Element> =
            (0..a.len()).filter_map(|i| children.item(before + (start + i) as u32)).collect();
        let next = children.item(before + (start + a.len()) as u32);

        // From both ends, so that an added or removed block does not make all
        // others change places.
        let fits = |(a, b): &(&Rc<Node>, &Rc<Node>)| html::shell(a) == html::shell(b);
        let both = a.len().min(b.len());
        let (from_start, from_end) = if a.len() == b.len() {
            (both, 0)
        } else {
            let first = a.iter().zip(b).take(both).take_while(fits).count();
            let first = first.min(1);
            (first, a.iter().rev().zip(b.iter().rev()).take(both - first).take_while(fits).count())
        };
        let patch = |draw: &mut Self, i: usize, j: usize| {
            if fits(&(&a[i], &b[j])) {
                draw.update(&elements[i], &a[i], &b[j]);
            } else {
                draw.replace(&elements[i], &b[j]);
            }
        };
        for i in 0..from_start {
            patch(self, i, i);
        }
        for i in 1..=from_end {
            patch(self, a.len() - i, b.len() - i);
        }
        let (old_end, new_end) = (a.len() - from_end, b.len() - from_end);
        if from_start == old_end && from_start == new_end {
            return;
        }
        (self.touched, self.moved) = (true, true);
        for element in &elements[from_start..old_end] {
            element.remove();
        }
        let mut added = String::new();
        for (i, node) in b[from_start..new_end].iter().enumerate() {
            match &new.kind {
                Kind::Table { aligns, .. } => html::row(node, aligns, start + from_start + i == 0, &mut added),
                _ => html::page(node, self.colours, &mut added),
            }
        }
        let next = elements.get(old_end).cloned().or(next);
        let _ = match next {
            Some(next) => next.insert_adjacent_html("beforebegin", &added),
            None => parent.insert_adjacent_html("beforeend", &added),
        };
    }

    pub fn replace(&mut self, element: &Element, node: &Node) {
        (self.touched, self.moved) = (true, true);
        let mut html = String::new();
        if node.kind == Kind::Root {
            node.children.iter().for_each(|child| html::page(child, self.colours, &mut html));
            element.set_inner_html(&html);
        } else {
            html::page(node, self.colours, &mut html);
            element.set_outer_html(&html);
        }
    }

    pub fn leaf(&mut self, element: &Element, node: &Node) {
        if node.kind == Kind::Rule || self.busy.is_some_and(|busy| **busy == *element) {
            return;
        }
        let mut html = String::new();
        html::text(node, &(self.colours)(node), &mut html);
        if element.inner_html() == html {
            return;
        }
        self.touched = true;
        // Read as if in a block, so that spaces are kept.
        let wanted: Element = super::super::dom::element("pre", "");
        wanted.set_inner_html(&html);
        // The browser leaves out a line break at the start of a <pre>.
        if html.starts_with('\n') && !wanted.text_content().unwrap_or_default().starts_with('\n') {
            element.set_inner_html(&html);
            return;
        }
        change_children(element, &wanted);
    }
}

/// Make what is in `old` the same as what is in `new`, by the smallest change.
fn change_children(old: &web_sys::Node, new: &web_sys::Node) {
    let list = |node: &web_sys::Node| -> Vec<web_sys::Node> {
        let children = node.child_nodes();
        (0..children.length()).filter_map(|i| children.item(i)).collect()
    };
    let (a, b) = (list(old), list(new));
    let same = |(a, b): &(&web_sys::Node, &web_sys::Node)| a.is_equal_node(Some(b));
    let start = a.iter().zip(&b).take_while(same).count();
    let most = a.len().min(b.len()) - start;
    let end = a.iter().rev().zip(b.iter().rev()).take(most).take_while(same).count();
    let next = a.get(a.len() - end).cloned();
    let (a, b) = (&a[start..a.len() - end], &b[start..b.len() - end]);
    if let ([a], [b]) = (a, b) {
        if let (Some(text), Some(wanted)) = (a.dyn_ref::<Text>(), b.dyn_ref::<Text>()) {
            change_text(text, &wanted.data());
            return;
        }
        let empty = |node: &web_sys::Node| node.clone_node().ok();
        if let (Some(x), Some(y)) = (empty(a), empty(b)) {
            if x.is_equal_node(Some(&y)) {
                change_children(a, b);
                return;
            }
        }
    }
    for node in a {
        let _ = old.remove_child(node);
    }
    for node in b {
        let _ = old.insert_before(node, next.as_ref());
    }
}

fn change_text(text: &Text, wanted: &str) {
    let old: Vec<u16> = text.data().encode_utf16().collect();
    let new: Vec<u16> = wanted.encode_utf16().collect();
    let start = old.iter().zip(&new).take_while(|(a, b)| a == b).count();
    let most = old.len().min(new.len()) - start;
    let end = old.iter().rev().zip(new.iter().rev()).take(most).take_while(|(a, b)| a == b).count();
    let half = |unit: Option<&u16>| unit.is_some_and(|unit| (0xD800..0xE000).contains(unit));
    let (cut, added) = (old.len() - start - end, &new[start..new.len() - end]);
    // Not in the middle of a character.
    if half(added.first()) || half(added.last()) || half(old.get(start)) || half(old.get((start + cut).wrapping_sub(1))) {
        text.set_data(wanted);
        return;
    }
    let _ = text.replace_data(start as u32, cut as u32, &String::from_utf16_lossy(added));
}
