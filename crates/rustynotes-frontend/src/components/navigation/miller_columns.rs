use leptos::html;
use leptos::prelude::*;
use rustynotes_common::FileNode;
use wasm_bindgen::prelude::*;
use web_sys::{HtmlElement, KeyboardEvent};

use super::sidebar::filter_md_entries;
use crate::components::icon::{Icon, IconName};
use crate::save;
use crate::state::use_app_state;

/// Schedule a callback on the next animation frame.
fn request_animation_frame(f: impl FnOnce() + 'static) {
    let closure = Closure::once_into_js(f);
    if let Some(window) = web_sys::window() {
        let _ = window.request_animation_frame(closure.unchecked_ref());
    }
}

/// The paths of the folders that lead to `file`, outermost first.
/// `None` when the file is not in the tree.
fn folders_to(tree: &[FileNode], file: &str) -> Option<Vec<String>> {
    tree.iter().find_map(|entry| {
        if !entry.is_dir {
            return (entry.path == file).then(Vec::new);
        }
        let mut folders = folders_to(entry.children.as_deref()?, file)?;
        folders.insert(0, entry.path.clone());
        Some(folders)
    })
}

/// What is inside the last of the `open` folders, or the top level when none is open.
fn entries_in(tree: &[FileNode], open: &[String]) -> Vec<FileNode> {
    match open.split_first() {
        None => tree.to_vec(),
        Some((first, rest)) => tree
            .iter()
            .find(|e| &e.path == first)
            .and_then(|e| e.children.as_deref())
            .map(|children| entries_in(children, rest))
            .unwrap_or_default(),
    }
}

/// Focus the open folder in column `index`, or its first row.
fn focus_column(panel: NodeRef<html::Div>, index: usize) {
    let Some(column) = panel
        .get_untracked()
        .and_then(|p| p.query_selector_all(".miller-column").ok())
        .and_then(|cols| cols.item(index as u32))
    else {
        return;
    };
    let column: web_sys::Element = column.unchecked_into();
    let find = |selector: &str| column.query_selector(selector).ok().flatten();
    if let Some(row) = find(".miller-item.open").or_else(|| find(".miller-item")) {
        let _ = row.unchecked_into::<HtmlElement>().focus();
    }
}

/// One column: the contents of the last folder in `folders`.
#[component]
fn Column(
    folders: Vec<String>,
    tree: Memo<Vec<FileNode>>,
    open: RwSignal<Vec<String>>,
    panel: NodeRef<html::Div>,
) -> impl IntoView {
    let state = use_app_state();
    let current_folder = state.current_folder;
    let active_file_path = state.active_file_path;
    let state = StoredValue::new(state);

    let index = folders.len();
    let folder = folders.last().cloned();
    let title = move || {
        let path = folder.clone().or_else(|| current_folder.get()).unwrap_or_default();
        path.rsplit(['/', '\\']).next().unwrap_or_default().to_string()
    };
    let label = title.clone();
    let heading = if index == 0 {
        view! { <div class="miller-heading"><span class="name">{title}</span></div> }.into_any()
    } else {
        let close_label = title.clone();
        let close = move |_| {
            open.update(|o| o.truncate(index - 1));
            request_animation_frame(move || focus_column(panel, index - 1));
        };
        view! {
            <button
                class="miller-heading"
                title="Close this column"
                aria-label=move || format!("Close {}", close_label())
                on:click=close
            >
                <Icon name=IconName::ChevronLeft />
                <span class="name">{title}</span>
            </button>
        }
        .into_any()
    };

    // Open a folder in the next column, or open a file.
    let activate = move |path: &str, is_dir: bool| {
        open.update(|o| {
            o.truncate(index);
            if is_dir {
                o.push(path.to_string());
            }
        });
        if !is_dir {
            state.with_value(|s| save::guard_file_switch(s, path.to_string()));
        }
    };

    let row = move |entry: FileNode| {
        let FileNode { name, path, is_dir, .. } = entry;
        let path = StoredValue::new(path);
        let is_open =
            Memo::new(move |_| is_dir && open.with(|o| o.get(index) == Some(&path.get_value())));
        let is_active =
            Memo::new(move |_| active_file_path.with(|p| p.as_ref() == Some(&path.get_value())));

        let on_keydown = move |ev: KeyboardEvent| {
            let row: Option<HtmlElement> = ev.current_target().map(|t| t.unchecked_into());
            let focus = |el: Option<web_sys::Element>| {
                if let Some(el) = el {
                    let _ = el.unchecked_into::<HtmlElement>().focus();
                }
            };
            match ev.key().as_str() {
                "Enter" | " " => activate(&path.get_value(), is_dir),
                "ArrowDown" => focus(row.and_then(|r| r.next_element_sibling())),
                "ArrowUp" => focus(row.and_then(|r| r.previous_element_sibling())),
                "ArrowRight" if is_dir => {
                    if !is_open.get_untracked() {
                        activate(&path.get_value(), true);
                    }
                    request_animation_frame(move || focus_column(panel, index + 1));
                }
                "ArrowLeft" if index > 0 => focus_column(panel, index - 1),
                _ => return,
            }
            ev.prevent_default();
        };

        view! {
            <div
                class="miller-item"
                class:open=is_open
                class:active=is_active
                on:click=move |_| activate(&path.get_value(), is_dir)
                on:keydown=on_keydown
                tabindex=0
                role="option"
                aria-selected=move || (is_open.get() || is_active.get()).to_string()
                aria-label=format!("{}: {}", if is_dir { "Folder" } else { "File" }, name)
            >
                <span class="name" title=name.clone()>{name.clone()}</span>
                {is_dir.then(|| view! { <Icon name=IconName::ChevronRight /> })}
            </div>
        }
    };

    view! {
        <div class="miller-column">
            {heading}
            <div class="miller-list" role="listbox" aria-label=label>
                <For
                    each=move || tree.with(|t| entries_in(t, &folders))
                    key=|entry| entry.path.clone()
                    children=row
                />
            </div>
        </div>
    }
}

/// Folders side by side, at most two in view. Opening a folder shows it in the
/// next column and scrolls the outer ones off to the left.
#[component]
pub fn MillerColumns() -> impl IntoView {
    let state = use_app_state();
    let file_tree = state.file_tree;
    let active_file_path = state.active_file_path;

    let tree = Memo::new(move |_| filter_md_entries(&file_tree.get()));
    // The folders opened so far. Column 0 is the top level, so there is
    // always one more column than there are open folders.
    let open: RwSignal<Vec<String>> = RwSignal::new(Vec::new());
    let panel: NodeRef<html::Div> = NodeRef::new();

    // Show where the open note is, whichever way it was opened.
    Effect::new(move || {
        let file = active_file_path.get();
        let folders = tree.with(|t| file.and_then(|f| folders_to(t, &f)));
        open.set(folders.unwrap_or_default());
    });

    // Keep the innermost column in view.
    Effect::new(move || {
        open.track();
        request_animation_frame(move || {
            if let Some(panel) = panel.get_untracked() {
                panel.set_scroll_left(panel.scroll_width());
            }
        });
    });

    view! {
        <div class="sidebar miller-panel" class:two=move || open.with(|o| !o.is_empty())>
            <Show
                when=move || tree.with(|t| !t.is_empty())
                fallback=|| view! { <div class="miller-empty">"No .md files in this folder"</div> }
            >
                <div class="miller-columns" role="group" aria-label="Column file browser" node_ref=panel>
                    // Keyed by folder, so that opening another folder draws its own column.
                    <For
                        each=move || {
                            let open = open.get();
                            (0..=open.len()).map(|n| open[..n].to_vec()).collect::<Vec<_>>()
                        }
                        key=|folders| folders.clone()
                        children=move |folders| view! { <Column folders tree open panel /> }
                    />
                </div>
            </Show>
        </div>
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(path: &str) -> FileNode {
        FileNode { name: path.into(), path: path.into(), is_dir: false, children: None }
    }

    fn folder(path: &str, children: Vec<FileNode>) -> FileNode {
        FileNode { name: path.into(), path: path.into(), is_dir: true, children: Some(children) }
    }

    fn tree() -> Vec<FileNode> {
        vec![
            folder("/a", vec![folder("/a/b", vec![file("/a/b/deep.md")]), file("/a/one.md")]),
            folder("/c", vec![file("/c/two.md")]),
            file("/top.md"),
        ]
    }

    #[test]
    fn finds_the_folders_that_lead_to_a_file() {
        assert_eq!(folders_to(&tree(), "/a/b/deep.md").unwrap(), ["/a", "/a/b"]);
        assert_eq!(folders_to(&tree(), "/c/two.md").unwrap(), ["/c"]);
        assert!(folders_to(&tree(), "/top.md").unwrap().is_empty());
        assert_eq!(folders_to(&tree(), "/missing.md"), None);
    }

    #[test]
    fn lists_the_innermost_open_folder() {
        let names = |open: &[&str]| -> Vec<String> {
            let open: Vec<String> = open.iter().map(|s| s.to_string()).collect();
            entries_in(&tree(), &open).into_iter().map(|e| e.name).collect()
        };
        assert_eq!(names(&[]), ["/a", "/c", "/top.md"]);
        assert_eq!(names(&["/c"]), ["/c/two.md"]);
        assert_eq!(names(&["/a", "/a/b"]), ["/a/b/deep.md"]);
        assert!(names(&["/gone"]).is_empty());
    }
}
