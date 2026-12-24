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

test('typing is reported, and changes only the block typed in', () => {
  const { handle, reported } = open(NOTE);
  type(handle, 'New ');
  assert.equal(reported.at(-1), NOTE.replace('Title', 'New Title'));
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

// ---------------------------------------------------------------------------
// Blocks that were not edited keep the text they had in the file
// ---------------------------------------------------------------------------

/** The top-level blocks, as [position, node]. */
function blocks({ editor }) {
  const found = [];
  editor.state.doc.forEach((node, offset) => found.push([offset, node]));
  return found;
}

/** Open `content`, change the document with `change(tr, blocks)`, return the note's text. */
function edit(content, change) {
  const { handle } = open(content);
  const { tr } = handle.editor.state;
  change(tr, blocks(handle), handle.editor.schema);
  handle.editor.view.dispatch(tr);
  return tiptapText(handle);
}

const typeIn = (index, text = 'New ') => (tr, all) => tr.insertText(text, all[index][0] + 1);

// Written nothing like TipTap would, with a repeated heading.
const STYLED = [
  '---\ntitle: T\n---',
  'Setext\n======',
  '_One_ and __two__, [x][ref].',
  '### Fixes',
  '* a\n\n* b\n    * c',
  '[ref]: https://example.com "R"',
  '### Fixes',
  '|A|B|\n|-|:-:|\n|1|2|',
  '***',
  '~~~js\nlet a;\n~~~',
  'Last.',
].join('\n\n') + '\n';

test('editing any paragraph or heading leaves every other block as written', () => {
  const { handle } = open(STYLED);
  const spots = blocks(handle).flatMap(([, node], i) => (/paragraph|heading/.test(node.type.name) && node.childCount ? [i] : []));
  assert.equal(spots.length, 5);
  const without = (text) => text.split('\n\n').filter((part) => !part.includes('New '));
  for (const spot of spots) {
    const out = edit(STYLED, typeIn(spot));
    const kept = without(out);
    const parts = STYLED.trimEnd().split('\n\n');
    assert.equal(kept.length, parts.length - 1, out);
    assert.ok(kept.every((part) => parts.includes(part.trimEnd())), out);
  }
});

test('edits far apart keep the blocks between them', () => {
  const out = edit(STYLED, (tr, all) => {
    typeIn(all.length - 1)(tr, all);
    typeIn(3)(tr, all);
  });
  assert.equal(out, STYLED.replace('### Fixes', '### New Fixes').replace('Last.', 'New Last.'));
});

test('deleting a block keeps the rest, and link definitions', () => {
  const out = edit(STYLED, (tr, all) => tr.delete(all[4][0], all[4][0] + all[4][1].nodeSize));
  assert.equal(out, STYLED.replace('* a\n\n* b\n    * c\n\n', ''));
});

test('adding a block keeps the rest', () => {
  const add = (index) => edit('_a_\n\n\n_b_\n', (tr, all, schema) =>
    tr.insert(index < all.length ? all[index][0] : tr.doc.content.size, schema.nodes.paragraph.create(null, schema.text('new'))));
  assert.equal(add(0), 'new\n\n_a_\n\n\n_b_\n');
  assert.equal(add(1), '_a_\n\nnew\n\n_b_\n');
  assert.equal(add(2), '_a_\n\n\n_b_\n\nnew\n');
});

test('splitting a paragraph keeps its neighbours', () => {
  const out = edit('* x\n\nOneTwo\n\n* y\n', (tr, all) => tr.split(all[1][0] + 4));
  assert.equal(out, '* x\n\nOne\n\nTwo\n\n* y\n');
});

test('moving a block keeps the ones that stayed', () => {
  const out = edit('* a\n\n__b__\n\n* c\n\n__d__\n', (tr, all) => {
    const [pos, node] = all[0];
    tr.insert(tr.doc.content.size, node).delete(pos, pos + node.nodeSize);
  });
  assert.equal(out, '__b__\n\n* c\n\n__d__\n\n- a\n');
});

test('blank lines are neither added nor lost', () => {
  const text = 'a\n\n\n\n\n_b_\n\n\n\nc\n\n\n';
  assert.equal(edit(text, typeIn(0)), 'New ' + text);
  assert.equal(edit('a\n\n&nbsp;\n\n_b_\n', typeIn(0)), 'New a\n\n&nbsp;\n\n_b_\n');
});

test('removing a blank paragraph is reported', () => {
  const out = edit('_a_\n\n\n\n_b_\n', (tr, all) => tr.delete(all[1][0], all[1][0] + 2));
  assert.equal(out, '_a_\n\n_b_\n');
});

test('blocks without a blank line between them stay that way', () => {
  assert.equal(edit('# T\n_text_\n* a\n', typeIn(0)), '# New T\n_text_\n* a\n');
});

test('editing a task list keeps it apart from the block before it', () => {
  const text = 'Text\n\n- [ ] a\n\n```\ncode\n```\n\n- [ ] b\n\nMore\n';
  const inList = (index) => (tr, all) => tr.insertText('New ', all[index][0] + 3);
  assert.equal(edit(text, inList(1)), text.replace('] a', '] New a'));
  assert.equal(edit(text, inList(3)), text.replace('] b', '] New b'));
});

test('a block that changes type is kept apart from the next one', () => {
  const out = edit('# T\n_text_\n', (tr, all, schema) => tr.setNodeMarkup(all[0][0], schema.nodes.paragraph));
  assert.equal(out, 'T\n\n_text_\n');
});

test('Windows line endings are kept', () => {
  assert.equal(edit('# T\r\n\r\n* a\r\n* b\r\n', typeIn(0)), '# New T\r\n\r\n* a\r\n* b\r\n');
});

test('mixed line endings are not an edit', () => {
  const text = '# T\r\n\n* a\r\n';
  const { handle } = open(text);
  touch(handle);
  assert.equal(tiptapText(handle), text);
});

test('a missing newline at the end is not added', () => {
  assert.equal(edit('* a\n\nb', typeIn(1)), '* a\n\nNew b');
});

test('writing in an empty note', () => {
  const write = (tr, all, schema) => tr.insert(0, schema.nodes.paragraph.create(null, schema.text('Hi')));
  assert.equal(edit('', write), 'Hi\n');
});

test('clearing the note', () => {
  assert.equal(edit(STYLED.replace(/\[ref\]: .*\n\n/, ''), (tr) => tr.delete(0, tr.doc.content.size)), '');
});

test('undo gives back the text of the block', () => {
  const { handle } = open(STYLED);
  handle.editor.view.dispatch(handle.editor.state.tr.insertText('New ', blocks(handle)[2][0] + 1));
  assert.notEqual(tiptapText(handle), STYLED);
  handle.editor.commands.undo();
  assert.equal(tiptapText(handle), STYLED);
});

test('edits after a save still keep the other blocks', () => {
  const { handle } = open(STYLED);
  handle.editor.view.dispatch(handle.editor.state.tr.insertText('New ', blocks(handle)[2][0] + 1));
  const saved = tiptapText(handle);
  updateTipTap(handle, saved); // The app echoes the saved text back.
  const last = blocks(handle).at(-1);
  handle.editor.view.dispatch(handle.editor.state.tr.insertText('New ', last[0] + 1));
  assert.equal(tiptapText(handle), saved.replace('Last.', 'New Last.'));
});
