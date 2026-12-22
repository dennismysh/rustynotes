// js/bridge-src.js
import { EditorView, basicSetup } from 'codemirror';
import { EditorState } from '@codemirror/state';
import { markdown } from '@codemirror/lang-markdown';
import { oneDark } from '@codemirror/theme-one-dark';
import { keymap } from '@codemirror/view';
import { defaultKeymap, history, historyKeymap } from '@codemirror/commands';
import { searchKeymap } from '@codemirror/search';
import { openTipTap, tiptapText, updateTipTap } from './tiptap-session.js';

window.RustyNotesBridge = {
  mountCodeMirror(element, content, options, onChange) {
    const extensions = [
      basicSetup,
      markdown(),
      keymap.of([...defaultKeymap, ...historyKeymap, ...searchKeymap]),
      history(),
      EditorView.updateListener.of((update) => {
        if (update.docChanged) onChange(update.state.doc.toString());
      }),
    ];
    if (options.theme === 'dark') extensions.push(oneDark);
    const newState = (doc) => EditorState.create({ doc, extensions });
    return { view: new EditorView({ state: newState(content), parent: element }), newState };
  },

  updateCodeMirror(handle, content) {
    if (handle.view.state.doc.toString() !== content) {
      // All notes share one editor. A new state, rather than an edit, keeps
      // undo from putting the previous note's text into this one.
      handle.view.setState(handle.newState(content));
    }
  },

  focusCodeMirror(handle) {
    handle.view.focus();
  },

  destroyCodeMirror(handle) {
    handle.view.destroy();
  },

  mountTipTap: openTipTap,

  updateTipTap,

  getTipTapMarkdown: tiptapText,

  focusTipTap(handle) {
    handle.editor.commands.focus();
  },

  destroyTipTap(handle) {
    handle.editor.destroy();
  },
};
