//! The menu with everything that can be done in Rich, the bar with the most
//! used of it on a phone, and the small dialogs that some of it needs.

use leptos::html::Div;
use leptos::prelude::*;
use rustynotes_rich::options::{Choice, Group, GROUPS, TABLE_GROUP};
use rustynotes_rich::{html, Action, Align, Format, ListKind, Rich, TableEdit};
use wasm_bindgen::JsCast;
use web_sys::{Element, HtmlElement, KeyboardEvent, MouseEvent};

use super::export_menu::close_on_click_outside;
use super::icon::{Icon, IconName};
use crate::format::{self, Answer, Ask};
use crate::note_links;
use crate::shortcuts::Press;
use crate::state::{use_app_state, AppState};

const KEYS: &str = "\u{2318}/";

/// What a choice is called where several share a row.
fn short(action: Action) -> Option<&'static str> {
    Some(match action {
        Action::Heading(level) => ["H1", "H2", "H3", "H4", "H5", "H6"][usize::from(level.clamp(1, 6)) - 1],
        Action::Alert(alert) => alert.name(),
        Action::EditTable(TableEdit::Align(align)) => match align {
            Align::Left => "Align Left",
            Align::Center => "Center",
            _ => "Right",
        },
        _ => return None,
    })
}

/// Shows what it does to text.
fn sample(action: Action) -> &'static str {
    match action {
        Action::Format(Format::Strong) => "sample-bold",
        Action::Format(Format::Emphasis) => "sample-italic",
        Action::Format(Format::Strike) => "sample-strike",
        Action::Format(Format::Code) => "sample-code",
        _ => "",
    }
}

fn asks(state: &AppState, f: impl Fn(&crate::state::OnScreen) -> bool) -> bool {
    state.format.moved.track();
    state.editor.get_value().is_some_and(|editor| f(&editor))
}

#[component]
fn Item(choice: &'static Choice) -> impl IntoView {
    let state = use_app_state();
    let action = choice.action;
    let can = Memo::new(move |_| asks(&state, |editor| (editor.can)(action)));
    let is_on = Memo::new(move |_| asks(&state, |editor| (editor.is_on)(action)));
    let has_state = Rich::has_state(action);
    let short = short(action);
    let title = short.map(|_| if choice.keys.is_empty() { choice.name.to_owned() } else { format!("{} ({})", choice.name, choice.keys) });
    view! {
        <button
            class=format!("{} {}", if short.is_some() { "format-chip" } else { "overflow-item" }, sample(action))
            class:on=move || has_state && is_on.get()
            type="button"
            tabindex="-1"
            role=if has_state { "menuitemcheckbox" } else { "menuitem" }
            aria-checked=move || has_state.then(|| is_on.get().to_string())
            aria-disabled=move || (!can.get()).then_some("true")
            aria-label=choice.name
            aria-keyshortcuts=(!choice.keys.is_empty()).then(|| spelled(choice.keys))
            title=title
            data-name=choice.name
            on:click=move |_| {
                if can.get_untracked() {
                    format::close_menu(&state);
                    format::run(&state, action);
                }
            }
        >
            <span>{short.unwrap_or(choice.name)}</span>
            {short.is_none().then(|| view! {
                <span class="overflow-keys" aria-hidden="true">
                    {move || (has_state && is_on.get()).then(|| view! { <Icon name=IconName::Check /> })}
                    {choice.keys}
                </span>
            })}
        </button>
    }
}

/// Keys as `aria-keyshortcuts` has them.
fn spelled(keys: &str) -> String {
    let press = Press::parse(keys);
    let parts = [(press.control, "Control"), (press.option, "Alt"), (press.shift, "Shift"), (press.command, "Meta")];
    let mut parts: Vec<&str> = parts.into_iter().filter_map(|(is_held, name)| is_held.then_some(name)).collect();
    parts.push(&press.key);
    parts.join("+")
}

fn active() -> Option<Element> {
    document().active_element()
}

/// The elements in `wrapper` that the keyboard can go to.
fn stops(wrapper: &Element, selector: &str) -> Vec<HtmlElement> {
    let Ok(found) = wrapper.query_selector_all(selector) else { return Vec::new() };
    (0..found.length()).filter_map(|i| found.item(i)?.dyn_into().ok()).collect()
}

/// The choices, in groups. `focus` is whether it takes the keyboard.
#[component]
fn Panel(focus: bool) -> impl IntoView {
    let state = use_app_state();
    let panel = NodeRef::<Div>::new();
    let in_table = Memo::new(move |_| asks(&state, |editor| (editor.in_table)()));
    Effect::new(move |_| {
        if let Some(first) = panel.get().filter(|_| focus).and_then(|panel| stops(&panel, "button").into_iter().next()) {
            let _ = first.focus();
        }
    });
    let on_blur = window_event_listener_untyped("blur", move |_| state.format.menu.set(None));
    on_cleanup(move || on_blur.remove());

    let on_key = move |event: KeyboardEvent| {
        // Nothing here is for the window behind.
        event.stop_propagation();
        if event.meta_key() || event.ctrl_key() || event.alt_key() {
            if event.key() == "/" {
                event.prevent_default();
                format::close_menu(&state);
            }
            return;
        }
        let Some(panel) = panel.get_untracked() else { return };
        let items = stops(&panel, "button");
        let at = active().and_then(|active| items.iter().position(|item| **item == active));
        let last = items.len().saturating_sub(1);
        let to = match event.key().as_str() {
            "Escape" | "Tab" => {
                event.prevent_default();
                return format::close_menu(&state);
            }
            "ArrowDown" | "ArrowRight" => at.map_or(0, |at| if at == last { 0 } else { at + 1 }),
            "ArrowUp" | "ArrowLeft" => at.map_or(last, |at| at.checked_sub(1).unwrap_or(last)),
            "Home" => 0,
            "End" => last,
            // Return and Space press the button.
            key if key.chars().count() == 1 && key != " " => {
                let letter = key.to_lowercase();
                let starts = |item: &HtmlElement| item.get_attribute("data-name").is_some_and(|name| name.to_lowercase().starts_with(&letter));
                let from = at.map_or(0, |at| at + 1);
                match (from..items.len()).chain(0..from.min(items.len())).find(|at| starts(&items[*at])) {
                    Some(to) => to,
                    None => return,
                }
            }
            _ => return,
        };
        event.prevent_default();
        if let Some(item) = items.get(to) {
            let _ = item.focus();
        }
    };

    let group = move |group: &'static Group| {
        let (chips, rows): (Vec<_>, Vec<_>) = group.choices.iter().partition(|choice| short(choice.action).is_some());
        let rows = rows.into_iter().map(|choice| view! { <Item choice /> }).collect_view();
        let chips = (!chips.is_empty()).then(|| view! {
            <div class="format-chips">{chips.into_iter().map(|choice| view! { <Item choice /> }).collect_view()}</div>
        });
        view! {
            <div class="format-group" role="group" aria-label=group.title>
                <div class="overflow-label" aria-hidden="true">{group.title}</div>
                {rows}
                {chips}
            </div>
        }
    };
    view! {
        <div
            class="overflow-menu format-menu"
            role="menu"
            aria-label="Format"
            node_ref=panel
            // The keyboard and what is selected stay, and the window too.
            on:mousedown=|event: MouseEvent| { event.prevent_default(); event.stop_propagation() }
            on:dblclick=|event: MouseEvent| event.stop_propagation()
            on:keydown=on_key
        >
            {GROUPS.iter().filter(|group| group.title != TABLE_GROUP).map(group).collect_view()}
            {move || in_table.get().then(|| GROUPS.iter().filter(|group| group.title == TABLE_GROUP).map(group).collect_view())}
        </div>
    }
}

/// The button that opens the menu, in the bar at the top of a window or at the
/// bottom of a phone.
#[component]
pub fn FormatMenu() -> impl IntoView {
    let state = use_app_state();
    let menu = state.format.menu;
    let wrapper = NodeRef::<Div>::new();
    let is_rich = Memo::new(move |_| format::is_rich(&state));
    let outside = window_event_listener_untyped("mousedown", move |event| {
        let target = event.target().and_then(|target| target.dyn_into::<web_sys::Node>().ok());
        if menu.get_untracked().is_some() && !wrapper.get_untracked().is_some_and(|wrapper| wrapper.contains(target.as_ref())) {
            menu.set(None);
        }
    });
    // Before the note gets them, which has the keyboard if the mouse opened it.
    let typed = super::editor::dom::Listener::capture(&document(), "keydown", move |event: KeyboardEvent| {
        let in_menu = || wrapper.get_untracked().is_some_and(|wrapper| wrapper.contains(active().as_deref()));
        if menu.get_untracked().is_none() || in_menu() || ["Shift", "Meta", "Control", "Alt"].contains(&event.key().as_str()) {
            return;
        }
        match event.key().as_str() {
            "Escape" => {
                event.prevent_default();
                event.stop_propagation();
                menu.set(None);
            }
            "ArrowDown" | "ArrowUp" if !event.shift_key() && !event.alt_key() => {
                event.prevent_default();
                event.stop_propagation();
                let items = wrapper.get_untracked().map(|wrapper| stops(&wrapper, ".format-menu button")).unwrap_or_default();
                let item = if event.key() == "ArrowDown" { items.first() } else { items.last() };
                let _ = item.map(|item| item.focus());
            }
            // The button itself is pressed with these.
            "Enter" | " " if active().is_some_and(|active| active.has_attribute("data-format-button")) => {}
            _ => menu.set(None),
        }
    });
    let typed = StoredValue::new_local(Some(typed));
    on_cleanup(move || {
        outside.remove();
        typed.set_value(None);
    });
    view! {
        <div class="overflow-menu-wrapper format-wrapper" node_ref=wrapper>
            <button
                class="toolbar-icon-btn"
                class:active=move || menu.get().is_some()
                type="button"
                data-format-button=""
                title=move || if is_rich.get() { format!("Format ({KEYS})") } else { "Formatting is for Rich".to_owned() }
                aria-label="Format"
                aria-haspopup="menu"
                aria-expanded=move || menu.get().is_some().to_string()
                aria-disabled=move || (!is_rich.get()).then_some("true")
                on:mousedown=|event| event.prevent_default()
                // Without a mouse there are no clicks to count.
                on:click=move |event| format::toggle_menu(&state, event.detail() == 0)
            >
                <Icon name=IconName::Letters />
            </button>
            {move || menu.get().map(|focus| view! { <Panel focus /> })}
        </div>
    }
}

/// What is in the bar on a phone, besides the menu.
const BAR: &[(Action, &str, IconName)] = &[
    (Action::Format(Format::Strong), "Bold", IconName::Bold),
    (Action::Format(Format::Emphasis), "Italic", IconName::Italic),
    (Action::List(ListKind::Tasks), "Task List", IconName::ListTodo),
    (Action::List(ListKind::Bullets), "Bulleted List", IconName::List),
    (Action::List(ListKind::Numbers), "Numbered List", IconName::ListOrdered),
    (Action::Outdent, "Outdent List Item", IconName::Outdent),
    (Action::Indent, "Indent List Item", IconName::Indent),
    (Action::Link, "Link", IconName::Link),
    (Action::Picture, "Picture", IconName::Image),
    (Action::Quote, "Quote", IconName::Quote),
    (Action::Format(Format::Strike), "Strikethrough", IconName::Strike),
    (Action::Format(Format::Code), "Code", IconName::Code),
    (Action::Table, "Table", IconName::Table),
];

/// The bar at the bottom of a note on a phone.
#[component]
pub fn FormatBar() -> impl IntoView {
    let state = use_app_state();
    let is_rich = Memo::new(move |_| format::is_rich(&state));
    let press = move |keys: &'static str| {
        if let Some(editor) = state.editor.get_value() {
            (editor.press)(&Press::parse(keys));
        }
    };
    let button = move |&(action, name, icon): &(Action, &'static str, IconName)| {
        let can = Memo::new(move |_| asks(&state, |editor| (editor.can)(action)));
        let is_on = Memo::new(move |_| asks(&state, |editor| (editor.is_on)(action)));
        let has_state = Rich::has_state(action);
        view! {
            <button
                type="button"
                class="toolbar-icon-btn"
                class:active=move || is_on.get()
                aria-label=name
                aria-pressed=move || has_state.then(|| is_on.get().to_string())
                aria-disabled=move || (!can.get()).then_some("true")
                on:mousedown=|event| event.prevent_default()
                on:click=move |_| if can.get_untracked() { format::run(&state, action) }
            >
                <Icon name=icon />
            </button>
        }
    };
    let step = move |name: &'static str, keys: &'static str, icon: IconName| view! {
        <button type="button" class="toolbar-icon-btn" aria-label=name on:mousedown=|event| event.prevent_default() on:click=move |_| press(keys)>
            <Icon name=icon />
        </button>
    };
    view! {
        <Show when=move || is_rich.get()>
            <div class="format-bar" role="toolbar" aria-label="Formatting">
                <FormatMenu />
                <div class="format-bar-rest">
                    {BAR.iter().map(button).collect_view()}
                    {step("Undo", "\u{2318}Z", IconName::Undo)}
                    {step("Redo", "\u{21e7}\u{2318}Z", IconName::Redo)}
                </div>
            </div>
        </Show>
    }
}

/// Asks for what the editor needs to know, beside the cursor.
#[component]
pub fn FormatAsk() -> impl IntoView {
    let ask = use_app_state().format.ask;
    move || ask.get().map(|(ask, at)| view! { <AskDialog ask at /> })
}

#[component]
fn AskDialog(ask: Ask, at: (f64, f64, f64)) -> impl IntoView {
    let state = use_app_state();
    let wrapper = NodeRef::<Div>::new();
    let open = RwSignal::new(true);
    close_on_click_outside(open, wrapper);
    Effect::new(move |_| {
        if !open.get() {
            state.format.ask.set(None);
        }
    });
    let on_blur = window_event_listener_untyped("resize", move |_| open.set(false));
    on_cleanup(move || on_blur.remove());

    let (text, value, is_new) = match &ask {
        Ask::Link { text, address, is_new } => (text.clone(), address.clone(), *is_new),
        Ask::Language(language) => (None, language.clone(), true),
    };
    let is_link = matches!(ask, Ask::Link { .. });
    let asks_text = text.is_some();
    let (text, value) = (RwSignal::new(text.unwrap_or_default()), RwSignal::new(value));
    Effect::new(move |_| {
        let Some(first) = wrapper.get().and_then(|wrapper| stops(&wrapper, "[data-first]").into_iter().next()) else { return };
        let _ = first.focus();
        if let Some(input) = first.dyn_ref::<web_sys::HtmlInputElement>() {
            input.select();
        }
    });
    let close = move || {
        state.format.ask.set(None);
        format::back_to_note(&state);
    };
    let answer = move |answer: Answer| {
        close();
        if let Some(editor) = state.editor.get_value() {
            (editor.answer)(answer);
        }
    };
    let save = move || {
        let value = value.get_untracked();
        answer(if is_link { Answer::Link { text: text.get_untracked(), address: value } } else { Answer::Language(value) });
    };
    let on_key = move |event: KeyboardEvent| {
        event.stop_propagation();
        // An input method is at work.
        if event.is_composing() || event.key_code() == 229 {
            return;
        }
        let on_button = active().is_some_and(|active| active.tag_name() == "BUTTON");
        match event.key().as_str() {
            "Escape" => {
                event.prevent_default();
                close();
            }
            "Enter" if !on_button => {
                event.prevent_default();
                save();
            }
            "Tab" => {
                event.prevent_default();
                let items = wrapper.get_untracked().map(|wrapper| stops(&wrapper, "input, button")).unwrap_or_default();
                let at = active().and_then(|active| items.iter().position(|item| **item == active)).unwrap_or(0);
                let step = if event.shift_key() { items.len() - 1 } else { 1 };
                if let Some(item) = items.get((at + step) % items.len().max(1)) {
                    let _ = item.focus();
                }
            }
            _ => {}
        }
    };
    // Above the cursor if there is no room below it.
    let height = window().inner_height().ok().and_then(|height| height.as_f64()).unwrap_or_default();
    let (left, top, bottom) = at;
    let below = bottom + 190.0 < height;
    let label = if !is_link { "Code language" } else if is_new { "Add a link" } else { "Edit link" };
    let field = move |label: &'static str, value: RwSignal<String>, is_first: bool, mode: &'static str, hint: &'static str| view! {
        <label>
            <span>{label}</span>
            <input
                type="text"
                inputmode=mode
                data-first=is_first.then_some("")
                prop:value=value
                placeholder=hint
                autocomplete="off"
                autocapitalize="off"
                spellcheck="false"
                enterkeyhint="done"
                on:input=move |event| value.set(event_target_value(&event))
            />
        </label>
    };
    view! {
        <div
            class="overflow-menu format-ask"
            role="dialog"
            aria-label=label
            node_ref=wrapper
            style:left=format!("max(8px, min({left:.0}px, calc(100vw - 348px)))")
            style:top=if below { format!("{:.0}px", bottom + 6.0) } else { "auto".to_owned() }
            style:bottom=if below { "auto".to_owned() } else { format!("{:.0}px", (height - top + 6.0).max(8.0)) }
            on:keydown=on_key
        >
            {is_link.then(|| view! {
                {asks_text.then(|| field("Text", text, is_new && text.with_untracked(String::is_empty), "text", ""))}
                {field("Address", value, !(asks_text && is_new && text.with_untracked(String::is_empty)), "url", "example.com")}
            })}
            {(!is_link).then(|| field("Language", value, true, "text", "rust, python, mermaid\u{2026}"))}
            <div class="modal-actions">
                {(is_link && !is_new).then(|| view! {
                    <button type="button" class="modal-btn" on:click=move |_| answer(Answer::Unlink)>"Remove Link"</button>
                    <button
                        type="button"
                        class="modal-btn"
                        on:click=move |_| {
                            let address = rustynotes_rich::complete_address(&value.get_untracked());
                            close();
                            if html::is_safe(&address) {
                                note_links::follow(&state, address, false);
                            }
                        }
                    >"Open"</button>
                })}
                <button type="button" class="modal-btn primary" on:click=move |_| save()>{if is_new && is_link { "Add" } else { "Save" }}</button>
            </div>
        </div>
    }
}
