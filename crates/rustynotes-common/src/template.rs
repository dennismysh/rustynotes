//! Filling in templates: a note with `{{title}}`, `{{date}}` and the like in it
//! is the start of other notes. The words are the ones that Obsidian has too.

use serde::{Deserialize, Serialize};

/// A note that others can start from.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Template {
    pub path: String,
    /// Its path in the folder of templates, without the ending.
    pub name: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct Templates {
    /// The folder that they are in, which can be missing. None if no folder of
    /// notes was ever opened.
    pub folder: Option<String>,
    pub list: Vec<Template>,
}

/// Where daily notes and templates are, for the settings.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct DailyInfo {
    pub folder: Option<String>,
    pub templates: Option<String>,
    /// The template of daily notes, if there is one.
    pub template: Option<String>,
}

/// How a new daily note starts without a template.
pub const DAILY: &str = "# {{date:dddd, MMMM D, YYYY}}\n";

/// A template to begin with, that shows what they can do.
pub const EXAMPLE: &str = "# {{title}}\n\n{{date:dddd, MMMM D}} at {{time}}\n\n## Who\n\n- \n\n## Notes\n\n## To do\n\n- [ ] \n";

/// A date and time, wherever the person is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Moment {
    year: i64,
    month: i64,
    day: i64,
    hour: i64,
    minute: i64,
}

impl Moment {
    pub const MONTHS: [&str; 12] =
        ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
    pub const DAYS: [&str; 7] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];

    /// The start of a day, as in `2026-12-29`.
    pub fn on(date: &str) -> Option<Self> {
        Self::parse(&format!("{date} 00:00"))
    }

    pub fn year(self) -> i64 {
        self.year
    }

    /// How many days `other` is after this one. The time doesn't count.
    pub fn days_until(self, other: Self) -> i64 {
        other.number() - self.number()
    }

    /// Reads `2026-12-29 15:06`.
    pub fn parse(time: &str) -> Option<Self> {
        const PATTERN: &str = "0000-00-00 00:00";
        let fits = |(c, wanted): (u8, u8)| if wanted == b'0' { c.is_ascii_digit() } else { c == wanted };
        if time.len() != PATTERN.len() || !time.bytes().zip(PATTERN.bytes()).all(fits) {
            return None;
        }
        let number = |from: usize, to: usize| time[from..to].parse::<i64>().ok();
        let moment = Self { year: number(0, 4)?, month: number(5, 7)?, day: number(8, 10)?, hour: number(11, 13)?, minute: number(14, 16)? };
        // There is no February 30, for one.
        (moment.plus_days(0) == moment && moment.hour < 24 && moment.minute < 60).then_some(moment)
    }

    /// Days since March 1 of the year 0. Years start in March here, so that a
    /// leap day comes last.
    fn number(self) -> i64 {
        let (year, month) = if self.month > 2 { (self.year, self.month - 3) } else { (self.year - 1, self.month + 9) };
        year * 365 + year.div_euclid(4) - year.div_euclid(100) + year.div_euclid(400) + (month * 153 + 2) / 5 + self.day - 1
    }

    pub fn plus_days(self, days: i64) -> Self {
        let number = self.number() + days;
        let era = number.div_euclid(146_097);
        let day = number.rem_euclid(146_097);
        let year = (day - day / 1460 + day / 36_524 - day / 146_096) / 365;
        let day = day - (year * 365 + year / 4 - year / 100);
        let month = (day * 5 + 2) / 153;
        let (year, first) = (era * 400 + year, day - (month * 153 + 2) / 5 + 1);
        let (year, month) = if month < 10 { (year, month + 3) } else { (year + 1, month - 9) };
        Self { year, month, day: first, ..self }
    }

    /// Counted from Sunday.
    pub fn weekday(self) -> usize {
        // March 1 of the year 0 was a Wednesday.
        (self.number() + 3).rem_euclid(7) as usize
    }

    /// As in `2026-12-29`, which is what daily notes are called.
    pub fn date(self) -> String {
        self.format("YYYY-MM-DD")
    }

    /// As in `15:06`.
    pub fn time(self) -> String {
        self.format("HH:mm")
    }

    /// Written like `pattern`, as in `dddd, MMMM D, YYYY`. What is in `[ ]` stays
    /// as it is.
    pub fn format(self, pattern: &str) -> String {
        let hour = (self.hour + 11) % 12 + 1;
        let half = if self.hour < 12 { "am" } else { "pm" };
        let (month, weekday) = (Self::MONTHS[self.month as usize - 1], Self::DAYS[self.weekday()]);
        let ending = match self.day {
            11..=13 => "th",
            day => ["th", "st", "nd", "rd"].get(day as usize % 10).copied().unwrap_or("th"),
        };
        // The longer ones first.
        let parts: [(&str, String); 19] = [
            ("YYYY", format!("{:04}", self.year)),
            ("YY", format!("{:02}", self.year % 100)),
            ("MMMM", month.into()),
            ("MMM", month[..3].into()),
            ("MM", format!("{:02}", self.month)),
            ("M", self.month.to_string()),
            ("dddd", weekday.into()),
            ("ddd", weekday[..3].into()),
            ("Do", format!("{}{ending}", self.day)),
            ("DD", format!("{:02}", self.day)),
            ("D", self.day.to_string()),
            ("HH", format!("{:02}", self.hour)),
            ("H", self.hour.to_string()),
            ("hh", format!("{hour:02}")),
            ("h", hour.to_string()),
            ("mm", format!("{:02}", self.minute)),
            ("m", self.minute.to_string()),
            ("A", half.to_uppercase()),
            ("a", half.into()),
        ];
        let mut out = String::new();
        let mut rest = pattern;
        while let Some(c) = rest.chars().next() {
            if let Some((text, after)) = rest.strip_prefix('[').and_then(|rest| rest.split_once(']')) {
                out.push_str(text);
                rest = after;
            } else if let Some((name, value)) = parts.iter().find(|(name, _)| rest.starts_with(name)) {
                out.push_str(value);
                rest = &rest[name.len()..];
            } else {
                out.push(c);
                rest = &rest[c.len_utf8()..];
            }
        }
        out
    }
}

/// `template` for a note called `title`. What isn't known in `{{ }}` stays.
pub fn fill(template: &str, title: &str, now: Moment) -> String {
    let value = |inside: &str| {
        let (name, pattern) = match inside.split_once(':') {
            Some((name, pattern)) => (name, Some(pattern.trim())),
            None => (inside, None),
        };
        let format = |moment: Moment, usual: &str| Some(moment.format(pattern.filter(|p| !p.is_empty()).unwrap_or(usual)));
        match name.trim().to_lowercase().as_str() {
            "title" if pattern.is_none() => Some(title.to_owned()),
            "date" => format(now, "YYYY-MM-DD"),
            "time" => format(now, "HH:mm"),
            "yesterday" => format(now.plus_days(-1), "YYYY-MM-DD"),
            "tomorrow" => format(now.plus_days(1), "YYYY-MM-DD"),
            _ => None,
        }
    };
    let mut out = String::new();
    let mut rest = template;
    while let Some(at) = rest.find("{{") {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let end = rest.find("}}");
        match end.and_then(|end| Some((value(&rest[2..end])?, end))) {
            Some((value, end)) => {
                out.push_str(&value);
                rest = &rest[end + 2..];
            }
            None => {
                out.push('{');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(time: &str) -> Moment {
        Moment::parse(time).unwrap()
    }

    #[test]
    fn reads_only_real_times() {
        assert_eq!(at("2028-02-29 23:59").date(), "2028-02-29");
        for time in ["2026-02-29 10:00", "2026-13-01 10:00", "2026-00-10 10:00", "2026-01-01 24:00", "2026-01-01", "../../../../a.md", ""] {
            assert_eq!(Moment::parse(time), None, "{time}");
        }
    }

    #[test]
    fn counts_days() {
        let day = |time: &str, days| at(time).plus_days(days).format("YYYY-MM-DD ddd");
        assert_eq!(day("2026-12-31 10:00", 1), "2027-01-01 Fri");
        assert_eq!(day("2028-03-01 10:00", -1), "2028-02-29 Tue");
        assert_eq!(day("2027-03-01 10:00", -1), "2027-02-28 Sun");
        assert_eq!(day("2000-02-28 10:00", 1), "2000-02-29 Tue");
        assert_eq!(day("1970-01-01 00:00", 0), "1970-01-01 Thu");
        // Every day of 400 years comes after the one before.
        let mut now = at("1999-12-31 00:00");
        for _ in 0..146_097 {
            let next = now.plus_days(1);
            assert!(next.number() == now.number() + 1 && next.plus_days(-1) == now && next.date() > now.date());
            now = next;
        }
        assert_eq!(now.date(), "2399-12-31");
    }

    #[test]
    fn writes_dates_like_a_pattern() {
        let time = at("2026-08-03 00:07");
        assert_eq!(time.format("dddd, MMMM Do YYYY [at] h:mm a"), "Monday, August 3rd 2026 at 12:07 am");
        assert_eq!(time.format("ddd D/M/YY HH.mm A é"), "Mon 3/8/26 00.07 AM é");
        let days = ["01", "02", "11", "12", "13", "21", "22", "23", "30"].map(|day| at(&format!("2026-08-{day} 13:00")).format("Do hh"));
        assert_eq!(days, ["1st 01", "2nd 01", "11th 01", "12th 01", "13th 01", "21st 01", "22nd 01", "23rd 01", "30th 01"]);
    }

    #[test]
    fn fills_in_what_it_knows() {
        let fill = |template: &str| fill(template, "Rome", at("2026-12-31 15:06"));
        assert_eq!(fill(DAILY), "# Thursday, December 31, 2026\n");
        assert_eq!(fill("{{title}} {{ Date }} {{time}} {{time:h A}}"), "Rome 2026-12-31 15:06 3 PM");
        assert_eq!(fill("[[{{yesterday}}]] [[{{tomorrow}}]] {{tomorrow:dddd}}"), "[[2026-12-30]] [[2027-01-01]] Friday");
        for same in ["{{mood}}", "{{", "{{date", "}} {{}}", "{a}", "$$\\frac{{x}}{y}$$"] {
            assert_eq!(fill(same), same);
        }
        assert_eq!(fill("{{{title}}}"), "{Rome}");
    }
}
