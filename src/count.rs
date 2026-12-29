//! Exact reasoning about a position, by counting every arrangement of mines that fits it.
//!
//! Squares touched by the same numbers are interchangeable, so they are handled as one class
//! that holds some number of mines. The classes are swept in order. All that matters about the
//! ones already swept is what each number still needs and how many mines have been used, so
//! partial assignments that agree on those are merged and only their count is kept. The cost
//! follows how many numbers are half-finished at once, not how many arrangements there are.

use crate::board::{Cell, View};
use std::collections::BTreeMap;

/// Something on the board that restricts where mines can be.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Source {
    /// The number on this square.
    Number(usize),
    /// The count of mines still to be found.
    Counter,
}

/// "Exactly `need` of `cells` are mines."
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Clue {
    pub source: Source,
    /// Negative when the board shows more mines than the source allows.
    pub need: i64,
    pub cells: Vec<usize>,
}

/// What has been worked out about a closed square.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Known {
    Nothing,
    Safe,
    Mine,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Trouble {
    /// No arrangement of mines fits.
    Impossible,
    /// The numbers interlock so much that counting would take too much memory.
    Tangled,
}

/// The numbers that still restrict something, given what is known, and the mine counter if the
/// total is known. Squares already worked out are taken off the clues that touch them.
pub fn clues(view: &View, known: &[Known]) -> (Vec<Clue>, Option<Clue>) {
    let state = |c: usize| match view.cells[c] {
        Cell::Mine => Some(true),
        Cell::Open(_) => Some(false),
        Cell::Closed | Cell::Flagged => match known[c] {
            Known::Nothing => None,
            Known::Safe => Some(false),
            Known::Mine => Some(true),
        },
    };
    let clue = |source, total: usize, among: &mut dyn Iterator<Item = usize>| {
        let mut need = total as i64;
        let mut cells = Vec::new();
        for c in among {
            match state(c) {
                None => cells.push(c),
                Some(mine) => need -= mine as i64,
            }
        }
        Clue {
            source,
            need,
            cells,
        }
    };
    let numbers = (0..view.size.area())
        .filter_map(|at| match view.cells[at] {
            Cell::Open(n) => Some(clue(
                Source::Number(at),
                n as usize,
                &mut view.size.around(at),
            )),
            _ => None,
        })
        .filter(|c| !c.cells.is_empty() || c.need != 0)
        .collect();
    let counter = view
        .mines
        .map(|total| clue(Source::Counter, total, &mut (0..view.size.area())));
    (numbers, counter)
}

/// The most counts one sweep may hold. At eight bytes each this is 160 MB, and with the
/// bookkeeping around them a sweep that hits the limit peaks at about 200.
const MOST_COUNTS: usize = 20_000_000;

/// Squares touched by exactly the same clues.
struct Class {
    cells: Vec<usize>,
    clues: Vec<usize>,
}

fn classes(clues: &[&Clue]) -> Vec<Class> {
    let mut touching: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for (i, clue) in clues.iter().enumerate() {
        for &cell in &clue.cells {
            touching.entry(cell).or_default().push(i);
        }
    }
    let mut groups: BTreeMap<Vec<usize>, Vec<usize>> = BTreeMap::new();
    for (cell, by) in touching {
        groups.entry(by).or_default().push(cell);
    }
    let mut waiting: Vec<Class> = groups
        .into_iter()
        .map(|(clues, cells)| Class { cells, clues })
        .collect();

    // Always work on the clue that was started longest ago, so that the half-finished clues
    // form a front moving across the board. Among that clue's classes, next comes the one that
    // leaves the fewest clues half-finished.
    let mut unswept = vec![0; clues.len()];
    for class in &waiting {
        for &q in &class.clues {
            unswept[q] += 1;
        }
    }
    let mut started = vec![usize::MAX; clues.len()];
    let mut ordered = Vec::with_capacity(waiting.len());
    while !waiting.is_empty() {
        let next = (0..waiting.len())
            .min_by_key(|&i| {
                let by = &waiting[i].clues;
                let oldest = by.iter().map(|&q| started[q]).min();
                let starts = by.iter().filter(|&&q| started[q] == usize::MAX).count();
                let finishes = by.iter().filter(|&&q| unswept[q] == 1).count();
                (oldest, starts as i64 - finishes as i64, i)
            })
            .unwrap();
        let class = waiting.remove(next);
        for &q in &class.clues {
            started[q] = started[q].min(ordered.len());
            unswept[q] -= 1;
        }
        ordered.push(class);
    }
    ordered
}

/// Ways to choose k of n, for n up to 8.
fn choose(n: usize, k: usize) -> f64 {
    const ROWS: [[u8; 9]; 9] = [
        [1, 0, 0, 0, 0, 0, 0, 0, 0],
        [1, 1, 0, 0, 0, 0, 0, 0, 0],
        [1, 2, 1, 0, 0, 0, 0, 0, 0],
        [1, 3, 3, 1, 0, 0, 0, 0, 0],
        [1, 4, 6, 4, 1, 0, 0, 0, 0],
        [1, 5, 10, 10, 5, 1, 0, 0, 0],
        [1, 6, 15, 20, 15, 6, 1, 0, 0],
        [1, 7, 21, 35, 35, 21, 7, 1, 0],
        [1, 8, 28, 56, 70, 56, 28, 8, 1],
    ];
    ROWS[n][k] as f64
}

/// Ways to choose 0, 1, ... n of n.
fn binomials(n: usize) -> Vec<f64> {
    let mut row = vec![1.0; n + 1];
    for k in 0..n {
        row[k + 1] = row[k] * (n - k) as f64 / (k + 1) as f64;
    }
    row
}

/// `row[k]`, and zero for a `k` outside the row.
fn pick(row: &[f64], k: i64) -> f64 {
    usize::try_from(k)
        .ok()
        .and_then(|k| row.get(k))
        .copied()
        .unwrap_or(0.0)
}

struct Edge {
    from: usize,
    to: usize,
    mines: usize,
}

struct Layer {
    /// For each state, the number of ways to reach it having used 0, 1, 2... mines.
    ways: Vec<Vec<f64>>,
    /// How this layer's states follow from the previous layer's.
    edges: Vec<Edge>,
}

/// Runs over the classes, returning the states before the first class and after each one.
/// After the last class every clue is satisfied, so there is one state left, or none.
fn sweep(clues: &[&Clue], classes: &[Class]) -> Result<Vec<Layer>, Trouble> {
    let mut room: Vec<i64> = clues.iter().map(|c| c.cells.len() as i64).collect();
    if clues
        .iter()
        .zip(&room)
        .any(|(c, &r)| c.need < 0 || c.need > r)
    {
        return Err(Trouble::Impossible);
    }
    let mut layers = vec![Layer {
        ways: vec![vec![1.0]],
        edges: Vec::new(),
    }];
    // What each number still needs, for every state. At most 8, so a byte will do.
    let mut needs: Vec<Vec<u8>> = vec![clues.iter().map(|c| c.need as u8).collect()];
    let mut held = 0;
    for class in classes {
        let size = class.cells.len();
        for &q in &class.clues {
            room[q] -= size as i64;
        }
        let mut index: BTreeMap<Vec<u8>, usize> = BTreeMap::new();
        let mut layer = Layer {
            ways: Vec::new(),
            edges: Vec::new(),
        };
        for (from, need) in needs.iter().enumerate() {
            let so_far = &layers.last().unwrap().ways[from];
            let by = &class.clues;
            let need_of = |q: usize| i64::from(need[q]);
            let most = by.iter().map(|&q| need_of(q)).fold(size as i64, i64::min);
            let least = by.iter().map(|&q| need_of(q) - room[q]).fold(0, i64::max);
            for mines in least..=most {
                let mut after = need.clone();
                for &q in by {
                    after[q] -= mines as u8;
                }
                let mines = mines as usize;
                let to = *index.entry(after).or_insert_with(|| {
                    layer.ways.push(Vec::new());
                    layer.ways.len() - 1
                });
                let into = &mut layer.ways[to];
                if into.len() < so_far.len() + mines {
                    held += so_far.len() + mines - into.len();
                    into.resize(so_far.len() + mines, 0.0);
                }
                for (used, &ways) in so_far.iter().enumerate() {
                    into[used + mines] += ways * choose(size, mines);
                }
                layer.edges.push(Edge { from, to, mines });
            }
            if held > MOST_COUNTS {
                return Err(Trouble::Tangled);
            }
        }
        if index.is_empty() {
            return Err(Trouble::Impossible);
        }
        needs = vec![Vec::new(); index.len()];
        for (need, at) in index {
            needs[at] = need;
        }
        layers.push(layer);
    }
    Ok(layers)
}

/// Whether some arrangement of mines meets all of `clues`, and `counter` too if it is given.
/// The counter's cells must include those of every clue.
pub fn satisfiable(clues: &[&Clue], counter: Option<&Clue>) -> Result<bool, Trouble> {
    let classes = classes(clues);
    let layers = match sweep(clues, &classes) {
        Ok(layers) => layers,
        Err(Trouble::Impossible) => return Ok(false),
        Err(Trouble::Tangled) => return Err(Trouble::Tangled),
    };
    let Some(counter) = counter else {
        return Ok(true);
    };
    let covered: usize = classes.iter().map(|c| c.cells.len()).sum();
    let elsewhere = (counter.cells.len() - covered) as i64;
    let ways = &layers.last().unwrap().ways[0];
    Ok(ways.iter().enumerate().any(|(used, &w)| {
        let rest = counter.need - used as i64;
        w > 0.0 && (0..=elsewhere).contains(&rest)
    }))
}

/// The fewest and most mines `clues` can take up, or `None` if they cannot all be met.
pub fn mine_range(clues: &[&Clue]) -> Option<(usize, usize)> {
    let layers = sweep(clues, &classes(clues)).ok()?;
    let ways = &layers.last().unwrap().ways[0];
    let fewest = ways.iter().position(|&w| w > 0.0)?;
    let most = ways.iter().rposition(|&w| w > 0.0)?;
    Some((fewest, most))
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Verdict {
    /// No mine here in any arrangement that fits.
    Safe,
    /// A mine here in every arrangement that fits.
    Mine,
    /// Some arrangements have a mine here and some do not.
    Undecided,
}

/// The verdict on every closed square.
#[derive(Clone, Debug)]
pub struct Survey {
    /// `None` for squares that are not closed.
    pub verdicts: Vec<Option<Verdict>>,
    /// The share of arrangements with a mine on each closed square. Zeros unless the total
    /// number of mines is known, since arrangements of different totals cannot be weighed
    /// against each other without it.
    pub risk: Vec<f64>,
    /// How many arrangements fit, all told.
    pub arrangements: f64,
}

impl Survey {
    pub fn with(&self, verdict: Verdict) -> Vec<usize> {
        (0..self.verdicts.len())
            .filter(|&c| self.verdicts[c] == Some(verdict))
            .collect()
    }

    /// The closed square least likely to be a mine.
    pub fn least_risky(&self) -> Option<usize> {
        (0..self.verdicts.len())
            .filter(|&c| self.verdicts[c].is_some())
            .min_by(|&a, &b| self.risk[a].total_cmp(&self.risk[b]))
    }
}

/// Counts every arrangement that fits `view`. Squares in `known` are held to what is known
/// about them, which changes no verdict if the knowledge is right but makes the count faster.
pub fn survey(view: &View, known: &[Known]) -> Result<Survey, Trouble> {
    let (numbers, counter) = clues(view, known);
    let numbers: Vec<&Clue> = numbers.iter().collect();
    let classes = classes(&numbers);
    let layers = sweep(&numbers, &classes)?;

    let area = view.size.area();
    let mut touched = vec![false; area];
    for class in &classes {
        for &c in &class.cells {
            touched[c] = true;
        }
    }
    let open = |c: usize| view.cells[c].is_closed() && known[c] == Known::Nothing;
    let elsewhere: Vec<usize> = (0..area).filter(|&c| open(c) && !touched[c]).collect();

    // Ways to finish the job once the numbers are met and `used` mines are spent.
    let finish = &layers.last().unwrap().ways[0];
    let (tail, rest): (Vec<f64>, i64) = match &counter {
        Some(counter) => {
            let row = binomials(elsewhere.len());
            let tail = (0..finish.len())
                .map(|used| pick(&row, counter.need - used as i64))
                .collect();
            (tail, counter.need)
        }
        None => (vec![1.0; finish.len()], 0),
    };
    let arrangements: f64 = finish.iter().zip(&tail).map(|(w, t)| w * t).sum();
    if arrangements == 0.0 {
        return Err(Trouble::Impossible);
    }

    let mut survey = Survey {
        verdicts: vec![None; area],
        risk: vec![0.0; area],
        arrangements,
    };
    let mut settle = |cell: usize, mine: f64, clear: f64| {
        survey.verdicts[cell] = Some(match (mine > 0.0, clear > 0.0) {
            (true, false) => Verdict::Mine,
            (false, true) => Verdict::Safe,
            _ => Verdict::Undecided,
        });
        if counter.is_some() {
            survey.risk[cell] = mine / (mine + clear);
        }
    };

    // Backwards over the layers: `after[s][m]` is the number of ways to finish from state `s`
    // with `m` mines used. Joined to the ways of getting there, it splits every class's total
    // into arrangements with a mine on a given square and arrangements without.
    let mut after = vec![tail];
    for (i, class) in classes.iter().enumerate().rev() {
        let size = class.cells.len();
        let before = &layers[i].ways;
        let mut earlier: Vec<Vec<f64>> = before.iter().map(|w| vec![0.0; w.len()]).collect();
        let (mut mine, mut clear) = (0.0, 0.0);
        for edge in &layers[i + 1].edges {
            let ways_with = match edge.mines {
                0 => 0.0,
                k => choose(size - 1, k - 1),
            };
            let ways_without = match edge.mines {
                k if k == size => 0.0,
                k => choose(size - 1, k),
            };
            for (used, &ways) in before[edge.from].iter().enumerate() {
                let onward = after[edge.to][used + edge.mines];
                mine += ways * ways_with * onward;
                clear += ways * ways_without * onward;
                earlier[edge.from][used] += choose(size, edge.mines) * onward;
            }
        }
        for &c in &class.cells {
            settle(c, mine, clear);
        }
        after = earlier;
    }

    if !elsewhere.is_empty() {
        let (mut mine, mut clear) = (1.0, 1.0);
        if counter.is_some() {
            let row = binomials(elsewhere.len() - 1);
            let total = |spent: i64| -> f64 {
                (finish.iter().enumerate())
                    .map(|(used, w)| w * pick(&row, rest - used as i64 - spent))
                    .sum()
            };
            (mine, clear) = (total(1), total(0));
        }
        for &c in &elsewhere {
            settle(c, mine, clear);
        }
    }
    for (c, known) in known.iter().enumerate() {
        match known {
            _ if !view.cells[c].is_closed() => {}
            Known::Nothing => {}
            Known::Safe => survey.verdicts[c] = Some(Verdict::Safe),
            Known::Mine => {
                survey.verdicts[c] = Some(Verdict::Mine);
                survey.risk[c] = 1.0;
            }
        }
    }
    Ok(survey)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::board::Size;
    use crate::deal::Rng;
    use crate::oracle::{arrangements, random_position, unknown};

    #[test]
    fn agrees_with_brute_force_on_random_positions() {
        let mut rng = Rng::new(1);
        let mut seen = [0; 3];
        for round in 0..3000 {
            let view = random_position(&mut rng);
            let fits = arrangements(&view);
            let survey = survey(&view, &unknown(&view)).expect("the real board fits");
            let context = || format!("round {round}\n{}", view.to_text());
            if view.mines.is_some() {
                assert_eq!(
                    survey.arrangements.round(),
                    fits.len() as f64,
                    "{}",
                    context()
                );
            }
            for c in 0..view.size.area() {
                if !view.cells[c].is_closed() {
                    assert_eq!(survey.verdicts[c], None);
                    continue;
                }
                let mined = fits.iter().filter(|f| f[c]).count();
                let verdict = match mined {
                    0 => Verdict::Safe,
                    n if n == fits.len() => Verdict::Mine,
                    _ => Verdict::Undecided,
                };
                seen[verdict as usize] += 1;
                assert_eq!(survey.verdicts[c], Some(verdict), "{}", context());
                if view.mines.is_some() {
                    let share = mined as f64 / fits.len() as f64;
                    assert!((survey.risk[c] - share).abs() < 1e-9, "{}", context());
                }
            }
        }
        assert!(seen.iter().all(|&n| n > 1000), "lopsided sample: {seen:?}");
    }

    #[test]
    fn impossible_positions_are_recognised() {
        let mut rng = Rng::new(2);
        let mut impossible = 0;
        for _ in 0..3000 {
            // Nudge one number so that most positions stop making sense.
            let mut view = random_position(&mut rng);
            let c = rng.below(view.size.area());
            if let Cell::Open(n) = view.cells[c] {
                view.cells[c] = Cell::Open((n + 1) % 9);
            }
            let fits = arrangements(&view);
            match survey(&view, &unknown(&view)) {
                Ok(_) => assert!(!fits.is_empty(), "{}", view.to_text()),
                Err(trouble) => {
                    assert_eq!(trouble, Trouble::Impossible);
                    assert!(fits.is_empty(), "{}", view.to_text());
                    impossible += 1;
                }
            }
        }
        assert!(impossible > 500, "only {impossible} impossible positions");
    }

    #[test]
    fn the_mine_count_alone_can_settle_a_square() {
        // The 1s need a mine in column B, and there is only one to be had.
        let view = View::parse("mines: 1\n1 # # #\n1 # # #\n").unwrap();
        let survey = survey(&view, &unknown(&view)).unwrap();
        assert_eq!(survey.verdicts[1], Some(Verdict::Undecided));
        assert_eq!(survey.verdicts[3], Some(Verdict::Safe));
        assert_eq!(survey.risk[1], 0.5);
        assert_eq!(survey.arrangements, 2.0);
    }

    #[test]
    fn an_untouched_board_has_even_risk() {
        let view = View::closed(Size { w: 30, h: 16 }, Some(99));
        let survey = survey(&view, &unknown(&view)).unwrap();
        for c in 0..480 {
            assert!((survey.risk[c] - 99.0 / 480.0).abs() < 1e-12);
        }
        // C(480, 99) = 5.6026e104
        assert!((survey.arrangements.log10() - 104.7484).abs() < 1e-3);
    }

    #[test]
    fn the_largest_board_stays_inside_the_range_of_a_double() {
        let view = View::closed(Size { w: 40, h: 25 }, Some(500));
        let survey = survey(&view, &unknown(&view)).unwrap();
        assert!(survey.arrangements.is_finite());
        assert!((survey.risk[0] - 0.5).abs() < 1e-9);
        // The far tail is one arrangement in 1e299 and must still be seen as possible.
        let view = View::parse(&format!("mines: 1\n1{}\n", "#".repeat(999))).unwrap();
        let survey2 = super::survey(&view, &unknown(&view)).unwrap();
        assert_eq!(survey2.verdicts[1], Some(Verdict::Mine));
        assert_eq!(survey2.verdicts[2], Some(Verdict::Safe));
    }
}
