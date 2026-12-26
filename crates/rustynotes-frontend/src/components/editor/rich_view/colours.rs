//! The colours of code. They come from the backend, a moment later, so until
//! then the ones from before the edit are used.

use std::collections::{HashMap, HashSet};

use rustynotes_rich::html::Colour;
use rustynotes_rich::{Kind, Node};

/// Longer code stays plain, because colouring it on every key is slow.
const MAX_CODE: usize = 50_000;
const MAX_KEPT: usize = 200;

/// The language and the code.
pub type Code = (String, String);

#[derive(Default)]
pub struct Colours {
    known: HashMap<Code, Vec<Colour>>,
    /// Asked for, or not there to be had.
    asked: HashSet<Code>,
}

/// The code in a block, if it has a language.
pub fn code_of(node: &Node) -> Option<Code> {
    let Kind::Code { info, .. } = &node.kind else { return None };
    let language = info.split([' ', ',', '{']).next().filter(|language| !language.is_empty())?;
    let code = node.text.text();
    (code.len() <= MAX_CODE && !code.is_empty()).then(|| (language.to_owned(), code))
}

impl Colours {
    /// Adds to `unknown` what has to be asked for.
    pub fn of(&self, node: &Node, unknown: &mut Vec<Code>) -> Vec<Colour> {
        let Some(code) = code_of(node) else { return Vec::new() };
        if let Some(colours) = self.known.get(&code) {
            return colours.clone();
        }
        unknown.push(code.clone());
        // The code this was a moment ago is the one most like it.
        let like = self.known.iter().filter(|((language, _), _)| *language == code.0).map(|((_, old), colours)| {
            let (start, end) = common(old, &code.1);
            (start + end, old, colours)
        });
        match like.max_by_key(|(same, ..)| *same).filter(|(same, ..)| same * 2 > code.1.len()) {
            Some((_, old, colours)) => adapt(old, colours, &code.1),
            None => Vec::new(),
        }
    }

    /// Whether to ask the backend for the colours of `code`.
    pub fn wants(&mut self, code: &Code) -> bool {
        !self.known.contains_key(code) && self.asked.insert(code.clone())
    }

    /// `keep` are the codes that are in the note now.
    pub fn learn(&mut self, code: Code, colours: Vec<Colour>, keep: &HashSet<Code>) {
        if self.known.len() > MAX_KEPT {
            self.known.retain(|code, _| keep.contains(code));
            self.asked.clear();
        }
        self.known.insert(code, colours);
    }
}

/// How many bytes at the start and end are the same.
fn common(old: &str, new: &str) -> (usize, usize) {
    let start: usize = old.chars().zip(new.chars()).take_while(|(a, b)| a == b).map(|(c, _)| c.len_utf8()).sum();
    let (old, new) = (&old[start..], &new[start..]);
    let end = old.chars().rev().zip(new.chars().rev()).take_while(|(a, b)| a == b).map(|(c, _)| c.len_utf8()).sum();
    (start, end)
}

/// The colours of `old` for `new`. What was typed gets the colour of what is
/// before it.
fn adapt(old: &str, colours: &[Colour], new: &str) -> Vec<Colour> {
    let (start, end) = common(old, new);
    let mut out: Vec<Colour> = Vec::new();
    let mut at = 0;
    for (len, class) in colours {
        let (from, to) = (at, at + len);
        at = to;
        let before = to.min(start).saturating_sub(from);
        let after = to.saturating_sub(from.max(old.len() - end));
        let mut keep = before + after;
        if from < start && start <= to || start == 0 && from == 0 {
            keep += new.len() - end - start;
        }
        if keep > 0 {
            out.push((keep, class.clone()));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plain(colours: &[Colour]) -> String {
        colours.iter().map(|(len, class)| format!("{len}{class} ")).collect()
    }

    #[test]
    fn colours_stay_with_their_text() {
        let old = "let a = 1;";
        let colours = vec![(3, "k".to_owned()), (5, String::new()), (1, "n".into()), (1, String::new())];
        assert_eq!(plain(&adapt(old, &colours, "lets a = 1;")), "4k 5 1n 1 ");
        assert_eq!(plain(&adapt(old, &colours, "let a = 12;")), "3k 5 2n 1 ");
        assert_eq!(plain(&adapt(old, &colours, "let = 1;")), "3k 3 1n 1 ");
        assert_eq!(plain(&adapt(old, &colours, "xlet a = 1;")), "4k 5 1n 1 ");
        assert_eq!(plain(&adapt(old, &colours, old)), "3k 5 1n 1 ");
    }
}
