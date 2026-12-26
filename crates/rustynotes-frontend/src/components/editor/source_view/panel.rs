//! The bar at the bottom for finding, replacing and going to a line.

use std::rc::Rc;

use rustynotes_editor::search::{find, is_whole_word, unescape, Match};
use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;
use web_sys::{Element, HtmlElement, HtmlInputElement, KeyboardEvent, MouseEvent};

use super::super::dom::{closest, element, Listener};
use super::{focused_element, Scroll, State, View};

/// A selection longer than this is not what someone wants to look for.
const MAX_QUERY: usize = 100;

const FIND: &str = r#"
<div class="rn-panel-row">
  <input class="rn-field" name="find" placeholder="Find" aria-label="Find" autocomplete="off" autocorrect="off" autocapitalize="off" spellcheck="false">
  <button type="button" name="next">Next</button>
  <button type="button" name="previous">Previous</button>
  <button type="button" name="all">Select all</button>
  <label><input type="checkbox" name="case"> Match case</label>
  <label><input type="checkbox" name="regexp"> Regexp</label>
  <label><input type="checkbox" name="word"> Whole word</label>
  <span class="rn-count" role="status"></span>
</div>
<div class="rn-panel-row">
  <input class="rn-field" name="replace-with" placeholder="Replace" aria-label="Replace" autocomplete="off" autocorrect="off" autocapitalize="off" spellcheck="false">
  <button type="button" name="replace">Replace</button>
  <button type="button" name="replace-all">Replace all</button>
</div>
<button type="button" name="close" class="rn-close" aria-label="Close">×</button>"#;

const GO_TO_LINE: &str = r#"
<div class="rn-panel-row">
  <label>Go to line <input class="rn-field" name="line" autocomplete="off"></label>
  <button type="button" name="go">Go</button>
</div>
<button type="button" name="close" class="rn-close" aria-label="Close">×</button>"#;

#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    Find,
    GoToLine,
}

#[derive(Clone, Debug, Default, PartialEq)]
struct Query {
    find: String,
    replace: String,
    case: bool,
    regexp: bool,
    word: bool,
}

pub struct Panel {
    kind: Kind,
    element: HtmlElement,
    query: Query,
    /// The text and query that the matches are for.
    searched: Option<(u64, Query)>,
}

impl Panel {
    fn field(&self, name: &str) -> Option<HtmlInputElement> {
        self.element.query_selector(&format!("input[name={name}]")).ok()??.dyn_into().ok()
    }

    fn read_query(&self) -> Query {
        let value = |name| self.field(name).map_or(String::new(), |field| field.value());
        let checked = |name| self.field(name).is_some_and(|field| field.checked());
        Query {
            find: value("find"),
            replace: value("replace-with"),
            case: checked("case"),
            regexp: checked("regexp"),
            word: checked("word"),
        }
    }
}

impl State {
    pub(super) fn stale_matches(&mut self) {
        if let Some(panel) = &mut self.panel {
            panel.searched = None;
        }
    }

    /// Bring the matches up to date with the text and the find bar.
    pub(super) fn find_matches(&mut self) {
        let revision = self.editor.revision();
        let Some(panel) = self.panel.as_mut().filter(|panel| panel.kind == Kind::Find) else {
            self.matches.clear();
            return;
        };
        let current = Some((revision, panel.query.clone()));
        if panel.searched == current {
            return;
        }
        panel.searched = current;
        let query = &panel.query;
        let text = self.editor.text().as_str();
        let found = if query.regexp {
            find_regexp(text, query)
        } else {
            let replacement = unescape(&query.replace);
            let found = find(text, &unescape(&query.find), query.case, query.word);
            Some(found.into_iter().map(|(from, to)| Match { from, to, replacement: replacement.clone() }).collect())
        };
        if let Some(field) = panel.field("find") {
            let _ = field.set_attribute("aria-invalid", if found.is_none() { "true" } else { "false" });
        }
        self.matches = found.unwrap_or_default();
        if let Ok(Some(count)) = panel.element.query_selector(".rn-count") {
            let label = match self.matches.len() {
                _ if query.find.is_empty() => String::new(),
                0 => "No matches".into(),
                1 => "1 match".into(),
                n => format!("{n} matches"),
            };
            count.set_text_content(Some(&label));
        }
    }
}

/// `None` if the pattern is not a valid one. Uses the browser's regular
/// expressions, which is what people know, and costs the app nothing.
fn find_regexp(text: &str, query: &Query) -> Option<Vec<Match>> {
    if query.find.is_empty() {
        return Some(Vec::new());
    }
    let flags = if query.case { "gmu" } else { "gimu" };
    let constructor: js_sys::Function =
        js_sys::Reflect::get(&js_sys::global(), &"RegExp".into()).ok()?.dyn_into().ok()?;
    let arguments = js_sys::Array::of2(&query.find.as_str().into(), &flags.into());
    let regexp: js_sys::RegExp = js_sys::Reflect::construct(&constructor, &arguments).ok()?.unchecked_into();
    // Not `RegExp::exec`, which would copy the note for every match.
    let exec: js_sys::Function = js_sys::Reflect::get(&regexp, &"exec".into()).ok()?.dyn_into().ok()?;
    let source = JsValue::from_str(text);
    let mut found = Vec::new();
    // Where the last match began, in both kinds of offset.
    let (mut units, mut bytes) = (0u32, 0usize);
    while let Ok(result) = exec.call1(&regexp, &source).and_then(|result| result.dyn_into::<js_sys::Array>()) {
        let index = js_sys::Reflect::get(&result, &"index".into()).ok()?.as_f64()? as u32;
        let matched = result.get(0).as_string().unwrap_or_default();
        if matched.is_empty() {
            regexp.set_last_index(index + 1);
            continue;
        }
        for c in text[bytes..].chars() {
            if units >= index {
                break;
            }
            units += c.len_utf16() as u32;
            bytes += c.len_utf8();
        }
        let (from, to) = (bytes, bytes + matched.len());
        if !query.word || is_whole_word(text, from, to) {
            let group = |n: u32| (n < result.length()).then(|| result.get(n).as_string().unwrap_or_default());
            found.push(Match { from, to, replacement: expand(&unescape(&query.replace), group) });
        }
    }
    Some(found)
}

/// Fill in `$1` for the first group, `$&` for the match and `$$` for `$`.
fn expand(template: &str, group: impl Fn(u32) -> Option<String>) -> String {
    let mut out = String::new();
    let mut rest = template;
    while let Some(at) = rest.find('$') {
        out.push_str(&rest[..at]);
        rest = &rest[at + 1..];
        let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
        // `$12` is group 1 and then a 2 if there are fewer than twelve.
        let number = (1..=digits)
            .rev()
            .find_map(|len| Some((len, rest[..len].parse().ok().filter(|n| *n > 0).and_then(&group)?)));
        if let Some((len, text)) = number {
            out.push_str(&text);
            rest = &rest[len..];
        } else if let Some(after) = rest.strip_prefix('&') {
            out.push_str(&group(0).unwrap_or_default());
            rest = after;
        } else {
            out.push('$');
            rest = rest.strip_prefix('$').unwrap_or(rest);
        }
    }
    out + rest
}

impl View {
    pub(super) fn listen_panel(self: &Rc<Self>, listeners: &mut Vec<Listener>) {
        for name in ["input", "change"] {
            let weak = Rc::downgrade(self);
            listeners.push(Listener::new(&self.dom.root, name, move |event: web_sys::Event| {
                if let (Some(view), true) = (weak.upgrade(), closest(&event, ".rn-panel").is_some()) {
                    view.act(Scroll::Stay, |state| {
                        if let Some(panel) = &mut state.panel {
                            panel.query = panel.read_query();
                        }
                    });
                }
            }));
        }
        let weak = Rc::downgrade(self);
        listeners.push(Listener::new(&self.dom.root, "click", move |event: MouseEvent| {
            if let (Some(view), Some(button)) = (weak.upgrade(), closest(&event, ".rn-panel button")) {
                view.panel_action(&button.get_attribute("name").unwrap_or_default());
            }
        }));
        let weak = Rc::downgrade(self);
        listeners.push(Listener::new(&self.dom.root, "keydown", move |event: KeyboardEvent| {
            let Some(view) = weak.upgrade() else { return };
            let Some(target) = closest(&event, ".rn-panel input, .rn-panel button") else { return };
            if event.is_composing() || event.key_code() == 229 {
                return;
            }
            let modifier = if view.mac { event.meta_key() } else { event.ctrl_key() };
            let in_field = target.class_list().contains("rn-field");
            let action = match (event.key().to_lowercase().as_str(), modifier) {
                ("escape", _) => "close",
                ("enter", false) if in_field => match target.get_attribute("name").as_deref() {
                    Some("replace-with") => "replace",
                    Some("line") => "go",
                    _ if event.shift_key() => "previous",
                    _ => "next",
                },
                ("f", true) => return if in_field { event.prevent_default() },
                ("g", true) | ("f3", _) if event.shift_key() => "previous",
                ("g", true) | ("f3", _) => "next",
                _ => return,
            };
            event.prevent_default();
            view.panel_action(action);
        }));
    }

    fn panel_action(self: &Rc<Self>, action: &str) {
        match action {
            "close" => self.close_panel(),
            "next" => self.next_match(true),
            "previous" => self.next_match(false),
            "all" => {
                self.act(Scroll::ToCursor, |state| state.editor.select_matches(&state.matches));
                self.focus();
            }
            "replace" => {
                self.act(Scroll::ToCursor, |state| {
                    if state.editor.replace_match(&state.matches) {
                        state.find_matches();
                    }
                    state.editor.select_match(&state.matches, true);
                });
                self.announce_match();
            }
            "replace-all" => {
                let count = self.state.borrow().matches.len();
                self.act(Scroll::Stay, |state| state.editor.replace_all(&state.matches));
                self.announce(&format!("{count} replaced"));
            }
            "go" => {
                let line = self.state.borrow().panel.as_ref().and_then(|p| p.field("line")).map(|f| f.value());
                if self.act(Scroll::ToCursor, |state| state.editor.go_to_line(&line.unwrap_or_default())) {
                    self.close_panel();
                }
            }
            _ => {}
        }
    }

    /// Without the find bar, this opens it.
    pub(super) fn next_match(self: &Rc<Self>, forward: bool) {
        let ready = self.state.borrow().panel.as_ref().is_some_and(|p| p.kind == Kind::Find && !p.query.find.is_empty());
        if ready {
            self.act(Scroll::ToCursor, |state| {
                state.close_popup();
                state.editor.select_match(&state.matches, forward)
            });
            self.announce_match();
        } else {
            self.open_panel(Kind::Find);
        }
    }

    /// Say which match is selected, since the keyboard is still in the find
    /// bar.
    fn announce_match(&self) {
        let message = {
            let state = self.state.borrow();
            let (text, main) = (state.editor.text(), state.editor.selection().main());
            let index = state.matches.iter().position(|m| (m.from, m.to) == (main.from(), main.to()));
            index.map(|index| {
                let line = text.line_at(main.from());
                format!("Match {} of {}, line {}: {}", index + 1, state.matches.len(), line + 1, text.line(line))
            })
        };
        self.announce(&message.unwrap_or_else(|| "No matches".into()));
    }

    pub(super) fn open_panel(self: &Rc<Self>, kind: Kind) {
        let field = self.act(Scroll::Stay, |state| {
            state.close_popup();
            let main = state.editor.selection().main();
            let selected = state.editor.text().slice(main.from(), main.to()).to_owned();
            let is_open = state.panel.as_ref().is_some_and(|panel| panel.kind == kind);
            if !is_open {
                if let Some(panel) = state.panel.take() {
                    panel.element.remove();
                }
                let element: HtmlElement = element("div", "rn-panel");
                element.set_inner_html(if kind == Kind::Find { FIND } else { GO_TO_LINE });
                let _ = self.dom.root.append_child(&element);
                state.panel = Some(Panel { kind, element, query: Query::default(), searched: None });
            }
            let panel = state.panel.as_mut()?;
            if kind == Kind::GoToLine {
                let field = panel.field("line")?;
                field.set_value(&(state.editor.text().line_at(main.head) + 1).to_string());
                return Some(field);
            }
            let field = panel.field("find")?;
            if !selected.is_empty() && selected.len() <= MAX_QUERY && !selected.contains('\n') {
                field.set_value(&if panel.field("regexp")?.checked() { selected } else { selected.replace('\\', "\\\\") });
            }
            panel.query = panel.read_query();
            Some(field)
        });
        if let Some(field) = field {
            let _ = field.focus();
            field.select();
        }
    }

    pub(super) fn close_panel(&self) {
        // Taking away a focused field reports back that it lost the focus, so
        // nothing may be borrowed then.
        let panel = self.state.borrow_mut().panel.take();
        let Some(panel) = panel else { return };
        let had_focus = focused_element().is_some_and(|focused: Element| panel.element.contains(Some(&focused)));
        if had_focus {
            self.focus();
        }
        panel.element.remove();
        self.act(Scroll::Stay, |_| {});
    }
}

#[cfg(test)]
mod tests {
    use super::expand;

    #[test]
    fn groups_in_a_replacement() {
        let group = |n: u32| ["whole", "one"].get(n as usize).map(|s| s.to_string());
        assert_eq!(expand("a$1b$&c$$d", group), "aonebwholec$d");
        assert_eq!(expand("$12 $5 $", group), "one2 $5 $");
    }
}
