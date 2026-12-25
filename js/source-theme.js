// CodeMirror theme for the Source editor. Every colour is one of the app's CSS
// variables, so it follows light, dark and custom accents without a remount.
import { EditorView } from '@codemirror/view';
import { HighlightStyle, syntaxHighlighting } from '@codemirror/language';
import { tags as t } from '@lezer/highlight';

const tint = (percent) => `color-mix(in srgb, var(--accent) ${percent}%, transparent)`;

const theme = EditorView.theme({
  '&': { color: 'var(--text-primary)', backgroundColor: 'var(--bg-primary)' },
  '&.cm-focused': { outline: 'none' },
  '.cm-scroller': {
    fontFamily: 'var(--font-editor, var(--font-mono))',
    lineHeight: 'var(--line-height)',
  },
  '.cm-content': { caretColor: 'var(--accent)' },
  '.cm-cursor, .cm-dropCursor': { borderLeftColor: 'var(--accent)' },
  '&.cm-focused > .cm-scroller > .cm-selectionLayer .cm-selectionBackground, .cm-selectionBackground, .cm-content ::selection':
    { backgroundColor: tint(30) },
  '.cm-activeLine': { backgroundColor: tint(7) },
  '.cm-gutters': {
    backgroundColor: 'var(--bg-secondary)',
    color: 'var(--text-muted)',
    borderRight: '1px solid var(--border)',
  },
  '.cm-activeLineGutter': { backgroundColor: tint(12), color: 'var(--text-primary)' },
  '.cm-selectionMatch': { backgroundColor: tint(18) },
  '&.cm-focused .cm-matchingBracket': { backgroundColor: tint(25) },
  '&.cm-focused .cm-nonmatchingBracket': { color: 'var(--error)', backgroundColor: 'transparent' },
  '.cm-searchMatch': { backgroundColor: tint(22) },
  '.cm-searchMatch.cm-searchMatch-selected': { backgroundColor: tint(45) },
  '.cm-foldPlaceholder': {
    backgroundColor: 'var(--bg-tertiary)',
    color: 'var(--text-secondary)',
    border: 'none',
  },
  '.cm-panels': { backgroundColor: 'var(--bg-secondary)', color: 'var(--text-primary)' },
  '.cm-panels.cm-panels-bottom': { borderTop: '1px solid var(--border)' },
  '.cm-textfield': {
    backgroundColor: 'var(--bg-primary)',
    color: 'var(--text-primary)',
    border: '1px solid var(--border)',
  },
  '.cm-button': {
    backgroundImage: 'none',
    backgroundColor: 'var(--bg-tertiary)',
    color: 'var(--text-primary)',
    border: '1px solid var(--border)',
  },
  '.cm-panel button[name=close]': { color: 'var(--text-secondary)' },
  '.cm-tooltip': {
    backgroundColor: 'var(--bg-primary)',
    color: 'var(--text-primary)',
    border: '1px solid var(--border)',
  },
});

const highlight = HighlightStyle.define([
  { tag: t.heading, color: 'var(--accent)', fontWeight: '700' },
  { tag: t.strong, fontWeight: '700' },
  { tag: t.emphasis, fontStyle: 'italic' },
  { tag: t.strikethrough, textDecoration: 'line-through' },
  { tag: [t.link, t.url], color: 'var(--accent)' },
  { tag: t.monospace, color: 'var(--alert-important)' },
  { tag: [t.quote, t.meta, t.processingInstruction, t.contentSeparator], color: 'var(--text-secondary)' },
  { tag: t.labelName, color: 'var(--text-secondary)' },
  { tag: t.comment, color: 'var(--text-muted)', fontStyle: 'italic' },
  { tag: t.keyword, color: 'var(--accent)' },
  { tag: t.string, color: 'var(--alert-tip)' },
]);

export const sourceTheme = [theme, syntaxHighlighting(highlight)];
