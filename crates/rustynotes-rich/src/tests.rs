use std::rc::Rc;

use rustynotes_common::TaskChange;

use crate::inline::{Format, Raw, BREAK};
use crate::lists::ListKind;
use crate::node::{Kind, Node};
use crate::read::{read, Definitions};
use crate::write::Writer;
use crate::{options, Action, Alert, Pos, Rich, Selection};

/// Write everything again, as if all of it had been edited.
fn rewritten(note: &str) -> String {
    let found = read(note, None);
    let definitions = Definitions::default();
    let writer = Writer { definitions: if found.definitions.sources.is_empty() { &definitions } else { &found.definitions } };
    let blocks = found.root.children.iter().map(|node| Rc::new(node.forget())).collect();
    writer.note(&Node::parent(Kind::Root, blocks), "", "\n")
}

#[track_caller]
fn keeps(note: &str) {
    assert_eq!(rewritten(note), note);
}

/// Every leaf as its kind and text, with the blocks around it.
fn outline(rich: &Rich) -> String {
    let root = rich.root();
    let mut out = Vec::new();
    for path in root.leaves() {
        let mut line = String::new();
        for len in 1..=path.len() {
            let node = root.at(&path[..len]);
            line.push_str(&match &node.kind {
                Kind::Quote => ">".into(),
                Kind::List { start: None, .. } => "*".into(),
                Kind::List { .. } => "1".into(),
                Kind::Item { task: Some(true), .. } => "x".into(),
                Kind::Item { task: Some(false), .. } => "o".into(),
                Kind::Item { .. } => if path[len] == 0 { "." } else { "," }.to_string(),
                Kind::Table { .. } => "T".into(),
                Kind::Row => String::new(),
                Kind::Paragraph => "p ".into(),
                Kind::Heading(level) => format!("h{level} "),
                Kind::Code { info, .. } => format!("code({info}) "),
                Kind::Raw(kind) => format!("{} ", kind.name()),
                Kind::Rule => "hr".into(),
                Kind::Cell | Kind::Root => " ".into(),
            });
        }
        line.push_str(&root.at(&path).text.text().replace(BREAK, "↵").replace('\n', "¶"));
        out.push(line.trim_end().to_string());
    }
    // The paragraph to write in after the last block.
    if out.len() > 1 && out.last().is_some_and(|line| line == "p") {
        out.pop();
    }
    out.join("\n")
}

/// Put the cursor after `text`.
fn cursor(rich: &mut Rich, text: &str) {
    for leaf in 0..rich.root().leaf_count() {
        if let Some(at) = rich.leaf(leaf).text.text().find(text) {
            return rich.select(Selection::cursor(Pos::new(leaf, at + text.len())));
        }
    }
    panic!("{text} is not in the note");
}

/// Select from the start of `from` to the end of `to`.
fn select(rich: &mut Rich, from: &str, to: &str) {
    cursor(rich, from);
    let mut anchor = rich.selection().head;
    anchor.at -= from.len();
    cursor(rich, to);
    let head = rich.selection().head;
    rich.select(Selection { anchor, head });
}

/// Type `text` letter by letter. `\n` is Enter.
fn write(rich: &mut Rich, text: &str) {
    for c in text.chars() {
        if c == '\n' {
            rich.split();
        } else {
            rich.insert_text(&c.to_string());
        }
    }
}

fn typed(text: &str) -> String {
    let mut rich = Rich::new("");
    write(&mut rich, text);
    rich.note()
}

fn edit(note: &str, after: &str, f: impl FnOnce(&mut Rich)) -> String {
    let mut rich = Rich::new(note);
    cursor(&mut rich, after);
    f(&mut rich);
    rich.note()
}

fn backspace(rich: &mut Rich) {
    let head = rich.selection().head;
    if head.at == 0 {
        rich.delete_backward_at_start();
        return;
    }
    let text = rich.leaf(head.leaf).text.text();
    let len = text[..head.at].chars().next_back().map_or(0, char::len_utf8);
    rich.delete(Pos::new(head.leaf, head.at - len), head);
}

// ---- Reading and writing ----

#[test]
fn what_is_written_again_stays_the_same() {
    for note in [
        "```rust\nfn main() {\n    println!(\"hi\");\n}\n```\n",
        "```\nplain *not italic*\n```\n",
        "~~~\n```\n~~~\n",
        "````md\n```js\nx\n```\n````\n",
        "- a\n\n  ````\n  ```\n\n  x\n  ````\n",
        "| A   | B    |\n| --- | :--: |\n| 1   | long |\n",
        "---\ntitle: Test\ntags: [a, b]\n---\n\n# Heading\n",
        "Intro\n\n---\n\nAfter\n",
        "Text[^1] and more.\n\n[^1]: Footnote\n",
        "Text[^note]\n\n[^note]: First line\n    continued here\n",
        "<details>\n<summary>More</summary>\n\nHidden *text*\n\n</details>\n",
        "<!-- keep me -->\n\nText\n",
        "Press <kbd>Ctrl</kbd>+<kbd>C</kbd> to copy.<br>Done.\n",
        "See <https://example.com> and https://example.com/a_b_c now.\n",
        "Let $\\{a_1\\}$ and $_x_ \\_ y$ and $a \\\\ b$ hold.\n",
        "$$\n\\begin{aligned}\na_1 &= \\{b\\} \\\\\nc_2 &= *d*\n\\end{aligned}\n$$\n",
        "It costs $5 or $10 today.\n",
        "See [[My_Note_Name]] and [[other_note|the *label*]].\n",
        "Before ![alt text](img/a_b.png \"Title\") after.\n",
        "Literal \\*stars\\*, \\$7 and \\<kbd>.\n",
        "\\*starts and [a\\]b](u.md)\n",
        "*with $a_b$ math* and **bold <kbd>K</kbd> \\* end**\n",
        "Use `$x$ <b> [[y]] \\*` here.\n",
        "| A   | B      |\n| --- | ------ |\n| `c` | a \\| b |\n",
        "| A              |\n| -------------- |\n| [`a\\|b`](u.md) |\n",
        "If a > b & c < d then a -> d, R&D => done.\n",
        "Write &lt;div&gt; and &amp;amp; literally.\n",
        "&copy; 2026&nbsp;Me, 5 &#8364; or 5 &#x20AC;\n",
        "> [!NOTE]\n> An alert\n",
        "- [x] done\n- [ ] todo\n",
        "> $$\n> a_1\n> $$\n",
        "**`a` b** and *`c`* and ~~[`d`](u.md)~~\n",
        "[a](u.md)[b](v.md)\n",
        "[**a** b](u.md) and **a [b](v.md) c**\n",
        "[a](<my note.md>) and [b](<x(1.md>)\n",
        "[a](u.md \"say \\\"hi\\\"\")\n",
        "Use `` a`b `` and `` `c` `` and ``` d``e`f ``` here.\n",
        "_a_ and __b__ and ***c***, ~d~\n",
        "one\ntwo  \nthree\\\nfour\n",
        "* a\n* b\n\n  c\n* d\n  * e\n",
        "1) a\n2) b\n",
        "1. a\n1. b\n1. c\n",
        "9. a\n10. b\n\n    c\n",
        "> a\n>\n> > b\n>\n> - c\n",
        "snake_case and 2 * 3 * 4 and a_b\n",
        "#hashtag and 1.5 and -5\n",
    ] {
        keeps(note);
    }
}

#[test]
fn references_and_definitions_stay() {
    keeps("See [x][ref], [ref][] and [Ref].\n\n[ref]: https://example.com \"R\"\n");
    keeps("![logo][l]\n\n[l]: img/logo.png\n");
}

const STYLED: &str = "---\ntitle: T\n---\n\nSetext\n======\n\n_One_ and __two__, [x][ref].\n\n### Fixes\n\n* a\n\n* b\n    * c\n\n\
[ref]: https://example.com \"R\"\n\n### Fixes\n\n|A|B|\n|-|:-:|\n|1|2|\n\n***\n\n~~~js\nlet a;\n~~~\n\nLast.\n";

#[test]
fn opening_a_note_changes_nothing() {
    for note in [STYLED, "", "\n\n# a", "a\r\n\nb\r\n", "a\n\n\n\n\n_b_\n\n\n\nc\n\n\n", "  - a\n  - b\n\n\n"] {
        assert_eq!(Rich::new(note).note(), note);
        // Not even if it is all put together again.
        let found = read(&note.replace("\r\n", "\n"), None);
        let written = Writer { definitions: &found.definitions }.note(&found.root, &found.head, &found.tail);
        assert_eq!(written, note.replace("\r\n", "\n"));
    }
}

#[test]
fn only_the_edited_block_changes() {
    let count = Rich::new(STYLED).root().leaf_count();
    for leaf in 0..count {
        let mut rich = Rich::new(STYLED);
        let kind = rich.leaf(leaf).kind.clone();
        if kind == Kind::Rule {
            continue;
        }
        let end = rich.leaf(leaf).text.len();
        rich.select(Selection::cursor(Pos::new(leaf, end)));
        rich.insert_text("NEW");
        let note = rich.note();
        let lines = |text: &str| text.lines().filter(|l| !l.contains("NEW")).map(str::to_owned).collect::<Vec<_>>();
        let old = lines(STYLED);
        // An edited underlined heading loses its underline.
        assert!(lines(&note).len() + 2 >= old.len(), "{note}");
        assert!(lines(&note).iter().all(|line| old.contains(line)), "{note}");
        assert!(rich.undo());
        assert_eq!(rich.note(), STYLED);
        assert!(rich.redo());
        assert_eq!(rich.note(), note);
    }
}

#[test]
fn editing_an_item_leaves_the_others() {
    assert_eq!(edit("* __a__\n* b\n    * c\n+ x\n", "b", |e| write(e, "!")), "* __a__\n* b!\n    * c\n\n+ x\n");
    assert_eq!(edit("|A|B|\n|-|:-:|\n|1|2|\n|3|4|\n", "2", |e| write(e, "!")), "|A|B|\n|-|:-:|\n| 1 | 2! |\n|3|4|\n");
}

#[test]
fn definitions_outlive_the_blocks_around_them() {
    let mut rich = Rich::new("a\n\n[ref]: https://example.com\n\nb\n\nc\n");
    select(&mut rich, "a", "b");
    rich.delete_selection();
    assert_eq!(rich.note(), "c\n\n[ref]: https://example.com\n");
    assert_eq!(edit("# T\n[r]: u\ntext [r]\n", "T", |e| write(e, "!")), "# T!\n\ntext [r]\n\n[r]: u\n");
}

#[test]
fn blank_lines_are_neither_added_nor_lost() {
    let note = "a\n\n\n\n\n_b_\n\n\n\nc\n\n\n";
    assert_eq!(edit(note, "", |e| write(e, "x")), format!("x{note}"));
    assert_eq!(edit("a\n\n&nbsp;\n\n_b_\n", "", |e| write(e, "x")), "xa\n\n&nbsp;\n\n_b_\n");
    assert_eq!(edit("# T\n_text_\n* a\n", "T", |e| write(e, "x")), "# Tx\n_text_\n* a\n");
    assert_eq!(edit("<!-- x -->\ntext\n\nb\n", "b", |e| write(e, "x")), "<!-- x -->\ntext\n\nbx\n");
    assert_eq!(edit("* a\n\nb", "b", |e| write(e, "x")), "* a\n\nbx");
    assert_eq!(edit("# T\r\n\r\n* a\r\n* b\r\n", "T", |e| write(e, "x")), "# Tx\r\n\r\n* a\r\n* b\r\n");
}

#[test]
fn removing_a_blank_paragraph() {
    let mut rich = Rich::new("_a_\n\n\n\n_b_\n");
    assert_eq!(outline(&rich), "p a\np\np b");
    rich.select(Selection::cursor(Pos::new(1, 0)));
    backspace(&mut rich);
    assert_eq!(rich.note(), "_a_\n\n_b_\n");
}

#[test]
fn a_block_that_changes_kind_keeps_apart() {
    assert_eq!(edit("# T\n_text_\n", "T", |e| { e.set_kind(Kind::Paragraph); }), "T\n\n_text_\n");
    // Two lists would become one.
    let mut rich = Rich::new("- a\n\nb\n\n- c\n");
    select(&mut rich, "b", "b");
    rich.delete_selection();
    cursor(&mut rich, "a");
    rich.delete_forward_at_end();
    assert_eq!(outline(&Rich::new(&rich.note())), outline(&rich));
}

#[test]
fn clearing_a_note() {
    let mut rich = Rich::new("# a\n\n- b\n\nc\n");
    select(&mut rich, "a", "c");
    rich.delete_selection();
    assert_eq!(rich.note(), "#\n");
    backspace(&mut rich);
    assert_eq!(rich.note(), "");
}

// ---- Typing ----

#[test]
fn text_that_looks_like_markdown_is_escaped() {
    assert_eq!(typed("a * b * c"), "a * b * c\n");
    assert_eq!(typed("# x").replace('\n', ""), "# x");
    let paste = |text: &str| {
        let mut rich = Rich::new("");
        rich.insert_text(text);
        let note = rich.note();
        assert_eq!(outline(&Rich::new(&note)), format!("p {text}"), "{note}");
        note
    };
    assert_eq!(paste("# no heading"), "\\# no heading\n");
    assert_eq!(paste("1. no list"), "1\\. no list\n");
    assert_eq!(paste("a *b* c"), "a \\*b* c\n");
    assert_eq!(paste("---"), "\\---\n");
    assert_eq!(paste("<div>"), "\\<div>\n");
    assert_eq!(paste("&copy;"), "\\&copy;\n");
    assert_eq!(paste("[a]: b"), "\\[a]: b\n");
    paste("`code` and [x](y) and $a$ and [[b]] and ![c](d)");
}

#[test]
fn shortcuts_for_blocks() {
    assert_eq!(typed("## Title\ntext"), "## Title\n\ntext\n");
    assert_eq!(typed("- a\nb\n\nc"), "- a\n- b\n\nc\n");
    assert_eq!(typed("3. a\nb"), "3. a\n4. b\n");
    assert_eq!(typed("[ ] a\nb"), "- [ ] a\n- [ ] b\n");
    assert_eq!(typed("- [x] a"), "- [x] a\n");
    assert_eq!(typed("> a\n\nb"), "> a\n\nb\n");
    assert_eq!(typed("```rust\nlet a;\n\n\nb"), "```rust\nlet a;\n```\n\nb\n");
    assert_eq!(typed("---a"), "---\n\na\n");
}

#[test]
fn shortcuts_for_formatting() {
    assert_eq!(typed("a **b** c"), "a **b** c\n");
    assert_eq!(typed("*a* _b_ ~~c~~ `d*e*` __f__"), "*a* _b_ ~~c~~ `d*e*` __f__\n");
    assert_eq!(typed("see [a](b.md) c"), "see [a](b.md) c\n");
    let mut rich = Rich::new("");
    write(&mut rich, "x $a_1$, [[N_o]], ![i](j.png)[^1] 5$ y");
    assert_eq!(rich.note(), "x $a_1$, [[N_o]], ![i](j.png)[^1] 5$ y\n");
    let raw: Vec<Raw> = rich.leaf(0).text.runs().iter().filter_map(|run| run.marks.raw).collect();
    assert_eq!(raw, [Raw::Math, Raw::Wikilink, Raw::Image, Raw::Footnote]);
    // snake_case is not italic.
    assert!(!Rich::new(&typed("a_b_c")).note().contains('\\'));
}

#[test]
fn a_shortcut_can_be_taken_back() {
    let mut rich = Rich::new("");
    write(&mut rich, "- ");
    assert_eq!(outline(&rich), "*.p");
    assert!(rich.shortcut);
    rich.undo();
    assert_eq!(outline(&rich), "p -");
}

#[test]
fn math_that_is_broken_becomes_text() {
    let mut rich = Rich::new("a $x_1$ b\n");
    cursor(&mut rich, "$x_1$");
    backspace(&mut rich);
    assert!(rich.leaf(0).text.runs().iter().all(|run| run.marks.raw.is_none()));
    write(&mut rich, "$");
    assert_eq!(rich.note(), "a $x_1$ b\n");
}

#[test]
fn bold_goes_on_in_the_next_paragraph() {
    let mut rich = Rich::new("");
    rich.toggle_format(Format::Strong);
    write(&mut rich, "a\nb");
    assert_eq!(rich.note(), "**a**\n\n**b**\n");
}

#[test]
fn formatting_a_selection() {
    let mut rich = Rich::new("one two three\n");
    select(&mut rich, "two ", "two ");
    rich.toggle_format(Format::Strong);
    assert_eq!(rich.note(), "one **two** three\n");
    select(&mut rich, "one", "two");
    rich.toggle_format(Format::Emphasis);
    assert_eq!(rich.note(), "*one **two*** three\n");
    rich.toggle_format(Format::Emphasis);
    assert_eq!(rich.note(), "one **two** three\n");
    // Markdown cannot end bold after a full stop inside a word.
    let mut rich = Rich::new("a.b\n");
    select(&mut rich, "a.", "a.");
    rich.toggle_format(Format::Strong);
    assert_eq!(rich.note(), "**a**.b\n");
}

#[test]
fn typing_next_to_a_link_is_not_in_it() {
    assert_eq!(edit("[a](u) b\n", "a", |e| write(e, "c")), "[a](u)c b\n");
    assert_eq!(edit("[ab](u) b\n", "a", |e| write(e, "c")), "[acb](u) b\n");
}

#[test]
fn undo_takes_back_a_run_of_typing() {
    let mut rich = Rich::new("a\n");
    cursor(&mut rich, "a");
    write(&mut rich, "bcd");
    rich.now = 2000.0;
    write(&mut rich, "e");
    rich.undo();
    assert_eq!(rich.note(), "abcd\n");
    rich.undo();
    assert_eq!(rich.note(), "a\n");
    assert!(!rich.undo());
}

// ---- Enter, Backspace and lists ----

#[test]
fn enter() {
    assert_eq!(edit("onetwo\n", "one", |e| { e.split(); }), "one\n\ntwo\n");
    assert_eq!(edit("* x\n\nOneTwo\n\n* y\n", "One", |e| { e.split(); }), "* x\n\nOne\n\nTwo\n\n* y\n");
    assert_eq!(edit("# ab\n", "a", |e| { e.split(); }), "# a\n\n# b\n");
    assert_eq!(edit("# ab\n", "ab", |e| write(e, "\nc")), "# ab\n\nc\n");
    assert_eq!(edit("- a\n  - b\n- c\n", "a", |e| write(e, "\nx")), "- a\n- x\n  - b\n- c\n");
    assert_eq!(edit("1. a\n2. b\n", "a", |e| write(e, "\nx")), "1. a\n2. x\n3. b\n");
    // An empty item leaves the list.
    assert_eq!(edit("- a\n  - b\n- c\n", "b", |e| write(e, "\n\nx")), "- a\n  - b\n- x\n- c\n");
    assert_eq!(edit("- a\n- c\n", "a", |e| write(e, "\n\nx")), "- a\n\nx\n\n- c\n");
    assert_eq!(edit("a\n", "a", |e| { e.insert_break(); write(e, "b"); }), "a  \nb\n");
}

#[test]
fn backspace_at_the_start() {
    let back = |note: &str, before: &str| {
        let mut rich = Rich::new(note);
        cursor(&mut rich, before);
        let mut head = rich.selection().head;
        head.at -= before.len();
        rich.select(Selection::cursor(head));
        rich.delete_backward_at_start();
        outline(&rich)
    };
    assert_eq!(back("a\n\nb\n", "b"), "p ab");
    assert_eq!(back("# a\n", "a"), "p a");
    assert_eq!(back("- a\n- b\n", "a"), "p a\n*.p b");
    assert_eq!(back("- a\n- b\n", "b"), "*.p a\n*,p b");
    assert_eq!(back("- a\n  - b\n  - c\n", "b"), "*.p a\n*.p b\n*,*.p c");
    assert_eq!(back("> a\n>\n> b\n", "a"), "p a\n>p b");
    assert_eq!(back("a\n\n---\n\nb\n", "b"), "p a\np b");
    assert_eq!(back("- a\n\nb\n", "b"), "*.p ab");
    assert_eq!(back("```\na\n```\n\nb\n", "b"), "code() a\np b");
}

#[test]
fn indenting_items() {
    assert_eq!(edit("- a\n- b\n- c\n", "b", |e| { e.indent(); }), "- a\n  - b\n- c\n");
    assert_eq!(edit("1. a\n2. b\n3. c\n", "b", |e| { e.indent(); }), "1. a\n   1. b\n2. c\n");
    assert_eq!(edit("- a\n  - b\n  - c\n", "b", |e| { e.outdent(); }), "- a\n- b\n  - c\n");
    let mut rich = Rich::new("- a\n- b\n- c\n");
    select(&mut rich, "b", "c");
    rich.indent();
    assert_eq!(rich.note(), "- a\n  - b\n  - c\n");
    rich.outdent();
    assert_eq!(rich.note(), "- a\n- b\n- c\n");
}

#[test]
fn making_lists_and_quotes() {
    let mut rich = Rich::new("a\n\nb\n");
    select(&mut rich, "a", "b");
    rich.toggle_list(ListKind::Bullets);
    assert_eq!(rich.note(), "- a\n- b\n");
    rich.toggle_list(ListKind::Numbers);
    assert_eq!(rich.note(), "1. a\n2. b\n");
    rich.toggle_list(ListKind::Tasks);
    assert_eq!(rich.note(), "- [ ] a\n- [ ] b\n");
    rich.toggle_task(1);
    assert_eq!(rich.note(), "- [ ] a\n- [x] b\n");
    rich.toggle_list(ListKind::Tasks);
    assert_eq!(rich.note(), "a\n\nb\n");
    rich.toggle_quote();
    assert_eq!(rich.note(), "> a\n>\n> b\n");
    rich.toggle_quote();
    assert_eq!(rich.note(), "a\n\nb\n");
}

#[test]
fn deleting_across_blocks() {
    let delete = |note: &str, from: &str, to: &str| {
        let mut rich = Rich::new(note);
        select(&mut rich, from, to);
        rich.delete_selection();
        outline(&rich)
    };
    assert_eq!(delete("one\n\n---\n\ntwo\n", "e", "t"), "p onwo");
    assert_eq!(delete("a\n\n- b\n- cd\n  - e\n- f\n", "a", "c"), "p d\n*.p e\n*.p f");
    assert_eq!(delete("- ab\n- cd\n  - e\n", "b", "c"), "*.p ad\n*,*.p e");
    // Tables keep their shape.
    assert_eq!(delete("|a|b|\n|-|-|\n|c|d|\n", "b", "c"), "T a\nT\nT\nT d");
    assert_eq!(delete("xy\n\n|a|b|\n|-|-|\n|c|d|\n", "y", "b"), "p x\nT\nT\nT c\nT d");
}

// ---- Tables ----

#[test]
fn moving_in_tables() {
    let mut rich = Rich::new("|a|b|\n|-|-|\n|c|d|\n");
    cursor(&mut rich, "a");
    rich.move_cell(true);
    assert_eq!(rich.selection().from(), Pos::new(1, 0));
    rich.split();
    assert_eq!(rich.selection().head, Pos::new(3, 1));
    rich.move_cell(true);
    write(&mut rich, "x|y");
    assert_eq!(rich.note(), "| a    | b   |\n| ---- | --- |\n| c    | d   |\n| x\\|y |     |\n");
    rich.split();
    write(&mut rich, "after");
    assert!(rich.note().ends_with("|\n\nafter\n"), "{}", rich.note());
}

#[test]
fn rows_and_columns() {
    use crate::TableEdit::{self, *};
    let edit = |edit: TableEdit, at: &str| {
        let mut rich = Rich::new("x\n\n|a|b|\n|-|:-:|\n|c|\n|d|e|\n\ny\n");
        cursor(&mut rich, at);
        assert!(rich.edit_table(edit));
        write(&mut rich, "N");
        let note = rich.note();
        rich.undo();
        rich.undo();
        assert_eq!(rich.note(), "x\n\n|a|b|\n|-|:-:|\n|c|\n|d|e|\n\ny\n");
        let table = note.strip_prefix("x\n\n").and_then(|note| note.strip_suffix("\n\ny\n")).unwrap();
        table.replace([' '], "")
    };
    assert_eq!(edit(ColumnAfter, "a"), "|a|N|b|\n|---|---|:-:|\n|c|||\n|d||e|");
    assert_eq!(edit(ColumnAfter, "e"), "|a|b||\n|---|:-:|---|\n|c|||\n|d|e|N|");
    assert_eq!(edit(ColumnBefore, "d"), "||a|b|\n|---|---|:-:|\n||c||\n|N|d|e|");
    assert_eq!(edit(DeleteColumn, "e"), "|a|\n|---|\n|c|\n|Nd|");
    assert_eq!(edit(DeleteColumn, "c"), "|b|\n|:-:|\n|N|\n|e|");
    assert_eq!(edit(RowBelow, "a"), "|a|b|\n|-|:-:|\n|N||\n|c|\n|d|e|");
    assert_eq!(edit(RowAbove, "a"), "|N||\n|-|:-:|\n|a|b|\n|c|\n|d|e|");
    assert_eq!(edit(DeleteRow, "a"), "|Nc||\n|-|:-:|\n|d|e|");
    assert_eq!(edit(DeleteRow, "e"), "|a|b|\n|-|:-:|\n|c|N|");
    assert_eq!(edit(Align(crate::Align::Right), "a"), "|aN|b|\n|--:|:-:|\n|c|\n|d|e|");
    assert_eq!(edit(Align(crate::Align::Center), "b"), "|a|bN|\n|---|---|\n|c|\n|d|e|");
    assert_eq!(edit(DeleteTable, "b"), "N");
}

// ---- The clipboard ----

#[test]
fn copy_and_paste() {
    let copy = |note: &str, from: &str, to: &str| {
        let mut rich = Rich::new(note);
        select(&mut rich, from, to);
        rich.copied().unwrap()
    };
    let bold = copy("a **b** c\n", "b", "b");
    assert_eq!(edit("x\n", "x", |e| { e.paste(bold); }), "x**b**\n");
    let list = copy("- a\n- b\n  - c\n\nd\n", "b", "c");
    assert_eq!(edit("x\n", "x", |e| { e.paste(list.clone()); }), "x\n\n- b\n  - c\n");
    assert_eq!(edit("- x\n- y\n", "x", |e| { e.paste(list.clone()); }), "- x\n- b\n  - c\n- y\n");
    let two = copy("a\n\nb\n", "a", "b");
    assert_eq!(two.plain_text(), "a\n\nb");
    assert_eq!(edit("xy\n", "x", |e| { e.paste(two.clone()); write(e, "!"); }), "xa\n\nb!y\n");
    assert_eq!(edit("```\nxy\n```\n", "x", |e| { e.paste(two); }), "```\nxa\n\nby\n```\n");
    // Rows keep their columns.
    let row = copy("|a|b|\n|-|-|\n|c|d|\n", "b", "c");
    assert_eq!(row.plain_text(), "\tb\nc\t");
}

#[test]
fn pasting_text_reads_markdown() {
    assert_eq!(edit("x\n", "x", |e| { e.paste_text(" **b** "); write(e, "y"); }), "x **b** y\n");
    assert_eq!(edit("", "", |e| { e.paste_text("# A\r\n\r\n- b\r\n"); }), "# A\n\n- b\n");
    let mut rich = Rich::new("see this\n");
    select(&mut rich, "this", "this");
    rich.paste_text("https://example.com/a_b\n");
    assert_eq!(rich.note(), "see [this](https://example.com/a_b)\n");
}

#[test]
fn dragging_text() {
    let mut rich = Rich::new("one two three\n");
    select(&mut rich, "one ", "one ");
    rich.drop_at(Pos::new(0, 8), false);
    assert_eq!(rich.note(), "two one three\n");
}

// ---- Everything at once ----

/// Small and repeatable random numbers.
struct Random(u64);

impl Random {
    fn below(&mut self, sides: usize) -> usize {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        ((self.0 >> 33) as usize) % sides
    }
}

/// The letters of the text as Preview reads it.
fn preview_letters(note: &str) -> String {
    let arena = comrak::Arena::new();
    let root = comrak::parse_document(&arena, note, &comrak::Options::default());
    let mut out = String::new();
    for node in root.descendants() {
        match &node.data().value {
            comrak::nodes::NodeValue::Text(text) => out.push_str(text),
            comrak::nodes::NodeValue::Code(code) => out.push_str(&code.literal),
            comrak::nodes::NodeValue::CodeBlock(code) => out.push_str(&code.literal),
            _ => {}
        }
    }
    out.retain(|c| c.is_alphanumeric());
    out
}

#[test]
fn random_edits_never_lose_text() {
    let notes = [
        STYLED.split_once("---\n\n").unwrap().1,
        "- a\n  - b\n\n    c\n- [ ] d\n\n> e\n> - f\n",
        "|A|B|\n|-|-|\n|*x*|`y|`|\n\n1. one\n2. two\n\n   ```js\n   z\n   ```\n",
        "a **b *c* d** [e **f**](g) `h` $i$ \\* &copy; <b>j</b>\nk  \nl\n",
    ];
    let pieces = ["x", " ", "*", "_", "`", "[", "]", "(", ")", "#", "- ", "1. ", "$", "|", "<", "&", "\\", "~", "é", ">", ".", "a b"];
    // For trying many more, in several processes: ROUNDS=20000 FIRST=40000.
    let number = |name: &str| std::env::var(name).ok().and_then(|n| n.parse().ok());
    let first = number("FIRST").unwrap_or(0);
    for seed in first..first + number("ROUNDS").unwrap_or(300) {
        let mut random = Random(seed as u64);
        let mut rich = Rich::new(notes[seed % notes.len()]);
        let mut done: Vec<String> = Vec::new();
        for step in 0..40 {
            rich.now = step as f64 * 1000.0;
            let mut place = |rich: &Rich| {
                let leaf = random.below(rich.root().leaf_count());
                let len = rich.leaf(leaf).text.len();
                Pos::new(leaf, random.below(len + 1))
            };
            let (a, b) = (place(&rich), place(&rich));
            match random.below(4) {
                0 => rich.select(Selection::cursor(a)),
                1 => rich.select(Selection { anchor: a, head: b }),
                _ => {}
            }
            let before = (rich.note(), rich.root().clone());
            let act = random.below(26);
            let changed = match act {
                0..=5 => rich.insert_text(pieces[random.below(pieces.len())]),
                6 | 7 => rich.split(),
                8 | 9 if !rich.selection().is_empty() => rich.delete_selection(),
                8 => rich.delete_backward_at_start(),
                9 => rich.delete_forward_at_end(),
                10 => rich.indent(),
                11 => rich.outdent(),
                12 => rich.toggle_format([Format::Strong, Format::Emphasis, Format::Strike, Format::Code][random.below(4)]),
                13 => rich.toggle_list([ListKind::Bullets, ListKind::Numbers, ListKind::Tasks][random.below(3)]),
                14 => rich.toggle_quote(),
                15 => rich.set_kind([Kind::Heading(2), Kind::code(""), Kind::Paragraph][random.below(3)].clone()),
                16 => rich.insert_break(),
                17 => rich.copied().is_some_and(|slice| {
                    rich.select(Selection::cursor(a));
                    rich.paste(slice)
                }),
                18 => rich.move_cell(true),
                19 => rich.drop_at(a, false),
                _ => {
                    // Without those that delete, as letters go with them.
                    let all: Vec<Action> = options::choices().map(|choice| choice.action).collect();
                    let action = all[random.below(all.len())];
                    let can = rich.can(action);
                    let done = rich.act(action);
                    assert!(!done || can, "seed {seed}, {action:?} at {:?}", rich.selection());
                    done
                }
            };
            let _ = changed;
            done.push(format!("{act} at {:?}", rich.selection()));
            let note = rich.note();
            let again = Rich::new(&note);
            // Letters are what must never go missing; the rest depends on
            // what markdown can say.
            // In the source of a block such as math, anything can be typed.
            let is_source = |leaf: &[usize]| {
                let node = rich.root().at(leaf);
                matches!(node.kind, Kind::Raw(_)) && !matches!(Rich::new(&node.text.text()).root().children.as_slice(), [one] if one.kind == node.kind)
            };
            if rich.root().leaves().iter().any(|leaf| is_source(leaf)) {
                break;
            }
            let letters = |rich: &Rich| {
                let leaves = rich.root().leaves();
                let texts = leaves.iter().map(|path| rich.root().at(path).text.text());
                texts.collect::<String>().chars().filter(|c| c.is_alphanumeric()).collect::<String>()
            };
            // pulldown-cmark ends an item too early after a quote in it whose
            // last list ends with an empty item, with blank lines between. The
            // note is right then, so what counts is that Preview reads it.
            if letters(&again) != letters(&rich) {
                assert_eq!(preview_letters(&note), letters(&rich), "seed {seed}, {act}\nbefore:\n{}\nafter:\n{note}\n{}", before.0, outline(&rich));
                // Go on from a note that both read the same.
                break;
            }
            // A shortcut is an undo step of its own.
            if rich.note() != before.0 && !rich.shortcut {
                let mut undone = Rich::new("");
                std::mem::swap(&mut undone, &mut rich);
                assert!(undone.undo());
                assert_eq!(undone.note(), before.0, "seed {seed}, {act}");
                assert!(undone.redo());
                assert_eq!(undone.note(), note);
                rich = undone;
            }
        }
    }
}

#[test]
fn copies_markdown() {
    let copied = |note: &str, from: (usize, usize), to: (usize, usize)| {
        let mut rich = Rich::new(note);
        rich.select(Selection { anchor: Pos::new(from.0, from.1), head: Pos::new(to.0, to.1) });
        rich.copied_markdown()
    };
    let note = "# One\n\nSome **bold** text\n\n- [x] a\n- [ ] b\n\n```rust\nlet a_b = *c;\n```\n";
    assert_eq!(copied(note, (0, 0), (0, 0)), None);
    assert_eq!(copied(note, (0, 0), (4, 13)).as_deref(), Some(note.trim_end()));
    assert_eq!(copied(note, (1, 5), (1, 9)).as_deref(), Some("**bold**"));
    assert_eq!(copied(note, (1, 5), (2, 1)).as_deref(), Some("**bold** text\n\n- [x] a"));
    assert_eq!(copied(note, (4, 4), (4, 12)).as_deref(), Some("a_b = *c"));
    // The definition may not be copied along, so the link can't lean on it.
    let note = "See [that][x] now.\n\n[x]: https://example.com\n";
    assert_eq!(copied(note, (0, 0), (0, 12)).as_deref(), Some("See [that](https://example.com) now"));
}

#[test]
fn links_a_note() {
    let link = |note: &str, at: usize, from: usize| {
        let mut rich = Rich::new(note);
        rich.select(Selection::cursor(Pos::new(0, at)));
        rich.link_note(from, "My note");
        (rich.note(), rich.selection().head.at)
    };
    assert_eq!(link("See \\[\\[My it\n", 8, 4), ("See [[My note]] it\n".into(), 15));
    assert_eq!(link("See [[Other]] it\n", 8, 4), ("See [[My note]] it\n".into(), 15));
}

#[test]
fn ticks_a_task_by_its_line_and_keeps_the_rest() {
    let note = "Some  *text*\r\n\r\n* [ ] a\r\n* [ ] b __c__\r\n   more\r\n\r\n[x]: y\r\n";
    let mut rich = Rich::new(note);
    let cursor = Selection::cursor(Pos::new(2, 3));
    rich.select(cursor);
    assert!(!rich.change_task(3, "* [ ] a", &TaskChange::Done(false)));
    assert!(rich.change_task(3, "* [ ] b __c__", &TaskChange::Done(true)));
    assert_eq!(rich.note(), note.replace("[ ] b", "[x] b"));
    assert_eq!(rich.selection(), cursor);
    rich.undo();
    assert_eq!(rich.note(), note);
    let mut rich = Rich::new("- [ ] a\n");
    select(&mut rich, "a", "a");
    rich.toggle_list(ListKind::Numbers);
    assert!(!rich.change_task(0, "- [ ] a", &TaskChange::Done(true)), "it reads differently now");
}

#[test]
fn a_day_becomes_a_date_in_a_task() {
    let typed = |note: &str, text: &str| {
        let mut rich = Rich::new(note);
        rich.today = rustynotes_common::template::Moment::on("2026-12-30");
        rich.select(Selection::cursor(Pos::new(0, 100)));
        for c in text.chars() {
            if c == '\n' { rich.split() } else { rich.insert_text(&c.to_string()) };
        }
        rich
    };
    let mut rich = typed("- [ ] Call\n", " due:friday now");
    assert_eq!(rich.note(), "- [ ] Call due:2027-01-01 now\n");
    rich.undo();
    rich.undo();
    assert_eq!(rich.note(), "- [ ] Call due:friday \n".replace(" \n", "\n"));
    let rich = typed("- [ ] Call\n", " due:fri\nAnn");
    assert_eq!(rich.note(), "- [ ] Call due:2027-01-01\n- [ ] Ann\n");
    assert_eq!(typed("Call\n", " due:fri now").note(), "Call due:fri now\n");
    assert_eq!(typed("- [x] Call\n", " due:fri now").note(), "- [x] Call due:fri now\n");
    assert_eq!(typed("- [ ] Call\n", " due:soon now").note(), "- [ ] Call due:soon now\n");
}

/// The note after picking `action` with the cursor after `after`.
fn picked(note: &str, after: &str, action: Action) -> String {
    edit(note, after, |rich| {
        rich.act(action);
    })
}

#[test]
fn adds_a_table() {
    let mut rich = Rich::new("a\n\nb\n");
    cursor(&mut rich, "a");
    assert!(rich.act(Action::Table));
    write(&mut rich, "x");
    assert_eq!(rich.note(), "a\n\n| x   |     |     |\n| --- | --- | --- |\n|     |     |     |\n|     |     |     |\n\nb\n");
    // In place of a blank paragraph, and not inside another table.
    assert!(Rich::new("").act(Action::Table));
    let twice = edit("", "", |rich| {
        rich.act(Action::Table);
        rich.act(Action::Table);
    });
    assert_eq!(twice.matches("| --- | --- | --- |").count(), 2);
}

#[test]
fn a_header_row_starts_a_table() {
    assert_eq!(typed("| one | **two** |\n1"), "| one | **two** |\n| --- | ------- |\n| 1   |         |\n");
    assert_eq!(typed("|a|\n1"), "|a|\n\n1\n");
    assert_eq!(typed("| | |\n1"), "| | |\n\n1\n");
    // Backspace right after it takes it back.
    let mut rich = Rich::new("");
    write(&mut rich, "|a|b|\n");
    assert!(rich.in_table() && rich.just_ran_shortcut());
}

#[test]
fn alerts() {
    let note = Action::Alert(Alert::Note);
    assert_eq!(picked("a\n\nb\n", "a", note), "> [!NOTE]\n> a\n\nb\n");
    assert_eq!(picked("> [!NOTE]\n> a\n", "a", note), "a\n");
    assert_eq!(picked("> [!note]\n> a\n", "a", Action::Alert(Alert::Tip)), "> [!TIP]\n> a\n");
    assert_eq!(picked("> a\n> b\n", "b", note), "> [!NOTE]\n> a\n> b\n");
    assert_eq!(picked("> [!TIP]\n>\n> a\n>\n> b\n", "b", Action::Quote), "a\n\nb\n");
    assert_eq!(picked("- a\n- b\n", "a", note), "> [!NOTE]\n> - a\n> - b\n");
    let mut rich = Rich::new("");
    rich.act(note);
    write(&mut rich, "hi\nyou");
    assert_eq!(rich.note(), "> [!NOTE]\n> hi\n>\n> you\n");
    assert_eq!(rich.alert_here(), Some(Alert::Note));
    // It is only one at the start of a quote, and if it is not escaped.
    for plain in ["[!NOTE]\n", "> a [!NOTE]\n", "> \\[!NOTE]\n", "> [!NOTES]\n", "> [!NOTE]s\n"] {
        let mut rich = Rich::new(plain);
        cursor(&mut rich, "NOTE");
        assert_eq!(rich.alert_here(), None, "{plain}");
    }
}

#[test]
fn typing_after_the_mark_keeps_the_alert() {
    for (note, want) in [
        ("> [!TIP]\n> a\n", "> [!TIP]\n> xa\n"),
        ("> [!TIP]\n>\n> - a\n", "> [!TIP]\n> x\n>\n> - a\n"),
    ] {
        let mut rich = Rich::new(note);
        rich.select(Selection::cursor(Pos::new(0, 6)));
        rich.insert_text("x");
        assert_eq!(rich.note(), want);
    }
}

#[test]
fn links_are_changed_and_removed() {
    let link = |note: &str, after: &str, text: &str, address: &str| edit(note, after, |rich| {
        rich.set_link(text, address);
    });
    assert_eq!(link("a [b](https://x.y \"T\") c\n", "b", "b", "https://z.w"), "a [b](https://z.w \"T\") c\n");
    assert_eq!(link("a [**b** d][r]\n\n[r]: https://x.y\n", "b", "b d", "q.md"), "a [**b** d](q.md)\n\n[r]: https://x.y\n");
    assert_eq!(link("a [b](https://x.y)\n", "b", "new", "https://x.y"), "a [new](https://x.y)\n");
    assert_eq!(link("a [b](https://x.y)\n", "b", "b", ""), "a b\n");
    assert_eq!(link("a\n", "a", "", "example.com/b"), "a[example.com/b](https://example.com/b)\n");
    let mut rich = Rich::new("a [*b* c](x.md) d\n");
    cursor(&mut rich, "c");
    assert_eq!(rich.link_here(), Some(("b c".into(), "x.md".into())));
    assert!(rich.remove_link() && !rich.remove_link());
    assert_eq!(rich.note(), "a *b* c d\n");
    let mut rich = Rich::new("a b\n");
    select(&mut rich, "b", "b");
    rich.set_link("", "me@example.com");
    assert_eq!(rich.note(), "a [b](mailto:me@example.com)\n");
    assert_eq!(crate::complete_address("notes.md"), "notes.md");
}

#[test]
fn moving_blocks() {
    let (up, down) = (Action::MoveUp, Action::MoveDown);
    assert_eq!(picked("# a\nb\n\n\nc\n", "c", up), "# a\nc\n\n\nb\n");
    assert_eq!(picked("a\n\nb\n", "b", down), "a\n\nb\n");
    assert_eq!(picked("---\nx: y\n---\n\na\n\nb\n", "a", up), "---\nx: y\n---\n\na\n\nb\n");
    // With what is in it, and the numbers stay in order.
    assert_eq!(picked("1. a\n   - b\n2. c\n", "a", down), "1. c\n2. a\n   - b\n");
    assert_eq!(picked("- a\n- [ ] b\n", "b", up), "- [ ] b\n- a\n");
    assert_eq!(picked("| a |\n| - |\n| b |\n| c |\n", "c", up), "| a   |\n| --- |\n| c   |\n| b   |\n");
    assert_eq!(picked("| a |\n| - |\n| b |\n| c |\n", "b", up), "| a |\n| - |\n| b |\n| c |\n");
    assert_eq!(picked("x\n\n> [!TIP]\n> a\n>\n> b\n", "b", up), "> [!TIP]\n> a\n>\n> b\n\nx\n");
    // There and back, and the cursor goes along.
    let mut rich = Rich::new("a\n\n- b\n- c\n\n\nd *e*\n");
    cursor(&mut rich, "e");
    let note = rich.note();
    assert!(rich.act(up));
    write(&mut rich, "!");
    assert_eq!(rich.note(), "a\n\nd *e!*\n\n\n- b\n- c\n");
    backspace(&mut rich);
    assert!(rich.act(down));
    assert_eq!(rich.note(), note);
}

#[test]
fn copying_and_deleting_blocks() {
    assert_eq!(picked("a\n\nb\n", "a", Action::Duplicate), "a\n\na\n\nb\n");
    assert_eq!(picked("- a\n  - b\n", "a", Action::Duplicate), "- a\n  - b\n- a\n  - b\n");
    assert_eq!(picked("a\n\nb\n", "a", Action::Delete), "b\n");
    assert_eq!(picked("- a\n- b\n", "b", Action::Delete), "- a\n");
    assert_eq!(picked("a\n", "a", Action::Delete), "");
}

#[test]
fn adds_other_blocks() {
    assert_eq!(picked("a\n\nb\n", "a", Action::Rule), "a\n\n---\n\nb\n");
    assert_eq!(picked("a\n", "a", Action::Diagram), "a\n\n```mermaid\nflowchart LR\n  Start --> Finish\n```\n");
    let mut rich = Rich::new("a x+1 b\n");
    select(&mut rich, "x", "1");
    rich.act(Action::Equation);
    assert_eq!(rich.note(), "a $x+1$ b\n");
    let mut rich = Rich::new("a\n");
    cursor(&mut rich, "a");
    rich.act(Action::Equation);
    write(&mut rich, "x^2");
    assert_eq!(rich.note(), "a\n\n$$x^2\n$$\n");
    let mut rich = Rich::new("a[^1] b\n\nc\n\n[^1]: one\n");
    cursor(&mut rich, "b");
    rich.act(Action::Footnote);
    write(&mut rich, "two");
    assert_eq!(rich.note(), "a[^1] b[^2]\n\nc\n\n[^1]: one\n\n[^2]: two\n");
}

#[test]
fn clears_formatting_and_sets_the_language() {
    assert_eq!(picked("a **b** *c* [d](e) `f` $g$\n", "a", Action::Clear), "a b c d f $g$\n");
    let language = |note: &str, language: &str| edit(note, "x", |rich| {
        rich.set_code_language(language);
    });
    assert_eq!(language("```js title\nx\n```\n", "rust"), "```rust title\nx\n```\n");
    assert_eq!(language("```js\nx\n```\n", ""), "```\nx\n```\n");
}

/// Preview strikes out with one `~` in the middle of words, and has lists of
/// words that are explained. Rich shows neither, so the text must stay text.
#[test]
fn preview_reads_the_same_text() {
    let preview = |note: &str| {
        let mut options = comrak::Options::default();
        options.extension.strikethrough = true;
        options.extension.description_lists = true;
        comrak::markdown_to_html(note, &options)
    };
    for (text, note) in [
        ("H~2~O", "H\\~2~O\n"),
        ("~5 and ~6", "~5 and ~6\n"),
        ("~/a and ~/b", "~/a and ~/b\n"),
        ("a~b", "a~b\n"),
        ("term\r: what", "term  \n\\: what\n"),
        ("term\n: what", "term\n\n\\: what\n"),
        (":) and a: b", ":) and a: b\n"),
    ] {
        let mut rich = Rich::new("");
        for part in text.split_inclusive('\r') {
            write(&mut rich, part.trim_end_matches('\r'));
            if part.ends_with('\r') {
                rich.insert_break();
            }
        }
        assert_eq!(rich.note(), note);
        let html = preview(note);
        assert!(!html.contains("<del>") && !html.contains("<dl>"), "{html}");
    }
}

#[test]
fn options_have_their_own_names() {
    for choice in options::choices() {
        assert_eq!(options::named(choice.name), Some(choice.action));
    }
}
