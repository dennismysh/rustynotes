//! Cursors and selected ranges.

use crate::change::{Changes, Side};

/// A cursor, or a selection dragged from `anchor` to `head`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Range {
    pub anchor: usize,
    pub head: usize,
    /// Where a long line wraps, one position is both the end of a row and the
    /// start of the next. Set to show the cursor at the end of the row.
    pub at_row_end: bool,
}

impl Range {
    pub fn new(anchor: usize, head: usize) -> Self {
        Self { anchor, head, at_row_end: false }
    }

    pub fn cursor(pos: usize) -> Self {
        Self::new(pos, pos)
    }

    pub fn from(&self) -> usize {
        self.anchor.min(self.head)
    }

    pub fn to(&self) -> usize {
        self.anchor.max(self.head)
    }

    pub fn is_empty(&self) -> bool {
        self.anchor == self.head
    }

    /// The head moved, taking the anchor along unless `extend`.
    pub fn moved(&self, head: usize, extend: bool) -> Self {
        Self::new(if extend { self.anchor } else { head }, head)
    }

    pub fn map(&self, changes: &Changes, side: Side) -> Self {
        if self.is_empty() {
            return Self::cursor(changes.map(self.head, side));
        }
        let from = changes.map(self.from(), Side::After);
        let to = changes.map(self.to(), Side::Before).max(from);
        if self.anchor <= self.head {
            Self::new(from, to)
        } else {
            Self::new(to, from)
        }
    }
}

/// One or more ranges in text order that do not overlap.
#[derive(Clone, Debug, PartialEq)]
pub struct Selection {
    ranges: Vec<Range>,
    main: usize,
}

impl Selection {
    pub fn single(range: Range) -> Self {
        Self { ranges: vec![range], main: 0 }
    }

    pub fn cursor(pos: usize) -> Self {
        Self::single(Range::cursor(pos))
    }

    /// `main` is the index in `ranges` of the one that typing and scrolling
    /// follow. Ranges that overlap are joined.
    pub fn new(ranges: Vec<Range>, main: usize) -> Self {
        assert!(main < ranges.len(), "a selection has at least one range");
        let mut order: Vec<usize> = (0..ranges.len()).collect();
        order.sort_by_key(|i| (ranges[*i].from(), ranges[*i].to()));
        let mut joined: Vec<Range> = Vec::with_capacity(ranges.len());
        let mut new_main = 0;
        for i in order {
            let range = ranges[i];
            match joined.last_mut() {
                Some(last)
                    if range.from() < last.to()
                        || (range.from() == last.to() && (range.is_empty() || last.is_empty())) =>
                {
                    let (from, to) = (last.from(), last.to().max(range.to()));
                    // Keep the direction of the one being moved.
                    let lead = if i == main || last.is_empty() { range } else { *last };
                    *last = if lead.head < lead.anchor { Range::new(to, from) } else { Range::new(from, to) };
                }
                _ => joined.push(range),
            }
            if i == main {
                new_main = joined.len() - 1;
            }
        }
        Self { ranges: joined, main: new_main }
    }

    pub fn ranges(&self) -> &[Range] {
        &self.ranges
    }

    pub fn main(&self) -> Range {
        self.ranges[self.main]
    }

    pub fn main_index(&self) -> usize {
        self.main
    }

    pub fn map(&self, changes: &Changes, side: Side) -> Self {
        self.each(|range| range.map(changes, side))
    }

    pub fn each(&self, f: impl FnMut(&Range) -> Range) -> Self {
        Self::new(self.ranges.iter().map(f).collect(), self.main)
    }

    /// With `range` added, as the main one.
    pub fn with(&self, range: Range) -> Self {
        let mut ranges = self.ranges.clone();
        ranges.push(range);
        Self::new(ranges, self.ranges.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overlapping_ranges_join() {
        let selection = Selection::new(vec![Range::new(8, 5), Range::new(0, 2), Range::new(6, 10)], 0);
        assert_eq!(selection.ranges(), [Range::new(0, 2), Range::new(10, 5)]);
        assert_eq!(selection.main_index(), 1);
    }

    #[test]
    fn a_cursor_at_the_edge_of_a_range_joins_it() {
        let selection = Selection::new(vec![Range::new(0, 3), Range::cursor(3)], 1);
        assert_eq!(selection.ranges(), [Range::new(0, 3)]);
    }

    #[test]
    fn neighbouring_ranges_stay_apart() {
        assert_eq!(Selection::new(vec![Range::new(0, 3), Range::new(3, 6)], 0).ranges().len(), 2);
    }
}
