//! Finding places in the page for positions in the note, and back.
//!
//! The browser counts UTF-16 units in text nodes, the note counts bytes in
//! each leaf.

use rustynotes_rich::{Kind, Pos, Rich, Selection};
use wasm_bindgen::JsCast;
use web_sys::{Element, HtmlElement, Node};

/// The elements that hold the text of the note's leaves, in order.
pub fn leaf_elements(root: &HtmlElement) -> Vec<HtmlElement> {
    let Ok(found) = root.query_selector_all("[data-leaf]") else { return Vec::new() };
    (0..found.length()).filter_map(|i| found.item(i)?.dyn_into().ok()).collect()
}

fn is_break(node: &Node) -> bool {
    node.dyn_ref::<Element>().is_some_and(|element| element.has_attribute("data-break"))
}

/// A drawing of the text before it, which is not text of the note itself.
fn is_drawing(node: &Node) -> bool {
    node.dyn_ref::<Element>().is_some_and(|element| element.has_attribute("data-drawing"))
}

fn units(node: &Node) -> usize {
    node.node_value().map_or(0, |text| text.encode_utf16().count())
}

/// The text of a leaf as it is in the page.
pub fn text_in(node: &Node) -> String {
    if node.node_type() == Node::TEXT_NODE {
        return node.node_value().unwrap_or_default();
    }
    if is_break(node) {
        return rustynotes_rich::BREAK.into();
    }
    if is_drawing(node) {
        return String::new();
    }
    let mut out = String::new();
    let mut child = node.first_child();
    while let Some(node) = child {
        out.push_str(&text_in(&node));
        child = node.next_sibling();
    }
    out
}

/// Units of text in `node` before a place in it. The second value is whether
/// the place was reached.
fn units_before(node: &Node, target: &Node, offset: usize) -> (usize, bool) {
    if node.node_type() == Node::TEXT_NODE {
        return if node == target { (offset.min(units(node)), true) } else { (units(node), false) };
    }
    if is_break(node) {
        return if node == target { (0, true) } else { (1, false) };
    }
    if is_drawing(node) {
        return (0, node.contains(Some(target)));
    }
    let mut count = 0;
    let mut index = 0;
    let mut child = node.first_child();
    while let Some(inner) = child {
        if node == target && index == offset {
            return (count, true);
        }
        let (more, found) = units_before(&inner, target, offset);
        count += more;
        if found {
            return (count, true);
        }
        index += 1;
        child = inner.next_sibling();
    }
    (count, node == target)
}

fn to_bytes(text: &str, units: usize) -> usize {
    let mut left = units;
    for (i, c) in text.char_indices() {
        if left == 0 {
            return i;
        }
        left = left.saturating_sub(c.len_utf16());
    }
    text.len()
}

/// How far into the text of the leaf `element` a place is, in bytes of `text`.
pub fn offset_in(element: &HtmlElement, text: &str, node: &Node, offset: u32) -> usize {
    to_bytes(text, units_before(element, node, offset as usize).0)
}

pub fn leaf_index(leaves: &[HtmlElement], element: &Node) -> Option<usize> {
    let at = leaves.partition_point(|leaf| {
        leaf.compare_document_position(element) & Node::DOCUMENT_POSITION_FOLLOWING != 0
    });
    leaves.get(at).filter(|leaf| leaf.is_same_node(Some(element))).map(|_| at)
}

/// The position in the note of a place in the page.
pub fn position(root: &HtmlElement, leaves: &[HtmlElement], rich: &Rich, node: &Node, offset: u32) -> Option<Pos> {
    if !root.contains(Some(node)) {
        return None;
    }
    let element = node.dyn_ref::<Element>().cloned().or_else(|| node.parent_element())?;
    if let Some(leaf) = element.closest("[data-leaf]").ok().flatten() {
        let index = leaf_index(leaves, &leaf)?;
        let text = rich.leaf(index).text.text();
        return Some(Pos::new(index, offset_in(&leaves[index], &text, node, offset)));
    }
    // Between blocks: the start of the next one, or the end of the last.
    let after = |leaf: &HtmlElement, node: &Node| {
        let order = node.compare_document_position(leaf);
        order & (Node::DOCUMENT_POSITION_FOLLOWING | Node::DOCUMENT_POSITION_CONTAINED_BY) != 0 || leaf.is_same_node(Some(node))
    };
    if let Some(child) = node.child_nodes().item(offset) {
        let next = leaves.partition_point(|leaf| !after(leaf, &child));
        if next < leaves.len() {
            return Some(Pos::new(next, 0));
        }
    }
    let past = leaves.partition_point(|leaf| node.contains(Some(leaf)) || !after(leaf, node));
    let last = past.checked_sub(1)?;
    Some(Pos::new(last, rich.leaf(last).text.len()))
}

/// The place in the page `left` units into a leaf. Between two pieces of
/// text it is at the end of the first, where typing goes on with its format.
fn find(node: &Node, left: &mut usize) -> Option<(Node, u32)> {
    let mut child = node.first_child();
    let mut index = 0;
    while let Some(inner) = child {
        if inner.node_type() == Node::TEXT_NODE {
            let len = units(&inner);
            if *left <= len {
                return Some((inner, *left as u32));
            }
            *left -= len;
        } else if is_break(&inner) {
            if *left == 0 {
                return Some((node.clone(), index));
            }
            *left -= 1;
        } else if is_drawing(&inner) {
            // Nothing to count.
        } else if let Some(found) = find(&inner, left) {
            return Some(found);
        }
        index += 1;
        child = inner.next_sibling();
    }
    None
}

fn place(leaves: &[HtmlElement], rich: &Rich, pos: Pos) -> Option<(Node, u32)> {
    let element = leaves.get(pos.leaf)?;
    if rich.leaf(pos.leaf).kind == Kind::Rule {
        // There is no place in it, so just before it.
        let parent = element.parent_node()?;
        let children = parent.child_nodes();
        let index = (0..children.length()).find(|i| children.item(*i).as_ref() == Some(element.as_ref()))?;
        return Some((parent, index));
    }
    let text = rich.leaf(pos.leaf).text.text();
    let mut left = text[..pos.at].encode_utf16().count();
    find(element, &mut left).or_else(|| {
        // Before the line break that keeps an empty line open.
        let children = element.child_nodes().length();
        Some((element.clone().into(), children.saturating_sub(1)))
    })
}

/// What is selected in the page.
pub fn read_selection(root: &HtmlElement, leaves: &[HtmlElement], rich: &Rich) -> Option<Selection> {
    let selection = web_sys::window()?.get_selection().ok()??;
    let anchor = position(root, leaves, rich, &selection.anchor_node()?, selection.anchor_offset())?;
    let head = position(root, leaves, rich, &selection.focus_node()?, selection.focus_offset())?;
    Some(Selection { anchor, head })
}

/// Whether both ends of what is selected in the page are in leaves. When the
/// block with the cursor is removed, the browser leaves the cursor between
/// blocks. That stands for the right position, but Safari draws the cursor at
/// the top of the note.
pub fn is_selection_in_text(rich: &Rich) -> bool {
    let Some(page) = web_sys::window().and_then(|window| window.get_selection().ok()?) else { return false };
    let is_in_text = |node: Option<Node>, pos: Pos| {
        // A line has no text to be in.
        rich.leaf(pos.leaf).kind == Kind::Rule
            || node.is_some_and(|node| {
                let element = node.dyn_ref::<Element>().cloned().or_else(|| node.parent_element());
                element.is_some_and(|element| element.closest("[data-leaf]").ok().flatten().is_some())
            })
    };
    let selection = rich.selection();
    is_in_text(page.anchor_node(), selection.anchor) && is_in_text(page.focus_node(), selection.head)
}

/// Select in the page what is selected in the note.
pub fn write_selection(leaves: &[HtmlElement], rich: &Rich) {
    let selection = rich.selection();
    let page = web_sys::window().and_then(|window| window.get_selection().ok()?);
    let (Some(page), Some(anchor), Some(head)) =
        (page, place(leaves, rich, selection.anchor), place(leaves, rich, selection.head))
    else {
        return;
    };
    let _ = page.set_base_and_extent(&anchor.0, anchor.1, &head.0, head.1);
}
