//! Why a square is safe, or a mine: the smallest set of clues that settles it.
//!
//! To prove a square safe, suppose it is a mine and look for clues that cannot all be met.
//! The smallest such set is found without trying every set. Take any selection of clues that
//! can still be met together under the supposition, extend it until nothing more fits, and
//! look at what was left out: a proof has to contain at least one of those left-out clues,
//! or the extended selection would satisfy all of it. Collecting left-out sets and always
//! trying the smallest selection that hits every one of them closes in on the smallest proof
//! from below, so the first selection that fails to fit is as small as a proof can be.

use crate::board::{Cell, Size, View};
use crate::count::{clues, satisfiable, Clue, Known, Source, Survey, Trouble, Verdict};

/// Picks the fewest clues that hit every set in `misses`, if `left` more are enough.
fn hit(misses: &[Vec<usize>], picked: &mut Vec<usize>, left: usize) -> bool {
    let unhit = misses
        .iter()
        .filter(|m| !m.iter().any(|i| picked.contains(i)))
        .min_by_key(|m| m.len());
    let Some(unhit) = unhit else {
        return true;
    };
    if left == 0 {
        return false;
    }
    for &i in unhit {
        picked.push(i);
        if hit(misses, picked, left - 1) {
            return true;
        }
        picked.pop();
    }
    false
}

/// The fewest of `clues` that cannot all be met, if `limit` or fewer will do.
pub fn smallest_conflict(clues: &[Clue], limit: usize) -> Result<Option<Vec<usize>>, Trouble> {
    let fits = |chosen: &[usize]| {
        let numbers: Vec<&Clue> = chosen
            .iter()
            .map(|&i| &clues[i])
            .filter(|c| c.source != Source::Counter)
            .collect();
        let counter = chosen
            .iter()
            .map(|&i| &clues[i])
            .find(|c| c.source == Source::Counter);
        satisfiable(&numbers, counter)
    };
    let mut misses: Vec<Vec<usize>> = Vec::new();
    let mut size = 0;
    loop {
        let mut picked = Vec::new();
        while !hit(&misses, &mut picked, size) {
            size += 1;
            if size > limit {
                return Ok(None);
            }
        }
        if !fits(&picked)? {
            picked.sort_unstable();
            return Ok(Some(picked));
        }
        let mut missed = Vec::new();
        for i in 0..clues.len() {
            if !picked.contains(&i) {
                picked.push(i);
                if !fits(&picked)? {
                    picked.pop();
                    missed.push(i);
                }
            }
        }
        if missed.is_empty() {
            return Ok(None);
        }
        misses.push(missed);
    }
}

/// The fewest clues that force `cell` to be a mine, or to be clear, if `limit` or fewer do.
pub fn smallest_proof(
    numbers: &[Clue],
    counter: Option<&Clue>,
    cell: usize,
    mine: bool,
    limit: usize,
) -> Result<Option<Vec<Clue>>, Trouble> {
    // Suppose the opposite.
    let suppose = |clue: &Clue| {
        let mut clue = clue.clone();
        if let Some(i) = clue.cells.iter().position(|&c| c == cell) {
            clue.cells.remove(i);
            clue.need -= !mine as i64;
        }
        clue
    };
    let supposed: Vec<Clue> = numbers.iter().map(suppose).collect();
    let counter = counter.map(|c| (c, suppose(c)));

    // The counter reaches everywhere, which makes the search wide. It cannot matter to a
    // proof of n clues if the other n - 1 could not run it short of mines or of squares even
    // if they shared none.
    let mut needs: Vec<i64> = supposed.iter().map(|c| c.need).collect();
    let mut spares: Vec<i64> = supposed
        .iter()
        .map(|c| c.cells.len() as i64 - c.need)
        .collect();
    needs.sort_unstable_by(|a, b| b.cmp(a));
    spares.sort_unstable_by(|a, b| b.cmp(a));

    // The clues of a smallest proof hang together by shared squares, or a part of it would
    // do, and one of them touches the square, or the real board would satisfy them all. So
    // the clues to search for a proof of n are those within n - 1 steps of the square.
    let mut near: Vec<usize> = (0..numbers.len())
        .filter(|&i| numbers[i].cells.contains(&cell))
        .collect();
    let mut edge = 0;
    for size in 1..=limit.min(numbers.len() + 1) {
        let mut pool = near.clone();
        let counts = counter.as_ref().filter(|(_, supposed)| {
            let used: i64 = needs.iter().take(size - 1).sum();
            let spared: i64 = spares.iter().take(size - 1).sum();
            used > supposed.need || supposed.need > supposed.cells.len() as i64 - spared
        });
        if counts.is_some() {
            pool = (0..numbers.len()).collect();
        }
        let mut clues: Vec<Clue> = pool.iter().map(|&i| supposed[i].clone()).collect();
        clues.extend(counts.map(|(_, supposed)| supposed.clone()));
        if let Some(found) = smallest_conflict(&clues, size)? {
            let original = |i: usize| match pool.get(i) {
                Some(&i) => numbers[i].clone(),
                None => counts.expect("the counter comes last").0.clone(),
            };
            return Ok(Some(found.into_iter().map(original).collect()));
        }
        let reached = near.len();
        for i in 0..numbers.len() {
            let shares = |&j: &usize| {
                supposed[j]
                    .cells
                    .iter()
                    .any(|c| supposed[i].cells.contains(c))
            };
            if !near.contains(&i) && near[edge..reached].iter().any(shares) {
                near.push(i);
            }
        }
        edge = reached;
    }
    Ok(None)
}

/// One deduction: some squares settled by some clues, given what was settled before.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Step {
    pub cells: Vec<usize>,
    pub mine: bool,
    /// The clues that settle it, with only the squares in `leans_on` taken off them.
    pub by: Vec<Clue>,
    /// Settled squares the step needs, and whether each is a mine.
    pub leans_on: Vec<(usize, bool)>,
}

impl Step {
    /// The squares leaned on that touch one of the step's numbers. The rest matter only to
    /// the mine count, and late in a game they would be most of the board, so they are
    /// summed up in words instead of getting steps of their own.
    pub fn props(&self, size: Size) -> Vec<(usize, bool)> {
        let touches = |cell: usize| {
            self.by.iter().any(|clue| match clue.source {
                Source::Number(at) => size.around(at).any(|c| c == cell),
                Source::Counter => false,
            })
        };
        let mut props = self.leans_on.clone();
        props.retain(|&(cell, _)| touches(cell));
        props
    }
}

/// What a chain of deductions should end with.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Goal {
    /// Whichever safe square takes the least proving, and of equals the nearest to this one.
    AnySafe { near: usize },
    /// The verdict on this square.
    Settle(usize),
}

/// Works out a chain of deductions that ends with `goal`, using no more clues at once than it
/// has to. Returns `None` if the goal cannot be proved. Flags that are provably right are
/// taken as settled; other flags are ignored.
pub fn derive(view: &View, survey: &Survey, goal: Goal) -> Result<Option<Vec<Step>>, Trouble> {
    let area = view.size.area();
    let provable: Vec<(usize, bool)> = (0..area)
        .filter_map(|c| match survey.verdicts[c]? {
            Verdict::Safe => Some((c, false)),
            Verdict::Mine => Some((c, true)),
            Verdict::Undecided => None,
        })
        .collect();
    let reaches = |cell: usize, mine: bool| match goal {
        Goal::AnySafe { .. } => !mine,
        Goal::Settle(wanted) => cell == wanted,
    };
    if !provable.iter().any(|&(c, mine)| reaches(c, mine)) {
        return Ok(None);
    }

    let mut known = vec![Known::Nothing; area];
    for &(c, mine) in &provable {
        if mine && view.cells[c] == Cell::Flagged && goal != Goal::Settle(c) {
            known[c] = Known::Mine;
        }
    }
    let given = known.clone();

    // Rounds: everything that can be settled from what is known, all at once, then again with
    // that known. More clues at a time are allowed only when a round comes up empty.
    let mut steps: Vec<Step> = Vec::new();
    let mut limit = 1;
    loop {
        let (numbers, counter) = clues(view, &known);
        let mut found: Vec<Step> = Vec::new();
        for &(cell, mine) in &provable {
            if known[cell] != Known::Nothing {
                continue;
            }
            if let Some(by) = smallest_proof(&numbers, counter.as_ref(), cell, mine, limit)? {
                found.push(tighten(view, &known, &given, cell, mine, &by)?);
            }
        }
        if found.is_empty() {
            // All the clues together settle every provable square, so this ends.
            assert!(limit <= numbers.len() + 1, "a provable square has a proof");
            limit += 1;
            continue;
        }
        let best = found
            .iter()
            .filter(|s| reaches(s.cells[0], s.mine))
            .map(|s| trace(view.size, s, &steps))
            .min_by_key(|chain| {
                let clues: usize = chain.iter().map(|s| s.by.len()).sum();
                let apart = match goal {
                    Goal::AnySafe { near } => {
                        let (ax, ay) = view.size.xy(near);
                        let (bx, by) = view.size.xy(chain.last().unwrap().cells[0]);
                        ax.abs_diff(bx).max(ay.abs_diff(by))
                    }
                    Goal::Settle(_) => 0,
                };
                (chain.len(), clues, apart)
            });
        if let Some(mut chain) = best {
            // A hint may as well name every square the last clue settles.
            let last = chain.last_mut().unwrap();
            if last.by.len() == 1 && goal != Goal::Settle(last.cells[0]) {
                for other in &found {
                    if (other.mine, &other.by, &other.leans_on)
                        == (last.mine, &last.by, &last.leans_on)
                        && !last.cells.contains(&other.cells[0])
                    {
                        last.cells.push(other.cells[0]);
                    }
                }
                last.cells.sort_unstable();
            }
            return Ok(Some(chain));
        }
        for step in found {
            known[step.cells[0]] = match step.mine {
                true => Known::Mine,
                false => Known::Safe,
            };
            steps.push(step);
        }
    }
}

/// Whether `sources` still settle `cell` when only `known` is known.
fn settles(
    view: &View,
    known: &[Known],
    sources: &[Source],
    cell: usize,
    mine: bool,
) -> Result<Option<Vec<Clue>>, Trouble> {
    let (numbers, counter) = clues(view, known);
    let by: Vec<Clue> = numbers
        .into_iter()
        .chain(counter)
        .filter(|c| sources.contains(&c.source))
        .collect();
    let mut supposed = known.to_vec();
    supposed[cell] = match mine {
        true => Known::Safe,
        false => Known::Mine,
    };
    let (numbers, counter) = clues(view, &supposed);
    let numbers: Vec<&Clue> = numbers
        .iter()
        .filter(|c| sources.contains(&c.source))
        .collect();
    let counter = counter.filter(|c| sources.contains(&c.source));
    Ok((!satisfiable(&numbers, counter.as_ref())?).then_some(by))
}

/// Builds a step that leans on as few settled squares as it can, shedding first the ones that
/// would need steps of their own.
fn tighten(
    view: &View,
    known: &[Known],
    given: &[Known],
    cell: usize,
    mine: bool,
    by: &[Clue],
) -> Result<Step, Trouble> {
    let sources: Vec<Source> = by.iter().map(|c| c.source).collect();
    let touches = |c: usize| {
        sources.iter().any(|s| match *s {
            Source::Number(at) => view.size.around(at).any(|n| n == c),
            Source::Counter => true,
        })
    };
    let mut kept: Vec<Known> = (0..known.len())
        .map(|c| if touches(c) { known[c] } else { Known::Nothing })
        .collect();
    let mut by = by.to_vec();
    for shed_given in [false, true] {
        for c in 0..kept.len() {
            if kept[c] != Known::Nothing && (given[c] != Known::Nothing) == shed_given {
                let was = std::mem::replace(&mut kept[c], Known::Nothing);
                match settles(view, &kept, &sources, cell, mine)? {
                    Some(clues) => by = clues,
                    None => kept[c] = was,
                }
            }
        }
    }
    let leans_on = (0..kept.len())
        .filter(|&c| kept[c] != Known::Nothing)
        .map(|c| (c, kept[c] == Known::Mine))
        .collect();
    Ok(Step {
        cells: vec![cell],
        mine,
        by,
        leans_on,
    })
}

/// The steps that `last` rests on, in order, ending with `last`.
fn trace(size: Size, last: &Step, earlier: &[Step]) -> Vec<Step> {
    let mut chain = vec![last.clone()];
    let mut wanted = last.props(size);
    for step in earlier.iter().rev() {
        if wanted.contains(&(step.cells[0], step.mine)) {
            wanted.extend(step.props(size));
            chain.push(step.clone());
        }
    }
    chain.reverse();
    // A single clue often settles several of the squares at once. That is one step.
    let mut merged: Vec<Step> = Vec::new();
    for step in chain {
        match merged.last_mut() {
            Some(prev)
                if step.by.len() == 1
                    && (prev.mine, &prev.by, &prev.leans_on)
                        == (step.mine, &step.by, &step.leans_on) =>
            {
                prev.cells.extend(step.cells);
            }
            _ => merged.push(step),
        }
    }
    merged
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::count::survey;
    use crate::deal::Rng;
    use crate::explain::{refute, Line};
    use crate::oracle::{
        arrangements, can_be_met, random_position, smallest_by_trying, suppose, unknown,
    };

    #[test]
    fn no_smaller_set_of_clues_would_do() {
        let mut rng = Rng::new(11);
        let mut sizes = [0; 8];
        let mut with_counter = 0;
        for _ in 0..1200 {
            let view = random_position(&mut rng);
            let (numbers, counter) = clues(&view, &unknown(&view));
            let all: Vec<Clue> = numbers.iter().chain(&counter).cloned().collect();
            let closed = view.cells.iter().filter(|c| c.is_closed()).count();
            if all.len() > 7 || closed > 11 {
                continue;
            }
            let survey = survey(&view, &unknown(&view)).unwrap();
            for (verdict, mine) in [(Verdict::Safe, false), (Verdict::Mine, true)] {
                for cell in survey.with(verdict) {
                    let proof = smallest_proof(&numbers, counter.as_ref(), cell, mine, 99)
                        .unwrap()
                        .unwrap_or_else(|| panic!("no proof in\n{}", view.to_text()));
                    let context = || format!("{} in\n{}", view.size.name(cell), view.to_text());
                    assert!(!can_be_met(&suppose(&proof, cell, !mine)), "{}", context());
                    assert_eq!(
                        Some(proof.len()),
                        smallest_by_trying(&all, cell, mine),
                        "{}",
                        context()
                    );
                    sizes[proof.len()] += 1;
                    with_counter += proof.iter().any(|c| c.source == Source::Counter) as usize;
                }
            }
        }
        assert!(
            sizes[1] > 500 && sizes[2] > 100 && sizes[3] > 20,
            "{sizes:?}"
        );
        assert!(
            with_counter > 100,
            "only {with_counter} used the mine count"
        );
    }

    #[test]
    fn a_limit_below_the_smallest_proof_finds_nothing() {
        // The 1-2-1 pattern. A mine at C1 takes two numbers to prove. That B1 is clear takes
        // all three.
        let view = View::parse("# # #\n1 2 1\n. . .\n").unwrap();
        let (numbers, _) = clues(&view, &unknown(&view));
        let size = |cell, mine, limit| {
            let proof = smallest_proof(&numbers, None, cell, mine, limit).unwrap();
            proof.map(|p| p.len())
        };
        assert_eq!((size(2, true, 1), size(2, true, 2)), (None, Some(2)));
        assert_eq!((size(1, false, 2), size(1, false, 3)), (None, Some(3)));
        // A square that is not settled has no proof however many clues are allowed.
        let view = View::parse("# #\n1 1\n").unwrap();
        let (numbers, _) = clues(&view, &unknown(&view));
        assert_eq!(smallest_proof(&numbers, None, 0, true, 99).unwrap(), None);
    }

    #[test]
    fn conflicting_numbers_are_singled_out() {
        // The 3 cannot be: B1 has two closed neighbours that the 1 at A1 shares.
        let view = View::parse("1 3 .\n# # .\n1 1 .\n").unwrap();
        let (numbers, _) = clues(&view, &unknown(&view));
        let conflict = smallest_conflict(&numbers, numbers.len()).unwrap().unwrap();
        let at: Vec<Source> = conflict.iter().map(|&i| numbers[i].source).collect();
        assert_eq!(at, [Source::Number(1)]);
        let fine = View::parse("1 1 .\n# # .\n").unwrap();
        let (numbers, _) = clues(&fine, &unknown(&fine));
        assert_eq!(smallest_conflict(&numbers, 9).unwrap(), None);
    }

    /// Follows an argument line by line, checking that each one is forced by the clues it
    /// names and that the last one is a contradiction.
    fn check_argument(mut clues: Vec<Clue>, lines: &[Line]) {
        let find =
            |clues: &[Clue], s: Source| clues.iter().find(|c| c.source == s).unwrap().clone();
        let forced = |by: &[Clue], cells: &[usize], mine: bool| {
            for &c in cells {
                assert!(can_be_met(by), "a consequence drawn from a contradiction");
                assert!(
                    !can_be_met(&suppose(by, c, !mine)),
                    "not forced: {by:?} on {c}"
                );
            }
        };
        for (i, line) in lines.iter().enumerate() {
            assert_eq!(line.is_contradiction(), i + 1 == lines.len(), "{lines:?}");
            let (mines, clear) = match line {
                Line::Full { clue, clear } => {
                    forced(&[find(&clues, *clue)], clear, false);
                    (vec![], clear.clone())
                }
                Line::Exact { clue, mines } => {
                    forced(&[find(&clues, *clue)], mines, true);
                    (mines.clone(), vec![])
                }
                Line::Overlap {
                    wants,
                    allows,
                    mines,
                    clear,
                    ..
                } => {
                    let both = [find(&clues, *wants), find(&clues, *allows)];
                    forced(&both, mines, true);
                    forced(&both, clear, false);
                    (mines.clone(), clear.clone())
                }
                Line::Cases { cell, mine, clear } => {
                    check_argument(suppose(&clues, *cell, true), mine);
                    check_argument(suppose(&clues, *cell, false), clear);
                    return;
                }
                Line::TooMany { clue, .. } | Line::TooFew { clue, .. } => {
                    assert!(!can_be_met(&[find(&clues, *clue)]));
                    return;
                }
                Line::Clash { wants, allows, .. } => {
                    assert!(!can_be_met(&[find(&clues, *wants), find(&clues, *allows)]));
                    return;
                }
                Line::Short { fewest, left, .. } => {
                    assert!(fewest > left && !can_be_met(&clues));
                    return;
                }
                Line::Glut { most, left, .. } => {
                    assert!(most < left && !can_be_met(&clues));
                    return;
                }
            };
            for c in mines {
                clues = suppose(&clues, c, true);
            }
            for c in clear {
                clues = suppose(&clues, c, false);
            }
        }
        panic!("the argument stops before a contradiction: {lines:?}");
    }

    #[test]
    fn chains_rest_only_on_what_is_shown_and_every_line_follows() {
        let mut rng = Rng::new(12);
        let (mut long, mut argued, mut hopeless) = (0, 0, 0);
        for _ in 0..2500 {
            let mut view = random_position(&mut rng);
            let fits = arrangements(&view);
            // Flag some squares, rightly or wrongly. Wrong flags must not be believed.
            for c in 0..view.size.area() {
                if view.cells[c] == Cell::Closed && rng.below(4) == 0 {
                    view.cells[c] = Cell::Flagged;
                }
            }
            let survey = survey(&view, &unknown(&view)).unwrap();
            let mut goals = vec![Goal::AnySafe { near: 0 }];
            goals.extend(
                (0..view.size.area())
                    .filter(|&c| view.cells[c].is_closed())
                    .map(Goal::Settle),
            );
            for goal in goals {
                let context = || format!("{goal:?} in\n{}", view.to_text());
                let Some(chain) = derive(&view, &survey, goal).unwrap() else {
                    let settled = |c: usize, verdict| survey.verdicts[c] == Some(verdict);
                    match goal {
                        Goal::AnySafe { .. } => {
                            assert!((0..fits[0].len()).all(|c| !settled(c, Verdict::Safe)))
                        }
                        Goal::Settle(c) => assert!(settled(c, Verdict::Undecided), "{}", context()),
                    }
                    hopeless += 1;
                    continue;
                };
                long += (chain.len() > 2) as usize;
                let last = chain.last().unwrap();
                match goal {
                    Goal::AnySafe { .. } => assert!(!last.mine),
                    Goal::Settle(c) => assert_eq!(last.cells, [c], "{}", context()),
                }
                let mut known = unknown(&view);
                for step in &chain {
                    // What a step leans on is true, and unless it matters only to the mine
                    // count it is a right flag or an earlier step.
                    let props = step.props(view.size);
                    let counting = step.by.iter().any(|c| c.source == Source::Counter);
                    for &(c, mine) in &step.leans_on {
                        assert!(fits.iter().all(|f| f[c] == mine), "{}", context());
                        let shown = known[c] != Known::Nothing || view.cells[c] == Cell::Flagged;
                        let name = view.size.name(c);
                        assert!(
                            shown || !props.contains(&(c, mine)),
                            "{name} is news in {}",
                            context()
                        );
                        assert!(shown || counting, "{name} is news in {}", context());
                    }
                    for &cell in &step.cells {
                        assert!(fits.iter().all(|f| f[cell] == step.mine), "{}", context());
                        let supposed = suppose(&step.by, cell, !step.mine);
                        assert!(!can_be_met(&supposed), "{}", context());
                        if step.by.len() > 1 {
                            check_argument(supposed.clone(), &refute(&supposed));
                            argued += 1;
                        }
                        known[cell] = if step.mine { Known::Mine } else { Known::Safe };
                    }
                }
            }
        }
        // Enough of each kind to mean something.
        assert!(
            long > 200 && argued > 500 && hopeless > 1000,
            "{long} {argued} {hopeless}"
        );
    }
}
