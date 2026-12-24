// js/keep-source.js
//
// Writes an edited note so that only the edited blocks change. TipTap formats
// markdown its own way (bullets, table spacing, blank lines), and writing the
// whole document would restyle text the user never touched. So each top-level
// block remembers the text it was loaded from, and is written back as that
// text for as long as the block is unchanged.
//
// ProseMirror nodes are immutable and an edit replaces only the nodes it
// touches, so "unchanged" is mostly a matter of finding the same node objects.

const isBlank = (node) => node.type.name === 'paragraph' && node.childCount === 0;

function childrenOf(doc) {
  const nodes = [];
  doc.forEach((node) => nodes.push(node));
  return nodes;
}

/** The top-level markdown tokens of `source`, with how many nodes each became. */
function topLevelTokens(manager, source) {
  const lexer = manager.createLexer();
  const previous = manager.activeParseLexer;
  manager.activeParseLexer = lexer;
  try {
    const tokens = lexer.lex(source);
    const isText = (token) => token.type !== 'space';
    const first = tokens.findIndex(isText);
    const last = tokens.findLastIndex(isText);
    return tokens.map((token, i) => {
      const parsed = isText(token)
        ? manager.parseToken(token, true)
        : manager.createImplicitEmptyParagraphsFromSpace(token, i > first ? first : -1, i < last ? last : -1);
      return { raw: token.raw, count: parsed ? [parsed].flat().length : 0 };
    });
  } finally {
    manager.activeParseLexer = previous;
  }
}

/**
 * Remember which text each block of `doc` was loaded from. Returns undefined
 * if the two cannot be matched up; the note is then written TipTap's way.
 *
 * The result alternates: gaps[0] blocks[0] gaps[1] blocks[1] ... gaps[n]. Gaps
 * hold what has no visible block: blank lines and link definitions.
 */
export function rememberSource(manager, doc, content) {
  const source = content.replace(/\r\n?/g, '\n');
  const nodes = childrenOf(doc);
  const blocks = [];
  const gaps = [{ text: '', blanks: 0 }];
  let next = 0;
  let tokens;
  try {
    tokens = topLevelTokens(manager, source);
  } catch (error) {
    console.warn('Could not match the note to its text:', error);
    return undefined;
  }
  if (tokens.map((token) => token.raw).join('') !== source) return undefined;

  for (const { raw, count } of tokens) {
    const own = nodes.slice(next, (next += count));
    if (own.length !== count) return undefined;
    if (own.every(isBlank)) {
      gaps.at(-1).text += raw;
      gaps.at(-1).blanks += count;
      continue;
    }
    // Tokens can include the blank lines around them.
    const start = /^(?:[ \t]*\n)*/.exec(raw)[0].length;
    const text = raw.slice(start).replace(/\n+$/, '');
    gaps.at(-1).text += raw.slice(0, start);
    blocks.push({ nodes: own, text });
    gaps.push({ text: raw.slice(start + text.length), blanks: 0 });
  }
  // TipTap may already have added its empty paragraph at the end.
  if (!nodes.slice(next).every(isBlank)) return undefined;

  const crlf = content.includes('\r\n') && !/(?<!\r)\n/.test(content);
  return { content, source, blocks, gaps, crlf };
}

/** The indexes of a longest increasing run in `values`, skipping negatives. */
function longestIncreasing(values) {
  const tails = [];
  const before = [];
  values.forEach((value, i) => {
    if (value < 0) return;
    let low = 0;
    let high = tails.length;
    while (low < high) {
      const middle = (low + high) >> 1;
      if (values[tails[middle]] < value) low = middle + 1;
      else high = middle;
    }
    before[i] = tails[low - 1];
    tails[low] = i;
  });
  const run = [];
  for (let i = tails.at(-1); i !== undefined; i = before[i]) run.unshift(i);
  return run;
}

/**
 * Match the loaded blocks to the current ones. Returns the document in order,
 * as { kept: block index } or { node, was: index of the block it replaces }.
 */
function matchBlocks(blocks, nodes) {
  const fits = (block, at) =>
    block.nodes.every((node, i) => nodes[at + i] && (node === nodes[at + i] || node.eq(nodes[at + i])));

  const positions = new Map(nodes.map((node, i) => [node, i]));
  const found = blocks.map((block) => {
    const at = positions.get(block.nodes[0]) ?? -1;
    return at >= 0 && fits(block, at) ? at : -1;
  });
  // Blocks that moved past others count as new where they are now.
  const anchors = longestIncreasing(found);

  const result = [];
  let block = 0;
  let at = 0;
  const addRegion = (blockEnd, end) => {
    // Equal but not the same objects, as after undoing by hand.
    const tail = [];
    while (block < blockEnd && at < end && at + blocks[block].nodes.length <= end && fits(blocks[block], at)) {
      at += blocks[block].nodes.length;
      result.push({ kept: block++ });
    }
    while (block < blockEnd) {
      const size = blocks[blockEnd - 1].nodes.length;
      if (end - size < at || !fits(blocks[blockEnd - 1], end - size)) break;
      end -= size;
      tail.unshift({ kept: --blockEnd });
    }
    while (at < end) {
      result.push({ node: nodes[at++], was: block < blockEnd ? block++ : undefined });
    }
    result.push(...tail);
  };
  for (const anchor of anchors) {
    addRegion(anchor, found[anchor]);
    result.push({ kept: anchor });
    block = anchor + 1;
    at = found[anchor] + blocks[anchor].nodes.length;
  }
  addRegion(blocks.length, nodes.length);
  return result;
}

/** Gap text other than blank lines: link definitions. */
function definitionsIn(gaps) {
  return gaps.map((gap) => gap.text.replace(/^&nbsp;$/gm, '').trim()).filter(Boolean);
}

/** The note's markdown: loaded text where unchanged, `write(node)` elsewhere. */
export function writeKeepingSource(memory, doc, write) {
  const { blocks, gaps } = memory;
  // Blank paragraphs are counted between blocks rather than matched, because
  // they are all alike.
  const nodes = [];
  const blanksBefore = new Map();
  let blanks = 0;
  for (const node of childrenOf(doc)) {
    if (isBlank(node)) {
      blanks += 1;
      continue;
    }
    blanksBefore.set(nodes.length, blanks);
    nodes.push(node);
    blanks = 0;
  }
  const items = matchBlocks(blocks, nodes);

  let out = '';
  let gap = 0; // The first gap not written yet.
  let previous; // { index: loaded block it is or replaces, sameType }
  let position = 0;
  for (const item of items) {
    const index = item.kept ?? item.was;
    const original = blocks[index];
    const sameType =
      item.kept !== undefined ||
      (original?.nodes.length === 1 && original.nodes[0].type === item.node.type);
    const wanted = blanksBefore.get(position);
    const isFirst = position === 0;

    const adjacent = index !== undefined && gap === index && (isFirst || previous.index === index - 1);
    const reuse =
      adjacent &&
      gaps[index].blanks === wanted &&
      (/\n[ \t]*\n/.test(gaps[index].text) || isFirst || (previous.sameType && sameType));
    if (reuse) {
      out += gaps[index].text;
    } else {
      const skipped = index === undefined ? [] : definitionsIn(gaps.slice(gap, index + 1));
      if (!isFirst) out += '\n\n';
      out += '\n\n'.repeat(wanted) + skipped.map((text) => text + '\n\n').join('');
    }
    if (index !== undefined) gap = index + 1;

    // Indented text could become part of whatever now comes before it.
    const keep = item.kept !== undefined && (reuse || !/^[ \t]/.test(original.text));
    if (keep) out += original.text;
    else out += (item.node ? [item.node] : original.nodes).map(write).join('\n\n');
    position += item.kept !== undefined ? original.nodes.length : 1;
    previous = { index, sameType };
  }

  if (blocks.length && previous?.index === blocks.length - 1) {
    out += gaps.at(-1).text;
  } else {
    const rest = definitionsIn(gaps.slice(gap));
    out = [out, ...rest].filter(Boolean).join('\n\n');
    if (out) out += '\n';
  }

  if (out === memory.source) return memory.content;
  return memory.crlf ? out.replace(/\n/g, '\r\n') : out;
}
