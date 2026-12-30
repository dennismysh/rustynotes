//! When a task is due: a date in its text, as in `- [ ] Call Ann due:2026-12-31`.
//! What Obsidian's plugins write, `📅 2026-12-31` and `[due:: 2026-12-31]`, is
//! read too.

use std::ops::Range;

use crate::template::Moment;

/// As in `2026-12-31`.
const DATE_LENGTH: usize = 10;

/// A due date in some text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Due {
    /// All of it.
    pub at: Range<usize>,
    /// Only the date.
    pub date: Range<usize>,
}

/// The due dates in `text`, in order. Only real dates count.
pub fn find(text: &str) -> Vec<Due> {
    let mut found = Vec::new();
    for (line, _) in text.match_indices('-') {
        // This is the one after the year.
        let Some(start) = line.checked_sub(4) else { continue };
        let date = start..start + DATE_LENGTH;
        if !text.get(date.clone()).is_some_and(|date| Moment::on(date).is_some()) {
            continue;
        }
        let after = &text[date.end..];
        if after.starts_with(|c: char| c.is_alphanumeric() || c == '-') {
            continue;
        }
        let before = text[..start].trim_end_matches(' ');
        let Some(mark) = mark_at_end(before) else { continue };
        let opens = text[..mark].chars().next_back();
        let at = match (opens, after.chars().next()) {
            (Some('['), Some(']')) | (Some('('), Some(')')) => mark - 1..date.end + 1,
            (None, _) => mark..date.end,
            (Some(c), _) if c.is_whitespace() || "([*_~".contains(c) => mark..date.end,
            _ => continue,
        };
        found.push(Due { at, date });
    }
    found
}

/// Where the mark that `text` ends with starts.
fn mark_at_end(text: &str) -> Option<usize> {
    if let Some(before) = text.trim_end_matches('\u{fe0f}').strip_suffix('\u{1f4c5}') {
        return Some(before.len());
    }
    let name = text.strip_suffix("::").or_else(|| text.strip_suffix(':'))?;
    let start = name.len().checked_sub(3)?;
    name.get(start..)?.eq_ignore_ascii_case("due").then_some(start)
}

/// `text` without the due date in it, if it still says something then.
pub fn without(text: &str, date: &str) -> String {
    let due = find(text).into_iter().find(|due| &text[due.date.clone()] == date);
    let left = due.map(|due| format!("{} {}", &text[..due.at.start], &text[due.at.end..]));
    let left = left.map(|left| left.split_whitespace().collect::<Vec<_>>().join(" "));
    left.filter(|left| !left.is_empty()).unwrap_or_else(|| text.to_owned())
}

/// How a due date is written.
pub fn write(date: &str) -> String {
    format!("due:{date}")
}

/// `words` in pieces of only letters or only digits, in lowercase.
fn pieces(words: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut last = ' ';
    for c in words.to_lowercase().chars() {
        if c.is_alphanumeric() {
            match out.last_mut().filter(|_| last.is_alphanumeric() && last.is_numeric() == c.is_numeric()) {
                Some(piece) => piece.push(c),
                None => out.push(c.into()),
            }
        }
        last = c;
    }
    out
}

/// Which of `names` is meant, by its whole name or at least three letters.
fn named(names: &[&str], word: &str) -> Option<usize> {
    let fits = |name: &&str| word.len() >= 3 && name.to_lowercase().starts_with(word);
    names.iter().position(fits)
}

/// The day that `words` mean, such as `tomorrow`, `fri`, `jan 5`, `2 weeks` or
/// `2026-12-31`. A day of the week is the next one, and never today.
pub fn read(words: &str, today: Moment) -> Option<Moment> {
    let words = words.trim();
    if let Some(day) = Moment::on(words) {
        return Some(day);
    }
    if !words.chars().all(|c| c.is_alphanumeric() || " ,.+".contains(c)) {
        return None;
    }
    let pieces = pieces(words);
    let pieces: Vec<&str> = pieces.iter().map(String::as_str).collect();
    let pieces = pieces.strip_prefix(&["in"]).unwrap_or(&pieces);
    let number = |piece: &str| piece.parse::<i64>().ok();
    let weekday = |day: usize| today.plus_days((day as i64 - today.weekday() as i64 - 1).rem_euclid(7) + 1);
    let (month, day, year) = match *pieces {
        ["today"] => return Some(today),
        ["tomorrow" | "tmr" | "tom"] => return Some(today.plus_days(1)),
        ["yesterday"] => return Some(today.plus_days(-1)),
        ["next", "week"] => return Some(weekday(1)),
        [day] => return named(&Moment::DAYS, day).map(weekday),
        [count, unit @ ("d" | "day" | "days" | "w" | "week" | "weeks")] if number(count).is_some() => {
            let days = number(count).filter(|count| *count < 10_000)?;
            return Some(today.plus_days(if unit.starts_with('w') { days * 7 } else { days }));
        }
        [day, month] | [month, day] if number(day).is_some() => (month, day, None),
        [day, "st" | "nd" | "rd" | "th", month] | [month, day, "st" | "nd" | "rd" | "th"] if number(day).is_some() => (month, day, None),
        [day, month, year] | [month, day, year] if number(day).is_some() => (month, day, Some(number(year)?)),
        [day, "st" | "nd" | "rd" | "th", month, year] | [month, day, "st" | "nd" | "rd" | "th", year] => (month, day, Some(number(year)?)),
        _ => return None,
    };
    let month = named(&Moment::MONTHS, month)? + 1;
    let day = number(day)?;
    let in_year = |year: i64| Moment::on(&format!("{year:04}-{month:02}-{day:02}"));
    match year {
        Some(year) => in_year(year),
        // The next one there is. February 29 can take a while.
        None => (today.year()..today.year() + 9).filter_map(in_year).find(|day| today.days_until(*day) >= 0),
    }
}

/// `date`, as in `2026-12-31`, for people.
pub fn say(date: &str, today: Moment) -> String {
    let Some(day) = Moment::on(date) else { return date.to_owned() };
    match today.days_until(day) {
        0 => "Today".into(),
        1 => "Tomorrow".into(),
        -1 => "Yesterday".into(),
        2..=6 => day.format("dddd"),
        _ if day.year() == today.year() => day.format("MMM D"),
        _ => day.format("MMM D, YYYY"),
    }
}

/// `word` with a date in it if it is one like `due:friday`.
fn word_as_date(word: &str, today: Moment) -> Option<String> {
    let day = word.get(..4).filter(|mark| mark.eq_ignore_ascii_case("due:")).map(|_| &word[4..])?;
    // One that says the date already is left alone.
    let day = read(day, today).filter(|_| Moment::on(day).is_none())?;
    Some(write(&day.date()))
}

/// The word that `text` ends with, if it is one like `due:friday`: where it
/// starts, and what to put there.
pub fn typed(text: &str, today: Moment) -> Option<(usize, String)> {
    let start = text.rfind(char::is_whitespace).map_or(0, |at| at + text[at..].chars().next().map_or(0, char::len_utf8));
    Some((start, word_as_date(&text[start..], today)?))
}

/// `text` with a date for each word like `due:friday`.
pub fn fill(text: &str, today: Moment) -> String {
    let word = |word: &str| {
        let bare = word.trim_end();
        word_as_date(bare, today).map_or_else(|| word.to_owned(), |date| date + &word[bare.len()..])
    };
    text.split_inclusive(char::is_whitespace).map(word).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A Wednesday.
    fn today() -> Moment {
        Moment::on("2026-12-30").unwrap()
    }

    #[test]
    fn finds_due_dates() {
        let found = |text: &str| find(text).into_iter().map(|due| (text[due.at].to_owned(), text[due.date].to_owned())).collect::<Vec<_>>();
        let one = |text: &str| match found(text).as_slice() {
            [(at, date)] if date == "2026-12-31" => at.clone(),
            other => panic!("{text}: {other:?}"),
        };
        assert_eq!(one("Call due:2026-12-31, then"), "due:2026-12-31");
        assert_eq!(one("Due: 2026-12-31"), "Due: 2026-12-31");
        assert_eq!(one("a 📅 2026-12-31"), "📅 2026-12-31");
        assert_eq!(one("a 📅\u{fe0f}2026-12-31 b"), "📅\u{fe0f}2026-12-31");
        assert_eq!(one("a [due:: 2026-12-31] b"), "[due:: 2026-12-31]");
        assert_eq!(one("a (due:: 2026-12-31)"), "(due:: 2026-12-31)");
        assert_eq!(one("**due:2026-12-31**"), "due:2026-12-31");
        for none in ["2026-12-31", "due:2026-02-30", "due:2026-12-311", "due:2026-12-31-a", "overdue:2026-12-31", "x.org/?due:2026-12-31", "é-12-31 due:friday", "📅-"] {
            assert!(found(none).is_empty(), "{none}");
        }
        assert_eq!(found("due:2026-12-31 due:2027-01-01").len(), 2);
    }

    #[test]
    fn takes_the_date_out_of_what_a_task_says() {
        assert_eq!(without("Call due:2026-12-31 Ann", "2026-12-31"), "Call Ann");
        assert_eq!(without("due:2026-12-31", "2026-12-31"), "due:2026-12-31");
        assert_eq!(without("Call", "2026-12-31"), "Call");
    }

    #[test]
    fn reads_days() {
        let read = |words: &str| read(words, today()).map(|day| day.date());
        for (words, date) in [
            ("today", "2026-12-30"), ("Tomorrow", "2026-12-31"), ("thu", "2026-12-31"), ("Friday", "2027-01-01"), ("tues", "2027-01-05"),
            ("wed", "2027-01-06"), ("next week", "2027-01-04"), ("3d", "2027-01-02"), ("+3d", "2027-01-02"), ("in 2 weeks", "2027-01-13"),
            ("jan 5", "2027-01-05"), ("5jan", "2027-01-05"), ("Dec 30", "2026-12-30"), ("dec 29", "2027-12-29"), ("January 5th, 2028", "2028-01-05"),
            ("5th sept", "2027-09-05"), ("29 feb", "2028-02-29"), ("2026-01-02", "2026-01-02"), ("5 may 2027", "2027-05-05"), ("mon", "2027-01-04"),
        ] {
            assert_eq!(read(words).as_deref(), Some(date), "{words}");
        }
        for words in ["", "3", "may", "fr", "1/5", "2026-02-30", "feb 30", "jan 5 x", "99999999999999999999d", "99999d", "soon", "jan 0", "é"] {
            assert_eq!(read(words), None, "{words}");
        }
    }

    #[test]
    fn says_days() {
        let days = ["2026-12-30", "2026-12-31", "2026-12-29", "2027-01-05", "2027-01-06", "2026-12-28"];
        assert_eq!(days.map(|day| say(day, today())), ["Today", "Tomorrow", "Yesterday", "Tuesday", "Jan 6, 2027", "Dec 28"]);
    }

    #[test]
    fn makes_dates_of_words() {
        assert_eq!(typed("- [ ] é due:fri", today()), Some((9, "due:2027-01-01".into())));
        assert_eq!(typed("- [ ] a due:fri ", today()), None);
        assert_eq!(typed("- [ ] a due:2026-12-31", today()), None);
        assert_eq!(typed("overdue:fri", today()), None);
        assert_eq!(fill("a Due:tomorrow\nb due:soon due:3d", today()), "a due:2026-12-31\nb due:soon due:2027-01-02");
    }
}
