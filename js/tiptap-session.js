// js/tiptap-session.js
//
// Opens a note in TipTap and keeps the note's own text, block by block, until
// a block is really edited. TipTap formats markdown its own way (table spacing,
// bullets, blank lines), so without this, opening a note counts as an edit and
// auto-save rewrites a file the user only looked at.
import { Editor } from '@tiptap/core';
import { EditorState } from '@tiptap/pm/state';
import { buildExtensions, tuneMarkdownManager } from './editor-extensions.js';
import { rememberSource, writeKeepingSource } from './keep-source.js';

// TipTap pads the document with an empty trailing paragraph after blocks such
// as tables and code, which serializes as stray blank lines.
function tiptapMarkdown(editor, json) {
  return editor.markdown.serialize(json).replace(/\s+$/, '');
}

// Files end with exactly one newline.
function wholeNote({ editor }) {
  const md = tiptapMarkdown(editor, editor.getJSON());
  return md ? md + '\n' : '';
}

// Remember the text just loaded: per block if possible, else as a whole.
function markLoaded(handle, content) {
  const { editor } = handle;
  handle.memory = rememberSource(editor.markdown, editor.state.doc, content);
  handle.source = content;
  handle.sourceAsTiptap = handle.memory ? undefined : wholeNote(handle);
}

/**
 * The note's text. Blocks are exactly as loaded until edited; edited ones are
 * in TipTap's markdown.
 */
export function tiptapText(handle) {
  const { editor, memory } = handle;
  if (memory) {
    return writeKeepingSource(memory, editor.state.doc, (node) =>
      tiptapMarkdown(editor, { type: 'doc', content: [node.toJSON()] }),
    );
  }
  const md = wholeNote(handle);
  return md === handle.sourceAsTiptap ? handle.source : md;
}

export function openTipTap(element, content, options, onChange) {
  const handle = {};
  handle.editor = new Editor({
    element,
    extensions: buildExtensions(options),
    content,
    contentType: 'markdown',
    onUpdate: () => onChange(tiptapText(handle)),
  });
  tuneMarkdownManager(handle.editor.markdown);
  markLoaded(handle, content);
  return handle;
}

// All notes share one editor, so without a fresh history undo would put the
// previous note's text into this one.
function forgetHistory({ view, state }) {
  view.updateState(EditorState.create({ doc: state.doc, plugins: state.plugins }));
}

/** Show `content`, unless the editor already does. Not reported as an edit. */
export function updateTipTap(handle, content) {
  if (tiptapText(handle) === content) return;
  handle.editor.commands.setContent(content, { contentType: 'markdown', emitUpdate: false });
  forgetHistory(handle.editor);
  markLoaded(handle, content);
}
