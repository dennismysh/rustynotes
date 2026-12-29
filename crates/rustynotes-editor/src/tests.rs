use crate::selection::{Range, Selection};
use crate::syntax::Syntax;
use crate::{EditKind, Editor};

/// An editor for a note with a cursor at each `|`.
fn at(marked: &str) -> Editor {
    let mut editor = Editor::new(&marked.replace('|', ""));
    let cursors = marked.match_indices('|').enumerate().map(|(i, (at, _))| Range::cursor(at - i)).collect();
    editor.select(Selection::new(cursors, 0));
    editor
}

fn show(editor: &Editor) -> String {
    let mut out = editor.text().as_str().to_owned();
    for range in editor.selection().ranges().iter().rev() {
        out.insert(range.head, '|');
    }
    out
}

fn after(marked: &str, f: impl FnOnce(&mut Editor)) -> String {
    let mut editor = at(marked);
    f(&mut editor);
    show(&editor)
}

fn typed(marked: &str, text: &str) -> String {
    after(marked, |editor| text.chars().for_each(|c| editor.type_text(&c.to_string(), 0, 0)))
}

#[test]
fn typing_at_every_cursor() {
    assert_eq!(typed("a|\nb|\nc", "xy"), "axy|\nbxy|\nc");
    assert_eq!(after("ab|\ncd|", |e| e.delete_backward()), "a|\nc|");
    assert_eq!(after("one two|\nthree four|", |e| e.delete_group(false)), "one |\nthree |");
}

#[test]
fn cursors_that_meet_become_one() {
    assert_eq!(after("a|b|c", |e| e.delete_backward()), "|c");
    assert_eq!(after("|b|", |e| e.delete_backward()), "|");
}

#[test]
fn an_accent_replaces_the_letter_before_it() {
    assert_eq!(after("cafe|", |e| e.type_text("é", 1, 0)), "café|");
    assert_eq!(after("ae|\nbe|", |e| e.type_text("é", 1, 0)), "aé|\nbé|");
}

#[test]
fn brackets_and_quotes_close() {
    assert_eq!(typed("|", "(a)"), "(a)|");
    assert_eq!(typed("|", "(\"a\")"), "(\"a\")|");
    assert_eq!(typed("|word", "("), "(|word");
    assert_eq!(typed("don|", "'t"), "don't|");
    assert_eq!(after("(|)", |e| e.delete_backward()), "|");
    // Not one the editor added, so it is typed.
    assert_eq!(typed("a|)", ")"), "a)|)");
}

#[test]
fn a_bracket_typed_over_a_selection_goes_around_it() {
    let mut editor = Editor::new("one two");
    editor.select(Selection::single(Range::new(4, 7)));
    editor.type_text("[", 0, 0);
    assert_eq!(editor.note(), "one [two]");
    assert_eq!(editor.selection().main(), Range::new(5, 8));
}

#[test]
fn undo_takes_back_a_run_of_typing() {
    let mut editor = at("|");
    for (i, c) in "hello".chars().enumerate() {
        editor.now = i as f64 * 100.0;
        editor.type_text(&c.to_string(), 0, 0);
    }
    editor.now = 2000.0;
    editor.type_text("!", 0, 0);
    editor.undo();
    assert_eq!(show(&editor), "hello|");
    editor.undo();
    assert_eq!(show(&editor), "|");
    editor.redo();
    editor.redo();
    assert_eq!(show(&editor), "hello!|");
    assert!(!editor.redo());
}

#[test]
fn typing_after_moving_is_its_own_undo_step() {
    let mut editor = at("|");
    editor.type_text("a", 0, 0);
    editor.type_text("b", 0, 0);
    editor.move_char(false, false);
    editor.type_text("c", 0, 0);
    editor.undo();
    assert_eq!(show(&editor), "a|b");
}

#[test]
fn windows_line_endings_are_kept() {
    let mut editor = Editor::new("a\r\nb\r\n");
    editor.move_to_note_edge(true, false);
    editor.type_text("c", 0, 0);
    editor.newline();
    assert_eq!(editor.note(), "a\r\nb\r\nc\r\n");
    assert_eq!(Editor::new("a\r\nb\n").note(), "a\nb\n");
}

#[test]
fn enter_goes_on_with_lists_and_quotes() {
    let enter = |marked: &str| after(marked, |editor| editor.newline());
    assert_eq!(enter("- a|"), "- a\n- |");
    assert_eq!(enter("- [x] a|"), "- [x] a\n- [ ] |");
    assert_eq!(enter("> a|"), "> a\n> |");
    assert_eq!(enter("1. a|\n2. b"), "1. a\n2. |\n3. b");
    assert_eq!(enter("- a\n  - b|"), "- a\n  - b\n  - |");
    assert_eq!(enter("- a\n\n- b|"), "- a\n\n- b\n\n- |");
    assert_eq!(enter("- a\n- b\n- |"), "- a\n- b\n|");
    assert_eq!(enter("- a\n  - |"), "- a\n- |");
    assert_eq!(enter("```\n- a|\n```"), "```\n- a\n|\n```");
    assert_eq!(enter("  a|"), "  a\n  |");
    assert_eq!(enter("- a|\n\ntext\n\n- b|"), "- a\n- |\n\ntext\n\n- b\n- |");
}

#[test]
fn backspace_after_a_marker_removes_it() {
    let back = |marked: &str| after(marked, |editor| editor.delete_backward());
    assert_eq!(back("- |a"), "|a");
    assert_eq!(back("- a\n- |b"), "- a\n  |b");
    assert_eq!(back("- a\n  |b"), "- a\n|b");
    assert_eq!(back("> |a"), "|a");
    assert_eq!(back("a\n|b"), "a|b");
}

#[test]
fn moving_and_copying_lines() {
    assert_eq!(after("a|\nb\nc", |e| e.move_lines(true)), "b\na|\nc");
    assert_eq!(after("a\nb\nc|", |e| e.move_lines(false)), "a\nc|\nb");
    assert_eq!(after("a\n|", |e| e.move_lines(false)), "|\na");
    assert_eq!(after("a|\nb", |e| e.copy_lines(true)), "a\na|\nb");
    assert_eq!(after("a|\nb", |e| e.copy_lines(false)), "a|\na\nb");
    assert_eq!(after("a\nb|c\nde", |e| e.delete_lines()), "a\nd|e");
    assert_eq!(after("a\nbc|", |e| e.delete_lines()), "a|");
    assert_eq!(after("ab|", |e| e.delete_lines()), "|");
}

#[test]
fn indenting() {
    assert_eq!(after("a|\nb", |e| e.indent(true)), "  a|\nb");
    assert_eq!(after("   a|", |e| e.indent(false)), " a|");
    assert_eq!(after("\ta|", |e| e.indent(false)), "  a|");
}

#[test]
fn comments() {
    assert_eq!(after("  a|", |e| e.toggle_line_comment()), "  <!-- a| -->");
    assert_eq!(after("  <!-- a| -->", |e| e.toggle_line_comment()), "  a|");
}

#[test]
fn next_occurrence() {
    let mut editor = at("ca|t concat cat Cat cat");
    editor.select_next_occurrence();
    assert_eq!(editor.selection().ranges(), [Range::new(0, 3)]);
    editor.select_next_occurrence();
    editor.select_next_occurrence();
    editor.select_next_occurrence();
    let expected = [Range::new(0, 3), Range::new(11, 14), Range::new(19, 22)];
    assert_eq!(editor.selection().ranges(), expected);
    editor.type_text("dog", 0, 0);
    assert_eq!(editor.note(), "dog concat dog Cat dog");
    assert!(editor.simplify_selection());
    assert_eq!(editor.selection().ranges().len(), 1);
}

#[test]
fn all_occurrences() {
    let mut editor = Editor::new("ab ab ab");
    editor.select(Selection::single(Range::new(3, 5)));
    editor.select_all_occurrences();
    assert_eq!((editor.selection().ranges().len(), editor.selection().main_index()), (3, 1));
}

#[test]
fn brackets_match() {
    let editor = Editor::new("(a [b] c) }");
    assert_eq!(editor.matching_bracket(0), Some((0, Some(8))));
    assert_eq!(editor.matching_bracket(9), Some((8, Some(0))));
    assert_eq!(editor.matching_bracket(3), Some((3, Some(5))));
    assert_eq!(editor.matching_bracket(11), Some((10, None)));
    assert_eq!(editor.matching_bracket(2), None);
    assert_eq!(Editor::new("(]").matching_bracket(0), Some((0, None)));
}

#[test]
fn copy_and_paste() {
    let mut editor = at("a|b\nc|d");
    assert_eq!(editor.copied(), ("ab\ncd".into(), true));
    editor.paste("1\n2", false);
    assert_eq!(show(&editor), "a1|b\nc2|d");

    assert_eq!(after("ab|c\nd", |e| e.paste("x", true)), "x\nab|c\nd");
    assert_eq!(after("a\nb|\nc", |e| e.cut()), "a\n|c");
    assert_eq!(after("|", |e| e.paste("a\r\nb", false)), "a\nb|");
}

#[test]
fn pasting_an_address_over_words_links_them() {
    let paste = |note: &str, from, to| {
        let mut editor = Editor::new(note);
        editor.select(Selection::single(Range::new(from, to)));
        editor.paste("https://a.b", false);
        editor.note()
    };
    assert_eq!(paste("see here now", 4, 8), "see [here](https://a.b) now");
    assert_eq!(paste("see `here` now", 5, 9), "see `https://a.b` now");
    assert_eq!(paste("**a** b", 2, 7), "**https://a.b");
}

#[test]
fn dragging_text() {
    let mut editor = Editor::new("one two three");
    editor.select(Selection::single(Range::new(0, 4)));
    editor.drop_selection(8, false);
    assert_eq!(editor.note(), "two one three");
    assert_eq!(editor.selection().main(), Range::new(4, 8));
}

fn fold_ends(note: &str) -> Vec<(usize, usize)> {
    let editor = Editor::new(note);
    (0..editor.text().line_count()).filter_map(|line| Some((line, editor.syntax().fold_end(line)?))).collect()
}

#[test]
fn what_can_fold() {
    assert_eq!(fold_ends("# A\n\ntext\n\n## B\nx\n\n# C\n"), [(0, 5), (4, 5)]);
    assert_eq!(fold_ends("```\na\n\nb\n```\nx"), [(0, 4)]);
    assert_eq!(fold_ends("- a\n  - b\n  - c\n- d"), [(0, 2)]);
    assert_eq!(fold_ends("one\ntwo"), [(0, 1)]);
    assert_eq!(fold_ends("---\na: 1\n---\nx"), [(0, 2)]);
    assert_eq!(fold_ends("> - # A\n>   b\n\nc"), [(0, 1)]);
}

#[test]
fn folded_lines_are_hidden_and_stepped_over() {
    let mut editor = at("# A|\nb\nc\n# D");
    assert!(editor.fold(0));
    assert_eq!(editor.visible_lines(), [0, 3]);
    editor.move_char(true, false);
    assert_eq!(editor.selection().main().head, 7);
    editor.move_char(false, false);
    assert_eq!(editor.selection().main().head, 3);
    assert_eq!(editor.folds().len(), 1);
}

#[test]
fn folds_open_when_needed() {
    let folded = || {
        let mut editor = at("# A|\nb\nc\n# D");
        editor.fold(0);
        editor
    };
    // A search result inside.
    let mut editor = folded();
    editor.select(Selection::single(Range::new(4, 5)));
    assert!(editor.folds().is_empty());
    // Deleting backwards into it.
    let mut editor = folded();
    editor.select(Selection::cursor(7));
    assert_eq!(editor.folds().len(), 1);
    editor.delete_backward();
    assert!(editor.folds().is_empty());
    assert_eq!(editor.note(), "# A\nb\n\n# D");
    // Editing the line above does not open it.
    let mut editor = folded();
    editor.type_text("x", 0, 0);
    assert_eq!(editor.visible_lines(), [0, 3]);
    assert_eq!(editor.note(), "# Ax\nb\nc\n# D");
}

#[test]
fn folding_moves_a_hidden_cursor_out() {
    let mut editor = at("# A\nb\nc|");
    editor.fold(0);
    assert_eq!(show(&editor), "# A|\nb\nc");
}

#[test]
fn fold_everything() {
    let mut editor = Editor::new("# A\na\n# B\n## C\nc");
    assert!(editor.fold_all());
    assert_eq!(editor.visible_lines(), [0, 2]);
    assert!(editor.unfold_all());
    assert_eq!(editor.visible_lines().len(), 5);
}

fn labels(marked: &str) -> Vec<String> {
    at(marked).completions().map_or(Vec::new(), |c| c.items.into_iter().map(|i| i.label).collect())
}

#[test]
fn completing_html() {
    assert_eq!(labels("a <det|")[0], "<details");
    assert_eq!(labels("<img sr|")[..2], ["src", "srcset"]);
    assert!(!labels("<img src=\"a\" s|").contains(&"src".to_string()));
    assert_eq!(labels("<a target=\"_b|")[0], "_blank");
    assert_eq!(labels("<details><summary>x</|"), ["</summary>", "</details>"]);
    assert!(labels("plain te|").is_empty());
    assert!(labels("`<di|`").is_empty());
    assert!(labels("```\n<di|\n```").is_empty());
    assert!(labels("a <b|\n<c|").is_empty());
}

#[test]
fn finishes_a_link_to_a_note() {
    for (marked, wanted) in [("a [[My|", "a [[My note]]|"), ("a [[My|]] b", "a [[My note]]| b")] {
        let mut editor = at(marked);
        assert_eq!(editor.before_cursor(), Some((0, "a [[My".into())));
        editor.accept_link(4, "My note");
        assert_eq!(show(&editor), wanted);
    }
    assert_eq!(at("`[[My|`").before_cursor(), None);
}

#[test]
fn accepting_a_completion() {
    let mut editor = at("a <det|");
    let from = editor.completions().unwrap().from;
    editor.accept_completion(from, "<details");
    assert_eq!(show(&editor), "a <details|");
}

#[test]
fn tags_close_themselves() {
    assert_eq!(typed("<div|", ">"), "<div>|</div>");
    assert_eq!(typed("<br|", ">"), "<br>|");
    assert_eq!(typed("<div|</div>", ">"), "<div>|</div>");
    assert_eq!(typed("<b>x<|", "/"), "<b>x</b>|");
    assert_eq!(typed("a |b", ">"), "a >|b");
    assert_eq!(typed("```\n<div|\n```", ">"), "```\n<div>|\n```");
}

#[test]
fn growing_the_selection() {
    let mut editor = at("- a **b|c** d\n- e");
    let mut sizes = Vec::new();
    for _ in 0..4 {
        editor.select_parent();
        let main = editor.selection().main();
        sizes.push(editor.text().slice(main.from(), main.to()).to_owned());
    }
    assert_eq!(sizes, ["**bc**", "a **bc** d", "- a **bc** d", "- a **bc** d\n- e"]);
}

/// Pseudorandom numbers that are the same every run.
struct Dice(u64);

impl Dice {
    fn roll(&mut self, sides: usize) -> usize {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (self.0 >> 33) as usize % sides
    }
}

const SAMPLE: &str = "---\ntitle: T\n---\n# Head *a*\n\nText **bold\nover lines** and `code` é👨‍👩‍👧.\n\n- a\n  - b\n\n    c\n- d\n\
    1. x\n2. y\n\n> quote\n> - in\nlazy\n\n```rust\nfn a() {}\n```\n\n| a | b |\n|---|---|\n| 1 | 2 |\n\n<div class=\"x\">\n\
    <b>hi</b>\n</div>\n\n$$\nx_1\n$$\n\n[l]: http://a.b \"t\"\nTitle\n===\n";

/// Whatever is done to a note, undo gives it back, and the colours that were
/// carried over are the ones a fresh look at the text gives.
#[test]
fn random_edits() {
    for seed in 0..60 {
        let mut dice = Dice(seed);
        let mut editor = Editor::new(SAMPLE);
        let mut steps = 0;
        for _ in 0..60 {
            let mut place = |editor: &Editor| editor.text().clamp(dice.roll(editor.text().len() + 1));
            let (a, b, c) = (place(&editor), place(&editor), place(&editor));
            match dice.roll(3) {
                0 => editor.select(Selection::single(Range::new(a, b.min(a + 9).max(a.saturating_sub(9))))),
                1 => editor.select(Selection::new(vec![Range::cursor(a), Range::cursor(b), Range::cursor(c)], 1)),
                _ => editor.select(Selection::cursor(a)),
            }
            let typed = ["a", "*", "`", "\n", "(", "- ", "> ", "#", "<", ">", "/", "```", "é", " ", "|"];
            let before = editor.note();
            match dice.roll(16) {
                0..=5 => editor.type_text(typed[dice.roll(typed.len())], 0, 0),
                6 | 7 => editor.newline(),
                8 | 9 => editor.delete_backward(),
                10 => editor.move_lines(true),
                11 => editor.delete_lines(),
                12 => editor.toggle_line_comment(),
                13 => editor.copy_lines(false),
                14 => drop(editor.fold(editor.text().line_at(a))),
                _ => editor.indent(false),
            }
            editor.select_parent();
            editor.completions();
            let fresh = Syntax::new(editor.text());
            for (line, (carried, fresh)) in editor.syntax().spans.iter().zip(&fresh.spans).enumerate() {
                assert_eq!(carried, fresh, "seed {seed}, line {line} of {:?}", editor.note());
            }
            assert!(*editor.syntax() == fresh);
            let visible = editor.visible_lines();
            for range in editor.selection().ranges() {
                let line = editor.text().line_at(range.head);
                assert!(visible.contains(&line) || editor.folds().iter().any(|fold| fold.to == range.head));
            }
            steps += usize::from(editor.note() != before);
        }
        let end = editor.note();
        while editor.undo() {
            assert!(*editor.syntax() == Syntax::new(editor.text()));
        }
        assert_eq!(editor.note(), SAMPLE);
        assert!(steps > 10);
        while editor.redo() {}
        assert_eq!(editor.note(), end);
    }
}

#[test]
fn edit_kinds_do_not_mix() {
    let mut editor = at("a|");
    editor.type_text("b", 0, 0);
    editor.replace_selection("c", EditKind::Other);
    editor.undo();
    assert_eq!(editor.note(), "ab");
}
