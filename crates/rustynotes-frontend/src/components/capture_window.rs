//! The small window that quick capture opens over any app. What is typed goes
//! at the end of a note, with what came along from that app.

use gloo_storage::{LocalStorage as Stored, Storage};
use leptos::html;
use leptos::prelude::*;
use leptos::task::spawn_local;
use rustynotes_common::clip::{Clip, Link};
use rustynotes_common::inbox::Target;
use rustynotes_common::{Access, CaptureInfo};
use wasm_bindgen::JsCast;
use web_sys::{ClipboardEvent, KeyboardEvent};

use super::capture_picker::CapturePicker;
use super::editor::pictures;
use super::icon::{Icon, IconName};
use crate::capture::short_path;
use crate::{inbox, tauri_ipc};

/// Hold what wasn't saved yet, also when the app quits.
const DRAFT: &str = "rustynotes:capture";
const CLIPS: &str = "rustynotes:capture-clips";

/// The date and time here, as in `2026-12-29 15:06`.
fn now() -> String {
    let now = js_sys::Date::new_0();
    format!(
        "{}-{:02}-{:02} {:02}:{:02}",
        now.get_full_year(),
        now.get_month() + 1,
        now.get_date(),
        now.get_hours(),
        now.get_minutes(),
    )
}

#[component]
pub fn CaptureWindow() -> impl IntoView {
    let text = RwSignal::new(Stored::get::<String>(DRAFT).unwrap_or_default());
    let info = RwSignal::new(CaptureInfo::default());
    let error = RwSignal::new(String::new());
    let saving = RwSignal::new(false);
    let field = NodeRef::<html::Textarea>::new();
    let clips = RwSignal::new(Stored::get::<Vec<Clip>>(CLIPS).unwrap_or_default());
    // The page in the browser in front, to offer it.
    let page = RwSignal::new(Option::<Link>::None);
    let is_picking = RwSignal::new(false);
    let mac = tauri_ipc::is_mac();

    let look = move || {
        spawn_local(async move {
            match tauri_ipc::capture_info().await {
                Ok(now) => info.set(now),
                Err(e) => error.set(e),
            }
        });
    };

    let write = move |now: String| {
        let _ = Stored::set(DRAFT, &now);
        text.set(now);
    };

    let change_clips = move |change: &dyn Fn(&mut Vec<Clip>)| {
        clips.update(|clips| change(clips));
        let _ = clips.with_untracked(|clips| Stored::set(CLIPS, clips));
    };
    let add = move |new: Vec<Clip>| {
        change_clips(&|clips| {
            for clip in &new {
                // The same text can still be selected.
                if !clips.contains(clip) {
                    clips.push(clip.clone());
                }
            }
        });
    };
    let remove = move |clip: &Clip| {
        change_clips(&|clips| clips.retain(|other| other != clip));
        if let Some(picture) = &clip.picture {
            tauri_ipc::forget_capture_picture(picture.path.clone());
        }
    };
    let focus = move || {
        if let Some(field) = field.get_untracked() {
            let _ = field.focus();
        }
    };
    let is_blank = move || text.with(|text| text.trim().is_empty()) && clips.with(Vec::is_empty);
    let add_page = move || {
        if let Some(link) = page.get_untracked() {
            page.set(None);
            add(vec![Clip { link: Some(link), added: true, ..Default::default() }]);
        }
        focus();
    };
    let clear_unasked = move || {
        // What came by itself doesn't have to be cleared away by hand.
        if text.with_untracked(|text| text.trim().is_empty()) {
            let unasked = clips.with_untracked(|clips| clips.iter().filter(|clip| !clip.added).cloned().collect::<Vec<_>>());
            unasked.iter().for_each(remove);
        }
    };
    let close = move || {
        clear_unasked();
        tauri_ipc::hide_capture();
    };
    let pick = move || {
        if !untrack(is_blank) {
            error.set(String::new());
            is_picking.set(true);
        }
    };
    let stop_picking = move || {
        is_picking.set(false);
        error.set(String::new());
        request_animation_frame(focus);
    };

    let save = move |to: Option<Target>| {
        let note = text.get_untracked();
        if saving.get_untracked() {
            return;
        }
        if untrack(is_blank) {
            tauri_ipc::hide_capture();
            return;
        }
        let kept = clips.get_untracked();
        saving.set(true);
        spawn_local(async move {
            match tauri_ipc::save_capture(&note, &kept, &now(), to.as_ref()).await {
                Ok(()) => {
                    if let Some(to) = &to {
                        inbox::remember_target(to);
                    }
                    write(String::new());
                    // More can have come in the meantime.
                    change_clips(&|clips| clips.retain(|clip| !kept.contains(clip)));
                    is_picking.set(false);
                    error.set(String::new());
                    tauri_ipc::hide_capture();
                }
                Err(e) => {
                    error.set(e);
                    look();
                }
            }
            saving.set(false);
        });
    };

    tauri_ipc::listen_grabbed("capture-shown", move |grabbed| {
        error.set(String::new());
        is_picking.set(false);
        add(grabbed.clips);
        page.set(grabbed.page.filter(|page| clips.with_untracked(|clips| clips.iter().all(|clip| clip.link.as_ref() != Some(page)))));
        look();
        request_animation_frame(focus);
    });
    tauri_ipc::listen_window_event("capture-dismissed", clear_unasked);
    tauri_ipc::listen_grabbed("capture-added", move |grabbed| add(grabbed.clips));
    tauri_ipc::listen_config_changed(move |config| {
        crate::theme::apply_config(&config);
        look();
    });

    // Show the window once it has its theme.
    Effect::new(move |_| {
        spawn_local(async move {
            match tauri_ipc::get_config().await {
                Ok(config) => crate::theme::apply_config(&config),
                Err(e) => web_sys::console::error_1(&format!("get_config: {e}").into()),
            }
            let pictures = clips.with_untracked(|clips| clips.iter().filter_map(|clip| Some(clip.picture.as_ref()?.path.clone())).collect());
            if let Err(e) = tauri_ipc::capture_ready(pictures).await {
                web_sys::console::error_1(&format!("capture_ready: {e}").into());
            }
        });
    });

    let on_key = move |ev: KeyboardEvent| {
        if ev.is_composing() || ev.key_code() == 229 {
            return;
        }
        // On a button it presses that.
        if ev.key() == "Enter" && ev.target().is_some_and(|target| target.has_type::<web_sys::HtmlButtonElement>()) {
            return;
        }
        let command = if mac { ev.meta_key() } else { ev.ctrl_key() };
        match ev.key().as_str() {
            "Escape" => {
                ev.prevent_default();
                close();
            }
            "l" if command && !ev.shift_key() && !ev.alt_key() => {
                ev.prevent_default();
                add_page();
            }
            "Enter" if command => {
                ev.prevent_default();
                pick();
            }
            "Enter" if !ev.shift_key() && !ev.alt_key() => {
                ev.prevent_default();
                if !ev.repeat() {
                    save(None);
                }
            }
            _ => {}
        }
    };
    let on_paste = move |ev: web_sys::Event| {
        let ev: ClipboardEvent = ev.unchecked_into();
        let Some((file, extension)) = ev.clipboard_data().and_then(|data| pictures::pasted(&data)) else { return };
        ev.prevent_default();
        spawn_local(async move {
            let picture = match pictures::read(&file).await {
                Ok(data) => tauri_ipc::add_capture_picture(extension, &data).await,
                Err(e) => Err(format!("{e:?}")),
            };
            match picture {
                Ok(picture) => add(vec![Clip { picture: Some(picture), added: true, ..Default::default() }]),
                Err(e) => error.set(format!("Could not add the picture: {e}")),
            }
        });
    };

    let place = move || info.with(|info| info.note.as_deref().map(short_path));

    let clip_card = move |clip: Clip| {
        let picture = clip.picture.as_ref().map(|picture| {
            let address = js_sys::encode_uri_component(&picture.path);
            view! { <img class="capture-clip-picture" src=format!("asset://localhost/{address}") alt="" /> }
        });
        let title = |link: &Link| if link.title.is_empty() { link.address.clone() } else { link.title.clone() };
        let (words, from) = match (&clip.picture, &clip.link) {
            (_, link) if !clip.text.trim().is_empty() => (clip.text.trim().to_owned(), link.as_ref().map(title)),
            (Some(picture), link) => {
                let name = if picture.name.is_empty() { "Picture" } else { &picture.name };
                (name.to_owned(), link.as_ref().map(title))
            }
            (None, Some(link)) => (title(link), Some(link.site().to_owned())),
            (None, None) => (String::new(), None),
        };
        let address = clip.link.as_ref().map(|link| link.address.clone());
        view! {
            <li class="capture-clip">
                {picture}
                <div class="capture-clip-body">
                    <div class="capture-clip-text">{words}</div>
                    {from.map(|from| view! { <div class="capture-clip-from" title=address>{from}</div> })}
                </div>
                <button
                    class="capture-clip-remove"
                    title="Leave this out"
                    aria-label="Leave this out"
                    on:click=move |_| {
                        remove(&clip);
                        focus();
                    }
                >
                    <Icon name=IconName::Close />
                </button>
            </li>
        }
    };
    let command = if mac { "\u{2318}" } else { "Ctrl+" };
    let needs_access = move || info.with(|info| info.selection == Access::Blocked);

    view! {
        <div class="capture" on:keydown=on_key on:paste=on_paste>
            // On a Mac, the window can be dragged here.
            <div class="capture-head">
                <span>"Quick capture"</span>
                <span class="capture-place" title=move || info.with(|info| info.note.clone())>{place}</span>
            </div>
            <Show
                when=move || is_picking.get()
                fallback=move || view! {
                    <textarea
                        node_ref=field
                        class="capture-text"
                        aria-label="Note to save"
                        placeholder=move || if clips.with(Vec::is_empty) { "What's on your mind?" } else { "Add a note, or just save it" }
                        readonly=saving
                        prop:value=text
                        on:input=move |ev| write(event_target_value(&ev))
                    />
                    <Show when=move || !clips.with(Vec::is_empty)>
                        <ul class="capture-clips" aria-label="What comes along">
                            <For each=move || clips.get() key=|clip| format!("{clip:?}") children=clip_card />
                        </ul>
                    </Show>
                    <Show when=move || page.with(Option::is_some)>
                        <button class="capture-page" title=move || page.with(|page| page.as_ref().map(|page| page.address.clone())) on:click=move |_| add_page()>
                            <Icon name=IconName::Plus />
                            <span>{move || page.with(|page| page.as_ref().map(|page| if page.title.is_empty() { page.address.clone() } else { page.title.clone() }))}</span>
                            <kbd>{format!("{command}L")}</kbd>
                        </button>
                    </Show>
                }
            >
                <CapturePicker
                    inbox=Signal::derive(move || info.with(|info| info.note.clone()))
                    error=error
                    choose=Callback::new(move |to| save(Some(to)))
                    cancel=Callback::new(move |()| stop_picking())
                />
            </Show>
            <div class="capture-foot">
                <Show
                    when=move || info.with(|info| info.note.is_some())
                    fallback=move || view! {
                        <button class="setting-btn" on:click=move |_| tauri_ipc::open_capture_settings()>
                            "Choose where to save"
                        </button>
                    }
                >
                    <span class="capture-error" role="alert">
                        {error}
                        <Show when=move || needs_access() && error.with(String::is_empty) && !is_picking.get()>
                            <button
                                class="capture-hint"
                                title="Start with what you have selected in the other app. macOS has to allow it once."
                                on:click=move |_| tauri_ipc::open_capture_settings()
                            >
                                "Include selection\u{2026}"
                            </button>
                        </Show>
                    </span>
                </Show>
                <Show
                    when=move || is_picking.get()
                    fallback=move || view! {
                        <span class="capture-keys"><kbd>"\u{21e7}\u{21a9}"</kbd>" New line"</span>
                        <span class="capture-keys"><kbd>"Esc"</kbd>" Close"</span>
                        <button class="setting-btn capture-to" disabled=is_blank on:click=move |_| pick()>
                            "Save to\u{2026} "<kbd>{format!("{command}\u{21a9}")}</kbd>
                        </button>
                        <button class="modal-btn primary" disabled=saving on:click=move |_| save(None)>"Save \u{21a9}"</button>
                    }
                >
                    <span class="capture-keys"><kbd>"\u{21a9}"</kbd>" Save there"</span>
                    <span class="capture-keys"><kbd>"\u{21e7}\u{21a9}"</kbd>" As a task"</span>
                    <span class="capture-keys"><kbd>"Esc"</kbd>" Back"</span>
                </Show>
            </div>
        </div>
    }
}
