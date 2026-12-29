//! Putting a proof into words.

use crate::board::{Cell, Size, View};
use crate::count::{mine_range, Clue, Source};
use crate::proof::Step;

/// One line of an argument that ends in a contradiction.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Line {
    /// The clue has all its mines, so its other squares are clear.
    Full { clue: Source, clear: Vec<usize> },
    /// The clue needs every square it has left, so they are all mines.
    Exact { clue: Source, mines: Vec<usize> },
    /// `wants` must put at least `count` mines in the squares it shares with `allows`, which
    /// is as many as `allows` can take. That settles the squares they do not share.
    Overlap {
        wants: Source,
        allows: Source,
        shared: Vec<usize>,
        count: i64,
        mines: Vec<usize>,
        clear: Vec<usize>,
    },
    /// This square is a mine or it is not, and both ways fail.
    Cases {
        cell: usize,
        mine: Vec<Line>,
        clear: Vec<Line>,
    },
    /// The clue touches more mines than its number.
    TooMany { clue: Source, over: i64 },
    /// The clue needs more mines than it has squares left.
    TooFew {
        clue: Source,
        need: i64,
        left: Vec<usize>,
    },
    /// `wants` must put more mines in the squares it shares with `allows` than it can take.
    Clash {
        wants: Source,
        allows: Source,
        shared: Vec<usize>,
        at_least: i64,
        at_most: i64,
    },
    /// The numbers take at least `fewest` more mines and there are only `left`.
    Short {
        numbers: Vec<Source>,
        fewest: i64,
        left: i64,
    },
    /// There are `left` mines to go in `squares` squares, and the numbers leave room for `most`.
    Glut {
        numbers: Vec<Source>,
        most: i64,
        left: i64,
        squares: usize,
    },
}

impl Line {
    /// Whether the argument is over after this line.
    pub fn is_contradiction(&self) -> bool {
        !matches!(
            self,
            Line::Full { .. } | Line::Exact { .. } | Line::Overlap { .. }
        )
    }

    fn length(&self) -> usize {
        match self {
            Line::Cases { mine, clear, .. } => 2 + total(mine) + total(clear),
            _ => 1,
        }
    }
}

fn total(lines: &[Line]) -> usize {
    lines.iter().map(Line::length).sum()
}

/// Shows that `clues` cannot all be met. They must be a smallest conflict.
pub fn refute(clues: &[Clue]) -> Vec<Line> {
    if let Some(counter) = clues.iter().find(|c| c.source == Source::Counter) {
        // The numbers can be met without the counter, or it would not be needed. So what is
        // wrong is how many mines that takes.
        let numbers: Vec<&Clue> = clues
            .iter()
            .filter(|c| c.source != Source::Counter)
            .collect();
        let (fewest, most) = mine_range(&numbers).expect("the numbers alone can be met");
        let mut covered: Vec<usize> = numbers.iter().flat_map(|c| c.cells.clone()).collect();
        covered.sort_unstable();
        covered.dedup();
        let elsewhere = counter.cells.len() - covered.len();
        let sources = numbers.iter().map(|c| c.source).collect();
        return vec![if counter.need < fewest as i64 {
            Line::Short {
                numbers: sources,
                fewest: fewest as i64,
                left: counter.need,
            }
        } else {
            Line::Glut {
                numbers: sources,
                most: (most + elsewhere) as i64,
                left: counter.need,
                squares: counter.cells.len(),
            }
        }];
    }
    argue(clues.to_vec(), 0)
}

fn argue(mut clues: Vec<Clue>, depth: usize) -> Vec<Line> {
    let mut lines = Vec::new();
    while let Some(line) = from_one(&clues).or_else(|| from_two(&clues)) {
        match &line {
            Line::Full { clear, .. } => assign(&mut clues, &[], clear),
            Line::Exact { mines, .. } => assign(&mut clues, mines, &[]),
            Line::Overlap { mines, clear, .. } => assign(&mut clues, mines, clear),
            _ => {
                lines.push(line);
                return lines;
            }
        }
        lines.push(line);
    }
    // Nothing follows directly, so try a square both ways: the one that makes the shortest
    // argument, or deep inside an argument, where trying them all adds up, just the first.
    let mut cells: Vec<usize> = clues.iter().flat_map(|c| c.cells.clone()).collect();
    cells.sort_unstable();
    cells.dedup();
    if depth > 1 {
        cells.truncate(1);
    }
    let split = cells
        .into_iter()
        .map(|cell| {
            let with = |mine: bool| {
                let mut clues = clues.clone();
                match mine {
                    true => assign(&mut clues, &[cell], &[]),
                    false => assign(&mut clues, &[], &[cell]),
                }
                argue(clues, depth + 1)
            };
            Line::Cases {
                cell,
                mine: with(true),
                clear: with(false),
            }
        })
        .min_by_key(Line::length)
        .expect("a conflict has squares left until it is found");
    lines.push(split);
    lines
}

/// Records settled squares, and brings the clues that touch them to the front so that the
/// argument carries on from where it is.
fn assign(clues: &mut Vec<Clue>, mines: &[usize], clear: &[usize]) {
    let mut changed = Vec::new();
    let mut rest = Vec::new();
    for mut clue in clues.drain(..) {
        let before = clue.cells.len();
        clue.need -= clue.cells.iter().filter(|c| mines.contains(c)).count() as i64;
        clue.cells
            .retain(|c| !mines.contains(c) && !clear.contains(c));
        match clue.cells.len() == before {
            true => rest.push(clue),
            false => changed.push(clue),
        }
    }
    clues.append(&mut changed);
    clues.append(&mut rest);
}

/// Ordered pairs of clues, with the squares only the first has, both have, and only the
/// second has.
fn pairs(
    clues: &[Clue],
) -> impl Iterator<Item = (&Clue, &Clue, Vec<usize>, Vec<usize>, Vec<usize>)> {
    clues.iter().flat_map(move |p| {
        clues
            .iter()
            .filter(move |q| q.source != p.source)
            .map(move |q| {
                let (shared, p_only) = p.cells.iter().partition(|c| q.cells.contains(c));
                let q_only = q
                    .cells
                    .iter()
                    .copied()
                    .filter(|c| !p.cells.contains(c))
                    .collect();
                (p, q, p_only, shared, q_only)
            })
    })
}

/// What a single clue shows: a contradiction if there is one, or else squares it settles.
fn from_one(clues: &[Clue]) -> Option<Line> {
    let broken = clues.iter().find_map(|clue| {
        if clue.need < 0 {
            return Some(Line::TooMany {
                clue: clue.source,
                over: -clue.need,
            });
        }
        (clue.need > clue.cells.len() as i64).then(|| Line::TooFew {
            clue: clue.source,
            need: clue.need,
            left: clue.cells.clone(),
        })
    });
    broken.or_else(|| {
        clues
            .iter()
            .filter(|c| !c.cells.is_empty())
            .find_map(|clue| {
                if clue.need == 0 {
                    return Some(Line::Full {
                        clue: clue.source,
                        clear: clue.cells.clone(),
                    });
                }
                (clue.need == clue.cells.len() as i64).then(|| Line::Exact {
                    clue: clue.source,
                    mines: clue.cells.clone(),
                })
            })
    })
}

/// What two clues show together through the squares they share.
fn from_two(clues: &[Clue]) -> Option<Line> {
    let clash = pairs(clues).find_map(|(p, q, p_only, shared, _)| {
        let at_least = p.need - p_only.len() as i64;
        (at_least > q.need).then_some(Line::Clash {
            wants: p.source,
            allows: q.source,
            shared,
            at_least,
            at_most: q.need,
        })
    });
    clash.or_else(|| {
        pairs(clues).find_map(|(p, q, p_only, shared, q_only)| {
            let count = p.need - p_only.len() as i64;
            let settles = !p_only.is_empty() || !q_only.is_empty();
            (count == q.need && !shared.is_empty() && settles).then_some(Line::Overlap {
                wants: p.source,
                allows: q.source,
                shared,
                count,
                mines: p_only,
                clear: q_only,
            })
        })
    })
}

/// Turns squares, clues and arguments into English.
pub struct Speaker<'a> {
    view: &'a View,
}

fn list(items: &[String]) -> String {
    match items {
        [] => "nothing".into(),
        [one] => one.clone(),
        [most @ .., last] => format!("{} and {last}", most.join(", ")),
    }
}

fn mines(n: i64) -> String {
    match n {
        1 => "1 mine".into(),
        n => format!("{n} mines"),
    }
}

impl<'a> Speaker<'a> {
    pub fn new(view: &'a View) -> Speaker<'a> {
        Speaker { view }
    }

    fn size(&self) -> Size {
        self.view.size
    }

    pub fn squares(&self, cells: &[usize]) -> String {
        list(
            &cells
                .iter()
                .map(|&c| self.size().name(c))
                .collect::<Vec<_>>(),
        )
    }

    fn number(&self, source: Source) -> i64 {
        match source {
            Source::Number(at) => match self.view.cells[at] {
                Cell::Open(n) => n as i64,
                _ => unreachable!("clues come from open squares"),
            },
            Source::Counter => self.view.mines.unwrap_or(0) as i64,
        }
    }

    pub fn clue(&self, source: Source) -> String {
        match source {
            Source::Number(at) if self.number(source) == 0 => {
                format!("the blank at {}", self.size().name(at))
            }
            Source::Number(at) => {
                format!("the {} at {}", self.number(source), self.size().name(at))
            }
            Source::Counter => "the mine count".into(),
        }
    }

    fn clue_list(&self, sources: &[Source]) -> String {
        list(&sources.iter().map(|&s| self.clue(s)).collect::<Vec<_>>())
    }

    fn are(&self, cells: &[usize], what: &str) -> String {
        match cells.len() {
            1 => format!("{} is {what}", self.squares(cells)),
            _ => format!("{} are {what}", self.squares(cells)),
        }
    }

    fn are_mines(&self, cells: &[usize]) -> String {
        match cells.len() {
            1 => self.are(cells, "a mine"),
            _ => self.are(cells, "mines"),
        }
    }

    fn verdict(&self, cells: &[usize], mine: bool) -> String {
        match mine {
            true => self.are_mines(cells),
            false => self.are(cells, "safe"),
        }
    }

    /// Why `step` holds.
    fn reason(&self, step: &Step, out: &mut Vec<(usize, String)>, indent: usize) -> String {
        if let [clue] = &step.by[..] {
            return self.single(step, clue);
        }
        let cell = step.cells[0];
        let mut clues = step.by.clone();
        match step.mine {
            true => assign(&mut clues, &[], &[cell]),
            false => assign(&mut clues, &[cell], &[]),
        }
        let opposite = match step.mine {
            true => self.are(&[cell], "clear"),
            false => self.are_mines(&[cell]),
        };
        let mut text = self.pinned(step);
        let (mines, safe) = self.granted(step);
        let mut given = Vec::new();
        if !mines.is_empty() && text.is_empty() {
            let what = if mines.len() == 1 { "a mine" } else { "mines" };
            given.push(format!("{} {what}", self.squares(&mines)));
        }
        if !safe.is_empty() {
            given.push(format!("{} safe", self.squares(&safe)));
        }
        text.push_str(&match given.is_empty() {
            true => format!("Suppose {opposite}."),
            false => format!("With {}, suppose {opposite}.", given.join(" and ")),
        });
        self.lines(&refute(&clues), &mut text, out, indent);
        text
    }

    /// The mines and the safe squares next to the step's numbers that it takes for granted.
    fn granted(&self, step: &Step) -> (Vec<usize>, Vec<usize>) {
        let (mines, safe): (Vec<_>, Vec<_>) = step
            .props(self.size())
            .into_iter()
            .partition(|&(_, mine)| mine);
        let cells = |of: Vec<(usize, bool)>| of.into_iter().map(|(c, _)| c).collect();
        (cells(mines), cells(safe))
    }

    /// For a step that uses the mine count: how many mines are already taken off it, naming
    /// the ones the player has not flagged as long as they are few.
    fn pinned(&self, step: &Step) -> String {
        if step.by.iter().all(|c| c.source != Source::Counter) {
            return String::new();
        }
        let visible = self.view.cells.iter().filter(|&&c| c == Cell::Mine).count();
        let settled: Vec<usize> = step.leans_on.iter().filter(|l| l.1).map(|l| l.0).collect();
        let unmarked: Vec<usize> = (settled.iter().copied())
            .filter(|&c| self.view.cells[c] != Cell::Flagged)
            .collect();
        let found = visible + settled.len();
        let all = self.number(Source::Counter);
        let including = match unmarked.len() {
            0 => String::new(),
            n if n == found => String::new(),
            1..=6 => format!(", counting {}", self.squares(&unmarked)),
            n => format!(", {n} of them not flagged yet"),
        };
        match found as i64 {
            0 => String::new(),
            1 if all == 1 => format!("The only mine is accounted for{including}. "),
            1 => format!("1 of the {all} mines is accounted for{including}. "),
            n if n == all => format!("All {all} mines are accounted for{including}. "),
            n => format!("{n} of the {all} mines are accounted for{including}. "),
        }
    }

    fn single(&self, step: &Step, clue: &Clue) -> String {
        let held: Vec<usize> = match clue.source {
            Source::Counter => Vec::new(),
            Source::Number(at) => (self.size().around(at))
                .filter(|&c| self.view.cells[c] == Cell::Mine || step.leans_on.contains(&(c, true)))
                .collect(),
        };
        let name = self.clue(clue.source);
        let cells = &clue.cells;
        match (clue.source, step.mine) {
            (Source::Counter, false) => self.pinned(step).trim_end().into(),
            (Source::Counter, true) => {
                let pinned = self.pinned(step);
                let the = match (pinned.is_empty(), clue.need) {
                    (_, 1) => "The last mine has".into(),
                    (true, n) => format!("The {n} mines have"),
                    (false, n) => format!("The other {n} have"),
                };
                format!("{pinned}{the} only {} left to be in.", self.squares(cells))
            }
            (_, false) if held.is_empty() => format!("{} touches no mine.", capital(&name)),
            (_, false) if held.len() == 1 => {
                format!(
                    "{} already touches its mine, {}.",
                    capital(&name),
                    self.squares(&held)
                )
            }
            (_, false) => format!(
                "{} already touches all its mines: {}.",
                capital(&name),
                self.squares(&held)
            ),
            (_, true) => {
                let need = match (clue.need, held.is_empty()) {
                    (1, true) => "its mine".into(),
                    (1, false) => "its last mine".into(),
                    (n, true) => format!("its {n} mines"),
                    (n, false) => format!("its other {n} mines"),
                };
                let touches = match held.is_empty() {
                    true => String::new(),
                    false => format!("touches {} and ", self.squares(&held)),
                };
                let safe = match self.granted(step).1 {
                    safe if safe.is_empty() => String::new(),
                    safe => format!(", with {} safe", self.squares(&safe)),
                };
                format!(
                    "{} {touches}has only {} for {need}{safe}.",
                    capital(&name),
                    self.squares(cells)
                )
            }
        }
    }

    fn lines(
        &self,
        lines: &[Line],
        text: &mut String,
        out: &mut Vec<(usize, String)>,
        indent: usize,
    ) {
        for (i, line) in lines.iter().enumerate() {
            let sentence = match line {
                Line::Full { clue, clear } if self.number(*clue) == 0 => {
                    format!("Next to {}, {}.", self.clue(*clue), self.are(clear, "clear"))
                }
                Line::Full { clue, clear } => format!(
                    "Then {} is full, so {}.",
                    self.clue(*clue),
                    self.are(clear, "clear")
                ),
                Line::Exact { clue, mines } => format!(
                    "Then {} has only {} left, so {}.",
                    self.clue(*clue),
                    self.squares(mines),
                    match mines.len() {
                        1 => "that is a mine",
                        2 => "both are mines",
                        _ => "all of them are mines",
                    }
                ),
                Line::Overlap {
                    wants,
                    allows,
                    shared,
                    count,
                    mines: found,
                    clear,
                } => {
                    let mut so = Vec::new();
                    if !clear.is_empty() {
                        so.push(self.are(clear, "clear"));
                    }
                    if !found.is_empty() {
                        so.push(self.are_mines(found));
                    }
                    format!(
                        "Then {} needs at least {} among {}, which is all {} can take, so {}.",
                        self.clue(*wants),
                        mines(*count),
                        self.squares(shared),
                        self.clue(*allows),
                        so.join(" and ")
                    )
                }
                Line::TooMany { clue, over } => {
                    let touching = self.number(*clue) + over;
                    format!("But now {} touches {}.", self.clue(*clue), mines(touching))
                }
                Line::TooFew { clue, need, left } if left.is_empty() => format!(
                    "But now {} has no square left for {}.",
                    self.clue(*clue),
                    match (need, self.number(*clue)) {
                        (1, 1) => "its mine".into(),
                        (1, _) => "its last mine".into(),
                        (n, all) if *n == all => format!("its {n} mines"),
                        (n, _) => format!("its last {n} mines"),
                    }
                ),
                Line::TooFew { clue, need, left } => format!(
                    "But now {} needs {} and has only {} left.",
                    self.clue(*clue),
                    match *need == self.number(*clue) {
                        true => mines(*need),
                        false => format!("{need} more mines"),
                    },
                    self.squares(left)
                ),
                Line::Clash {
                    wants,
                    allows,
                    shared,
                    at_least,
                    at_most,
                } => format!(
                    "{} {} needs at least {} among {}, {} {} can take only {at_most}.",
                    if i == 0 { "Then" } else { "But now" },
                    self.clue(*wants),
                    mines(*at_least),
                    self.squares(shared),
                    if i == 0 { "but" } else { "and" },
                    self.clue(*allows),
                ),
                Line::Short {
                    numbers,
                    fewest,
                    left,
                } => format!(
                    "That leaves {} for the rest of the board, but {} {} at least {fewest}.",
                    match left {
                        0 => "no mines".into(),
                        n => mines(*n),
                    },
                    self.clue_list(numbers),
                    match numbers.len() {
                        1 => "needs",
                        _ => "need",
                    }
                ),
                Line::Glut {
                    numbers,
                    most,
                    left,
                    squares,
                } => format!(
                    "Then {} have to fit in {squares} closed squares, but {} {} room for only {most}.",
                    mines(*left),
                    self.clue_list(numbers),
                    match numbers.len() {
                        1 => "leaves",
                        _ => "leave",
                    }
                ),
                Line::Cases { cell, mine, clear } => {
                    let name = self.size().name(*cell);
                    text.push_str(&format!(" Now {name} is either a mine or clear."));
                    for (is, lines) in [("is a mine", mine), ("is clear", clear)] {
                        let mut case = String::new();
                        let mut nested = Vec::new();
                        self.lines(lines, &mut case, &mut nested, indent + 2);
                        let case = case.trim_start();
                        let case = ["Then ", "But now ", "Now "]
                            .iter()
                            .find_map(|start| case.strip_prefix(start))
                            .unwrap_or(case);
                        let case = format!("If {name} {is}, {case}");
                        out.push((indent + 2, case));
                        out.append(&mut nested);
                    }
                    continue;
                }
            };
            text.push(' ');
            text.push_str(&sentence);
        }
    }

    /// Names clues that contradict each other.
    pub fn conflict(&self, clues: &[Clue]) -> String {
        let named = |c: &Clue| match c.source {
            Source::Counter => format!("the mine count of {}", self.number(c.source)),
            source => self.clue(source),
        };
        let names = list(&clues.iter().map(named).collect::<Vec<_>>());
        let wrong = match clues {
            [only] => {
                let touched = self.number(only.source) - only.need;
                let could_be = touched + only.cells.len() as i64;
                match (only.source, only.need < 0) {
                    (Source::Number(_), true) => format!("already touches {}", mines(touched)),
                    (Source::Number(_), false) => {
                        let plural = if could_be == 1 { "" } else { "s" };
                        format!("touches only {could_be} square{plural} that could be mines")
                    }
                    (Source::Counter, true) => format!("is too low, with {touched} in view"),
                    (Source::Counter, false) => {
                        format!("is too high, with only {could_be} squares that could be mines")
                    }
                }
            }
            [_, _] => "cannot both be right".into(),
            _ => "cannot all be right".into(),
        };
        format!("no arrangement of mines fits this position: {names} {wrong}")
    }

    /// The whole chain, one paragraph per entry, each with how far to indent it.
    pub fn proof(&self, steps: &[Step]) -> Vec<(usize, String)> {
        let last = steps.last().expect("a proof has at least one step");
        let mut out = Vec::new();
        if let [only] = steps {
            let mut nested = Vec::new();
            let reason = self.reason(only, &mut nested, 0);
            out.push((
                0,
                format!("{}. {reason}", self.verdict(&only.cells, only.mine)),
            ));
            out.append(&mut nested);
            return out;
        }
        out.push((
            0,
            format!(
                "{}, in {} steps.",
                self.verdict(&last.cells, last.mine),
                steps.len()
            ),
        ));
        for (i, step) in steps.iter().enumerate() {
            let mut nested = Vec::new();
            let reason = self.reason(step, &mut nested, 3);
            let claim = self.verdict(&step.cells, step.mine);
            out.push((0, format!("{}. {claim}. {reason}", i + 1)));
            out.append(&mut nested);
        }
        out
    }
}

fn capital(text: &str) -> String {
    let mut chars = text.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

/// Breaks paragraphs into lines of at most `width` characters, indenting each paragraph as
/// asked and the lines after its first by three more if it is numbered.
pub fn wrap(paragraphs: &[(usize, String)], width: usize) -> Vec<String> {
    let mut lines = Vec::new();
    for (indent, text) in paragraphs {
        let numbered = text.split(' ').next().is_some_and(|w| {
            w.strip_suffix('.')
                .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
        });
        let hang = indent + if numbered { 3 } else { 0 };
        let mut line = " ".repeat(*indent);
        let mut empty = true;
        for word in text.split(' ') {
            if !empty && line.chars().count() + 1 + word.chars().count() > width {
                lines.push(std::mem::replace(&mut line, " ".repeat(hang)));
                empty = true;
            }
            if !empty {
                line.push(' ');
            }
            line.push_str(word);
            empty = false;
        }
        lines.push(line);
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::count::survey;
    use crate::oracle::unknown;
    use crate::proof::{derive, Goal};

    /// The proof about `square` in this position, as printed.
    fn why(position: &str, square: &str) -> String {
        let view = View::parse(position).unwrap();
        let survey = survey(&view, &unknown(&view)).unwrap();
        let goal = Goal::Settle(view.size.parse_name(square).unwrap());
        let steps = derive(&view, &survey, goal)
            .unwrap()
            .expect("a provable square");
        wrap(&Speaker::new(&view).proof(&steps), 1000).join("\n")
    }

    #[test]
    fn one_number_speaks_for_itself() {
        assert_eq!(
            why("* 1 #\n1 1 #\n", "C1"),
            "C1 is safe. The 1 at B1 already touches its mine, A1."
        );
        assert_eq!(
            why("* 2 #\n* 2 #\n", "C2"),
            "C2 is safe. The 2 at B1 already touches all its mines: A1 and A2."
        );
        assert_eq!(
            why("# 1 .\n1 1 .\n", "A1"),
            "A1 is a mine. The 1 at B1 has only A1 for its mine."
        );
        assert_eq!(
            why("* 3 #\n1 3 #\n", "C1"),
            "C1 is a mine. The 3 at B1 touches A1 and has only C1 and C2 for its other 2 mines."
        );
        assert_eq!(
            why("# .\n", "A1"),
            "A1 is safe. The blank at B1 touches no mine."
        );
    }

    #[test]
    fn two_numbers_argue_through_the_squares_they_share() {
        // The end of a 1-2 pattern.
        assert_eq!(
            why("# # # #\n1 2 2 1\n", "A1"),
            "A1 is safe, in 2 steps.\n\
             1. B1 is a mine. Suppose B1 is clear. Then the 2 at C2 has only C1 and D1 left, so \
             both are mines. But now the 1 at D2 touches 2 mines.\n\
             2. A1 is safe. The 1 at A2 already touches its mine, B1."
        );
    }

    #[test]
    fn later_steps_name_the_earlier_ones_they_need() {
        let position = "\
            # # # # # # # # #\n\
            # # # # # # # # #\n\
            # # # # # # # # #\n\
            # # # 1 1 1 1 # #\n\
            # # # 1 . . 1 # #\n\
            # # # 1 . . 1 # #\n\
            # # # 1 . . 2 # #\n\
            # # # 1 1 1 1 # #\n\
            # # # # # # # # #\n";
        let proof = why(position, "C6");
        let steps: Vec<&str> = proof.lines().collect();
        assert_eq!(steps[0], "C6 is a mine, in 4 steps.");
        assert_eq!(
            steps[1],
            "1. F9 is safe. Suppose F9 is a mine. Then the 1 at G8 is full, so H7, H8, G9 and H9 \
             are clear. But now the 2 at G7 needs 2 mines and has only H6 left."
        );
        assert_eq!(
            steps[2],
            "2. C7 is safe. With F9 safe, suppose C7 is a mine. Then the 1 at D8 is full, so C8, \
             C9, D9 and E9 are clear. But now the 1 at E8 has no square left for its mine."
        );
        assert_eq!(
            steps[4],
            "4. C6 is a mine. The 1 at D7 has only C6 for its mine, with C7 and C8 safe."
        );
    }

    #[test]
    fn a_square_can_be_tried_both_ways() {
        // Three pairs of squares with one mine each and every square in two pairs: an odd
        // number split evenly. No clue settles anything by itself, nor do two.
        assert_eq!(
            why("* # *\n# 4 #\n3 * 3\n* # *\n", "B1"),
            "B1 is a mine. Suppose B1 is clear. Now A2 is either a mine or clear.\n  \
             If A2 is a mine, the 4 at B2 is full, so C2 is clear. Then the 3 at C3 has only B4 \
             left, so that is a mine. But now the 3 at A3 touches 4 mines.\n  \
             If A2 is clear, the 4 at B2 has only C2 left, so that is a mine. Then the 3 at C3 is \
             full, so B4 is clear. But now the 3 at A3 has no square left for its last mine."
        );
    }

    #[test]
    fn the_mine_count_is_an_argument_too() {
        assert_eq!(
            why("mines: 1\n1 # # #\n1 # # #\n", "D1"),
            "D1 is safe. Suppose D1 is a mine. That leaves no mines for the rest of the board, \
             but the 1 at A1 needs at least 1."
        );
        assert_eq!(
            why("mines: 5\n1 # # #\n1 # # #\n", "D1"),
            "D1 is a mine. Suppose D1 is clear. Then 5 mines have to fit in 5 closed squares, but \
             the 1 at A1 leaves room for only 4."
        );
        assert_eq!(
            why("mines: 1\n* #\n", "B1"),
            "B1 is safe. The only mine is accounted for."
        );
        assert_eq!(
            why("mines: 2\n* # *\n", "B1"),
            "B1 is safe. All 2 mines are accounted for."
        );
        assert_eq!(
            why("mines: 2\n# #\n", "B1"),
            "B1 is a mine. The 2 mines have only A1 and B1 left to be in."
        );
        assert_eq!(
            why("mines: 2\n* #\n", "B1"),
            "B1 is a mine. 1 of the 2 mines is accounted for. The last mine has only B1 left to be in."
        );
    }

    #[test]
    fn mines_already_placed_are_counted_off() {
        // F is a right flag, * is in view, and the 1 at D3 places D4.
        let position = "mines: 3\n\
                        F 1 . . . 1 *\n\
                        1 1 . . . 1 1\n\
                        . . 1 1 1 . .\n\
                        . . 1 # 1 . #\n";
        assert_eq!(
            why(position, "G4"),
            "G4 is safe. The blank at F3 touches no mine."
        );
        let apart = "mines: 3\n\
                     F 1 . 1 # 1 . 1 # #\n\
                     1 1 . 1 1 1 . 1 # #\n";
        assert_eq!(
            why(apart, "J1"),
            "J1 is safe. 2 of the 3 mines are accounted for, counting E1. Suppose J1 is a mine. \
             That leaves no mines for the rest of the board, but the 1 at H1 needs at least 1."
        );
    }

    #[test]
    fn impossible_numbers_are_told_why() {
        let blame = |position: &str| {
            let view = View::parse(position).unwrap();
            let (mut all, counter) = crate::count::clues(&view, &unknown(&view));
            all.extend(counter);
            let conflict = crate::proof::smallest_conflict(&all, all.len())
                .unwrap()
                .unwrap();
            let clues: Vec<Clue> = conflict.iter().map(|&i| all[i].clone()).collect();
            Speaker::new(&view)
                .conflict(&clues)
                .split_once(": ")
                .unwrap()
                .1
                .to_string()
        };
        assert_eq!(
            blame("3 #\n1 1\n"),
            "the 3 at A1 touches only 1 square that could be mines"
        );
        assert_eq!(blame("* 1 *\n"), "the 1 at B1 already touches 2 mines");
        assert_eq!(
            blame("1 1 1\n# # #\n1 3 1\n"),
            "the 1 at A1 and the 3 at B3 cannot both be right"
        );
        assert_eq!(
            blame("mines: 5\n# # .\n"),
            "the mine count of 5 is too high, with only 2 squares that could be mines"
        );
        assert_eq!(
            blame("mines: 1\n* # *\n"),
            "the mine count of 1 is too low, with 2 in view"
        );
        assert_eq!(
            blame("mines: 1\n# 1 . 1 #\n"),
            "the 1 at B1, the 1 at D1 and the mine count of 1 cannot all be right"
        );
    }

    #[test]
    fn lines_are_wrapped_to_the_width_with_steps_hanging() {
        let text = [
            (0, "one two three".to_string()),
            (0, "1. four five six".to_string()),
            (2, "seven eight".to_string()),
        ];
        assert_eq!(
            wrap(&text, 9),
            ["one two", "three", "1. four", "   five", "   six", "  seven", "  eight"]
        );
        // A word that does not fit is left whole.
        assert_eq!(
            wrap(&[(0, "a verylongword b".into())], 5),
            ["a", "verylongword", "b"]
        );
    }
}
