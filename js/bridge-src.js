// js/bridge-src.js
import { openTipTap, updateTipTap } from './tiptap-session.js';

window.RustyNotesBridge = {
  mountTipTap: openTipTap,

  updateTipTap,

  destroyTipTap(handle) {
    handle.editor.destroy();
  },
};
