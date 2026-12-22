// The Rich editor formats markdown its own way, so its text differs from the
// file's as soon as it opens. These tests pin down that only real edits are
// reported. Run with: pnpm test
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { openTipTap, tiptapText, updateTipTap } from './tiptap-session.js';

// TipTap rewrites all of this: table spacing, bullets, blank lines.
const NOTE = '# Title\n* one\n* two\n\n|A|B|\n|:-:|--:|\n|1|2|\n';
const OTHER = '|C|\n|-|\n|3|\n';

function open(content) {
  const reported = [];
  const handle = openTipTap(null, content, {}, (text) => reported.push(text));
  // Without a DOM the editor is never mounted, which is when TipTap installs
  // its plugins. Install them here so undo works.
  const { view, state, extensionManager } = handle.editor;
  view.updateState(state.reconfigure({ plugins: extensionManager.plugins }));
  return { handle, reported };
}

// Any transaction, such as focusing the editor, makes TipTap pad a document
// that ends in a table with an empty paragraph.
function touch({ editor }) {
  editor.view.dispatch(editor.state.tr.setMeta('touched', true));
  assert.equal(editor.state.doc.lastChild.type.name, 'paragraph');
}

function type({ editor }, text) {
  editor.view.dispatch(editor.state.tr.insertText(text, 1));
}

test('the sample is one TipTap reformats', () => {
  const { handle } = open(NOTE);
  assert.notEqual(handle.editor.getMarkdown().trim(), NOTE.trim());
});

test('opening a note reports no edit', () => {
  const { handle, reported } = open(NOTE);
  updateTipTap(handle, NOTE);
  touch(handle);
  assert.deepEqual(reported.filter((text) => text !== NOTE), []);
  assert.equal(tiptapText(handle), NOTE);
});

test('loading another note reports no edit', () => {
  const { handle, reported } = open(NOTE);
  updateTipTap(handle, OTHER);
  touch(handle);
  assert.deepEqual(reported.filter((text) => text !== OTHER), []);
  assert.equal(tiptapText(handle), OTHER);
});

test('typing is reported', () => {
  const { handle, reported } = open(NOTE);
  type(handle, 'New ');
  assert.match(reported.at(-1), /^# New Title\n/);
  assert.match(reported.at(-1), /\|\s*1\s*\|\s*2\s*\|/);
});

test('an edit echoed back does not reload the editor', () => {
  const { handle, reported } = open(NOTE);
  type(handle, 'New ');
  const doc = handle.editor.state.doc;
  updateTipTap(handle, reported.at(-1));
  assert.equal(handle.editor.state.doc, doc);
});

test('taking back every edit gives back the original text', () => {
  const { handle, reported } = open(NOTE);
  type(handle, 'New ');
  handle.editor.view.dispatch(handle.editor.state.tr.delete(1, 1 + 'New '.length));
  assert.equal(reported.at(-1), NOTE);
});

test('discarding edits restores the note', () => {
  const { handle } = open(NOTE);
  type(handle, 'New ');
  updateTipTap(handle, NOTE);
  assert.equal(handle.editor.state.doc.firstChild.textContent, 'Title');
  assert.equal(tiptapText(handle), NOTE);
});

test('undo does not bring back the previous note', () => {
  const { handle, reported } = open(NOTE);
  type(handle, 'New ');
  updateTipTap(handle, OTHER);
  handle.editor.commands.undo();
  assert.equal(tiptapText(handle), OTHER);
  assert.ok(!reported.slice(1).some((text) => text.includes('Title')), reported.join('---'));
});

test('undo still works after loading another note', () => {
  const { handle, reported } = open(NOTE);
  updateTipTap(handle, '# Other\n');
  type(handle, 'New ');
  assert.equal(reported.at(-1), '# New Other\n');
  handle.editor.commands.undo();
  assert.equal(reported.at(-1), '# Other\n');
});
