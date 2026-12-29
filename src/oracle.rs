//! Slow and obvious versions of everything, for the tests to check the fast ones against.
//! Nothing here shares code with what it checks beyond the board itself.

use crate::board::{Cell, Field, Size, View};
use crate::count::{clues, Clue, Known, Source};
use crate::deal::Rng;

pub fn unknown(view: &View) -> Vec<Known> {
    vec![Known::Nothing; view.size.area()]
}

/// Every arrangement of mines that fits, found by trying all of them.
pub fn arrangements(view: &View) -> Vec<Vec<bool>> {
    let closed: Vec<usize> = (0..view.size.area())
        .filter(|&c| view.cells[c].is_closed())
        .collect();
    assert!(
        closed.len() <= 20,
        "too many closed squares to try them all"
    );
    let mut fits = Vec::new();
    for bits in 0u32..1 << closed.len() {
        let mut mined: Vec<bool> = view.cells.iter().map(|&c| c == Cell::Mine).collect();
        for (i, &c) in closed.iter().enumerate() {
            mined[c] = bits >> i & 1 == 1;
        }
        let total = mined.iter().filter(|&&m| m).count();
        let numbers_fit = (0..view.size.area()).all(|c| match view.cells[c] {
            Cell::Open(n) => view.size.around(c).filter(|&d| mined[d]).count() == n as usize,
            _ => true,
        });
        if numbers_fit && view.mines.is_none_or(|m| m == total) {
            fits.push(mined);
        }
    }
    fits
}

/// A random position on a small board: some squares opened, some mines in plain sight.
pub fn random_position(rng: &mut Rng) -> View {
    let size = Size {
        w: 1 + rng.below(5),
        h: 1 + rng.below(4),
    };
    let density = 1 + rng.below(5);
    let opened = 1 + rng.below(9);
    let mined: Vec<bool> = (0..size.area()).map(|_| rng.below(10) < density).collect();
    let cells = (0..size.area())
        .map(|c| match (rng.below(10) < opened, mined[c]) {
            (true, false) => Cell::Open(size.around(c).filter(|&d| mined[d]).count() as u8),
            (true, true) if rng.below(4) == 0 => Cell::Mine,
            _ => Cell::Closed,
        })
        .collect();
    View {
        size,
        mines: (rng.below(4) > 0).then(|| mined.iter().filter(|&&m| m).count()),
        cells,
    }
}

/// Whether some way of placing mines on the squares of `clues` meets them all, by trying every
/// way. Squares that only the counter covers are not placed one by one, just counted.
pub fn can_be_met(clues: &[Clue]) -> bool {
    let numbers: Vec<&Clue> = clues
        .iter()
        .filter(|c| c.source != Source::Counter)
        .collect();
    let counter = clues.iter().find(|c| c.source == Source::Counter);
    let mut cells: Vec<usize> = numbers.iter().flat_map(|c| c.cells.clone()).collect();
    cells.sort_unstable();
    cells.dedup();
    assert!(cells.len() <= 20);
    (0u32..1 << cells.len()).any(|bits| {
        let mined = |c: &usize| bits >> cells.binary_search(c).unwrap() & 1 == 1;
        let used = bits.count_ones() as i64;
        numbers
            .iter()
            .all(|q| q.cells.iter().filter(|c| mined(c)).count() as i64 == q.need)
            && counter.is_none_or(|q| {
                let elsewhere = (q.cells.len() - cells.len()) as i64;
                (0..=elsewhere).contains(&(q.need - used))
            })
    })
}

/// `clues` with `cell` settled one way.
pub fn suppose(clues: &[Clue], cell: usize, mine: bool) -> Vec<Clue> {
    let mut clues = clues.to_vec();
    for clue in &mut clues {
        if clue.cells.contains(&cell) {
            clue.cells.retain(|&c| c != cell);
            clue.need -= mine as i64;
        }
    }
    clues
}

/// The size of the smallest set of clues that settles `cell`, by trying every set.
pub fn smallest_by_trying(all: &[Clue], cell: usize, mine: bool) -> Option<usize> {
    let supposed = suppose(all, cell, !mine);
    (1u32..1 << all.len())
        .filter(|bits| {
            let chosen: Vec<Clue> = (0..all.len())
                .filter(|i| bits >> i & 1 == 1)
                .map(|i| supposed[i].clone())
                .collect();
            !can_be_met(&chosen)
        })
        .map(|bits| bits.count_ones() as usize)
        .min()
}

/// The hardest step of a board, or `None` if it takes a guess: play it with steps of one
/// clue, then of two at most, and so on, taking whichever step on offer `rng` picks.
pub fn grade_by_playing(field: &Field, start: usize, rng: &mut Rng) -> Option<usize> {
    let mines = field.mines();
    for limit in 1.. {
        let mut view = View::closed(field.size, Some(mines));
        let mut known = unknown(&view);
        field.open(&mut view, start);
        let mut stuck_for_good = false;
        while view.cells.iter().filter(|c| c.is_closed()).count() > mines {
            let (numbers, counter) = clues(&view, &known);
            let all: Vec<Clue> = numbers.into_iter().chain(counter).collect();
            let closed: Vec<usize> = (0..field.size.area())
                .filter(|&c| view.cells[c].is_closed() && known[c] == Known::Nothing)
                .collect();
            let sizes: Vec<(usize, usize)> = closed
                .iter()
                .filter_map(|&c| Some((c, smallest_by_trying(&all, c, field.mined[c])?)))
                .collect();
            let on_offer: Vec<usize> = sizes
                .iter()
                .filter(|(_, n)| *n <= limit)
                .map(|&(c, _)| c)
                .collect();
            if on_offer.is_empty() {
                stuck_for_good = sizes.is_empty();
                break;
            }
            let cell = on_offer[rng.below(on_offer.len())];
            match field.mined[cell] {
                true => known[cell] = Known::Mine,
                false => {
                    field.open(&mut view, cell);
                }
            }
        }
        if stuck_for_good {
            return None;
        }
        if view.cells.iter().filter(|c| c.is_closed()).count() == mines {
            return Some(limit);
        }
    }
    unreachable!()
}
