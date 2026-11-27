use regex::Regex;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct SearchMatch {
    pub line: usize,
    pub start: usize,
    pub end: usize,
}

#[derive(Clone, Copy)]
pub(super) enum Direction {
    Forward,
    Backward,
}

pub(super) fn matches<'a>(
    lines: &'a [String],
    regex: &'a Regex,
) -> impl Iterator<Item = SearchMatch> + 'a {
    lines.iter().enumerate().flat_map(move |(line, text)| {
        regex.find_iter(text).map(move |found| SearchMatch {
            line,
            start: found.start(),
            end: found.end(),
        })
    })
}

pub(super) fn visible_matches<'a>(
    line: &'a str,
    regex: &'a Regex,
    start: usize,
    end: usize,
) -> impl Iterator<Item = regex::Match<'a>> + 'a {
    regex
        .find_iter(line)
        .filter(move |found| found.start() < end && found.end() > start)
}

pub(super) fn navigate(
    lines: &[String],
    regex: &Regex,
    line: usize,
    current: Option<SearchMatch>,
    direction: Direction,
    include_line: bool,
) -> Option<SearchMatch> {
    let current = current.filter(|selected| matches(lines, regex).any(|item| item == *selected));
    match (direction, current) {
        (Direction::Forward, Some(selected)) => matches(lines, regex)
            .find(|item| (item.line, item.start) > (selected.line, selected.start))
            .or_else(|| matches(lines, regex).next()),
        (Direction::Backward, Some(selected)) => matches(lines, regex)
            .filter(|item| (item.line, item.start) < (selected.line, selected.start))
            .last()
            .or_else(|| matches(lines, regex).last()),
        (Direction::Forward, None) => matches(lines, regex)
            .find(|item| item.line > line || (include_line && item.line == line))
            .or_else(|| matches(lines, regex).next()),
        (Direction::Backward, None) => matches(lines, regex)
            .filter(|item| item.line < line)
            .last()
            .or_else(|| matches(lines, regex).last()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn navigates_each_occurrence_in_both_directions_and_wraps() {
        let lines = vec!["été été".into(), "vide".into(), "été".into()];
        let re = Regex::new("été").unwrap();
        let first = navigate(&lines, &re, 0, None, Direction::Forward, true).unwrap();
        let second = navigate(&lines, &re, 0, Some(first), Direction::Forward, false).unwrap();
        let third = navigate(&lines, &re, 0, Some(second), Direction::Forward, false).unwrap();
        assert_eq!((first.line, first.start), (0, 0));
        assert_eq!((second.line, second.start), (0, 6));
        assert_eq!((third.line, third.start), (2, 0));
        assert_eq!(
            navigate(&lines, &re, 2, Some(third), Direction::Forward, false),
            Some(first)
        );
        assert_eq!(
            navigate(&lines, &re, 0, Some(first), Direction::Backward, false),
            Some(third)
        );
    }

    #[test]
    fn handles_empty_results_invalidated_selection_and_regex_matches() {
        let lines = vec!["abc 123".into(), "def 456".into()];
        let re = Regex::new(r"\d+").unwrap();
        let stale = SearchMatch {
            line: 9,
            start: 0,
            end: 1,
        };
        assert_eq!(
            navigate(&lines, &re, 0, Some(stale), Direction::Forward, false)
                .unwrap()
                .line,
            1
        );
        assert_eq!(matches(&lines, &re).count(), 2);
        assert_eq!(
            navigate(&[], &re, 20, None, Direction::Backward, false),
            None
        );
        assert_eq!(
            navigate(
                &lines,
                &Regex::new("z").unwrap(),
                99,
                None,
                Direction::Backward,
                false
            ),
            None
        );
    }

    #[test]
    fn visible_matches_keep_the_context_of_the_full_line() {
        let line = "prefix alpha suffix";
        assert_eq!(
            visible_matches(line, &Regex::new("^alpha").unwrap(), 7, 12).count(),
            0
        );
        let regex = Regex::new("alpha").unwrap();
        let matches: Vec<_> = visible_matches(line, &regex, 9, 12).collect();
        assert_eq!((matches[0].start(), matches[0].end()), (7, 12));
    }
}
