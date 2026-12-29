//! Dealing boards that can be finished without guessing.

use crate::board::{Cell, Field, Size, View};
use crate::count::{clues, survey, Known, Trouble, Verdict};
use crate::proof::smallest_proof;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;
use std::thread;

/// SplitMix64. Seeds are printed so that boards can be replayed and swapped, so the generator
/// is spelled out here where no library upgrade can change it.
#[derive(Clone)]
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Rng {
        Rng(seed)
    }

    pub fn draw(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    /// A number in 0..n, every one equally likely. Draws from the ragged end of the range,
    /// which would favour small results, are thrown back.
    pub fn below(&mut self, n: usize) -> usize {
        let n = n as u64;
        let fair = u64::MAX - u64::MAX % n;
        loop {
            let x = self.draw();
            if x < fair {
                return (x % n) as usize;
            }
        }
    }
}

/// Lays `mines` at random, every layout equally likely, leaving `start` and the squares
/// around it empty.
pub fn scatter(size: Size, mines: usize, start: usize, rng: &mut Rng) -> Field {
    let clear: Vec<usize> = size.around(start).chain([start]).collect();
    let mut spots: Vec<usize> = (0..size.area()).filter(|c| !clear.contains(c)).collect();
    let mut mined = vec![false; size.area()];
    for i in 0..mines {
        let j = i + rng.below(spots.len() - i);
        spots.swap(i, j);
        mined[spots[i]] = true;
    }
    Field { size, mined }
}

/// A board being worked through by proof alone.
pub struct Walk<'a> {
    field: &'a Field,
    pub view: View,
    pub known: Vec<Known>,
    /// Numbers that may have something new to say.
    fresh: Vec<usize>,
    /// Safe squares still closed.
    left: usize,
}

impl<'a> Walk<'a> {
    pub fn new(field: &'a Field, start: usize) -> Walk<'a> {
        let area = field.size.area();
        let mines = field.mines();
        let mut walk = Walk {
            field,
            view: View::closed(field.size, Some(mines)),
            known: vec![Known::Nothing; area],
            fresh: Vec::new(),
            left: area - mines,
        };
        walk.open(start);
        walk
    }

    pub fn finished(&self) -> bool {
        self.left == 0
    }

    pub fn open(&mut self, cell: usize) {
        for opened in self.field.open(&mut self.view, cell) {
            self.left -= 1;
            self.fresh.push(opened);
            self.stir(opened);
        }
    }

    pub fn mark(&mut self, cell: usize) {
        if self.known[cell] == Known::Nothing {
            self.known[cell] = Known::Mine;
            self.stir(cell);
        }
    }

    fn stir(&mut self, cell: usize) {
        for near in self.field.size.around(cell) {
            if matches!(self.view.cells[near], Cell::Open(n) if n > 0) {
                self.fresh.push(near);
            }
        }
    }

    /// Follows up everything a single number settles by itself, until nothing more is.
    pub fn follow_single_numbers(&mut self) {
        while let Some(at) = self.fresh.pop() {
            let Cell::Open(number) = self.view.cells[at] else {
                continue;
            };
            let mut need = number as usize;
            let mut unknown = Vec::with_capacity(8);
            for near in self.field.size.around(at) {
                if self.known[near] == Known::Mine {
                    need -= 1;
                } else if self.view.cells[near].is_closed() {
                    unknown.push(near);
                }
            }
            if need == 0 {
                for cell in unknown {
                    self.open(cell);
                }
            } else if need == unknown.len() {
                for cell in unknown {
                    self.mark(cell);
                }
            }
        }
    }

    /// Opens every square that can be proved safe and marks every one that can be proved a
    /// mine. Says whether any was safe.
    pub fn follow_everything(&mut self) -> Result<bool, Trouble> {
        let survey = survey(&self.view, &self.known)?;
        for cell in survey.with(Verdict::Mine) {
            self.mark(cell);
        }
        let safe = survey.with(Verdict::Safe);
        for &cell in &safe {
            self.open(cell);
        }
        Ok(!safe.is_empty())
    }
}

/// Whether the board can be finished from `start` by proof alone.
pub fn solvable(field: &Field, start: usize) -> bool {
    let mut walk = Walk::new(field, start);
    loop {
        walk.follow_single_numbers();
        if walk.finished() {
            return true;
        }
        if walk.follow_everything() != Ok(true) {
            return false;
        }
    }
}

/// How many clues have to be combined at the hardest point of a solvable board, if every step
/// is the easiest one on offer. Learning more never spoils a proof, so nothing is lost by
/// taking a step early, and the answer does not depend on the order of the steps.
pub fn grade(field: &Field, start: usize) -> Result<usize, Trouble> {
    let mut walk = Walk::new(field, start);
    let mut grade = 1;
    loop {
        walk.follow_single_numbers();
        if walk.finished() {
            return Ok(grade);
        }
        let survey = survey(&walk.view, &walk.known)?;
        let (numbers, counter) = clues(&walk.view, &walk.known);
        let mut provable: Vec<(usize, bool)> = Vec::new();
        provable.extend(survey.with(Verdict::Safe).into_iter().map(|c| (c, false)));
        provable.extend(survey.with(Verdict::Mine).into_iter().map(|c| (c, true)));
        provable.retain(|&(c, _)| walk.known[c] == Known::Nothing);
        assert!(!provable.is_empty(), "only solvable boards have a grade");
        let mut step = None;
        while step.is_none() {
            for &(cell, mine) in &provable {
                if smallest_proof(&numbers, counter.as_ref(), cell, mine, grade)?.is_some() {
                    step = Some((cell, mine));
                    break;
                }
            }
            if step.is_none() {
                assert!(grade <= numbers.len(), "a provable square has a proof");
                grade += 1;
            }
        }
        match step {
            Some((cell, true)) => walk.mark(cell),
            Some((cell, false)) => walk.open(cell),
            None => unreachable!(),
        }
    }
}

/// How many layouts to try before giving up. A count and not a time limit, so that a seed
/// gives the same answer on every machine.
pub const TRIES: usize = 50_000;

pub struct Deal {
    pub field: Field,
    pub grade: usize,
    /// How many layouts were tried, this one included.
    pub tries: usize,
}

/// The layout of one try. Each has its own generator, so tries can be made in any order.
/// The seed is scrambled first: SplitMix64 streams whose seeds are close would otherwise be
/// the same for different pairs of seed and try.
fn layout(size: Size, mines: usize, start: usize, seed: u64, index: usize) -> Field {
    let mut rng = Rng::new(Rng::new(seed).draw() ^ index as u64);
    scatter(size, mines, start, &mut rng)
}

/// Deals a board that can be finished from `start` by proof alone, and whose hardest step
/// combines exactly `wanted` clues if that is given.
///
/// Layouts are drawn at random and thrown away until one passes, so every layout that would
/// pass is equally likely. The tries are shared between threads. The first that passes wins,
/// first by number and not by time, so the threads do not change the outcome.
pub fn deal(
    size: Size,
    mines: usize,
    start: usize,
    seed: u64,
    wanted: Option<usize>,
) -> Result<Deal, String> {
    check(size, mines)?;
    let next = AtomicUsize::new(0);
    let best = AtomicUsize::new(TRIES);
    let found: Mutex<Option<Deal>> = Mutex::new(None);
    let work = || loop {
        let index = next.fetch_add(1, Ordering::SeqCst);
        // Indices are handed out in order, so everything below the best is taken care of.
        if index >= best.load(Ordering::SeqCst) {
            return;
        }
        let field = layout(size, mines, start, seed, index);
        if !solvable(&field, start) {
            continue;
        }
        let Ok(grade) = grade(&field, start) else {
            continue;
        };
        if wanted.is_none_or(|w| w == grade) {
            let mut found = found.lock().unwrap();
            if index < best.load(Ordering::SeqCst) {
                best.store(index, Ordering::SeqCst);
                *found = Some(Deal {
                    field,
                    grade,
                    tries: index + 1,
                });
            }
        }
    };
    let threads = thread::available_parallelism()
        .map_or(1, |n| n.get())
        .min(8);
    thread::scope(|scope| {
        for _ in 0..threads {
            scope.spawn(work);
        }
    });
    found.into_inner().unwrap().ok_or_else(|| {
        let board = format!("{size} board with {mines} mines");
        match wanted {
            Some(grade) => format!("no {board} turned up at grade {grade} in {TRIES} tries"),
            None => format!(
                "no {board} turned up that needs no guessing in {TRIES} tries: use fewer mines"
            ),
        }
    })
}

/// Whether `mines` leave room for a first move that opens an area anywhere on the board.
pub fn check(size: Size, mines: usize) -> Result<(), String> {
    let most = size.area().saturating_sub(size.w.min(3) * size.h.min(3));
    if mines == 0 {
        Err("a board needs at least one mine".into())
    } else if mines > most {
        Err(format!(
            "{mines} mines are too many for {size}: the first move opens an area, which leaves room for {most}"
        ))
    } else {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::oracle::{grade_by_playing, unknown};

    #[test]
    fn the_generator_is_splitmix64() {
        // Published outputs for this seed.
        let mut rng = Rng::new(1234567);
        let first: Vec<u64> = (0..5).map(|_| rng.draw()).collect();
        assert_eq!(
            first,
            [
                6457827717110365317,
                3203168211198807973,
                9817491932198370423,
                4593380528125082431,
                16408922859458223821
            ]
        );
    }

    #[test]
    fn small_ranges_are_covered_evenly() {
        let mut rng = Rng::new(3);
        let mut counts = [0; 7];
        for _ in 0..70_000 {
            counts[rng.below(7)] += 1;
        }
        // Six degrees of freedom: 22.5 is exceeded once in a thousand seeds.
        let chi: f64 = counts
            .iter()
            .map(|&n| (n as f64 - 10_000.0).powi(2) / 10_000.0)
            .sum();
        assert!(chi < 22.5, "{counts:?}");
    }

    #[test]
    fn mines_keep_clear_of_the_first_square() {
        let size = Size { w: 5, h: 4 };
        let mut rng = Rng::new(4);
        for start in 0..size.area() {
            let room = size.area() - size.around(start).count() - 1;
            for mines in [1, room] {
                let field = scatter(size, mines, start, &mut rng);
                assert_eq!(field.mines(), mines);
                assert!(!field.mined[start]);
                assert_eq!(field.number(start), 0);
            }
        }
    }

    /// Small boards whose every arrangement can be tried.
    fn small_boards(count: usize, seed: u64) -> impl Iterator<Item = (Field, usize, Rng)> {
        let mut rng = Rng::new(seed);
        (0..count).map(move |_| {
            let size = Size {
                w: 4 + rng.below(2),
                h: 3 + rng.below(2),
            };
            let start = rng.below(size.area());
            let room = size.area() - size.around(start).count() - 1;
            let mines = 1 + rng.below(room.min(6));
            let field = scatter(size, mines, start, &mut rng);
            (field, start, rng.clone())
        })
    }

    #[test]
    fn solvable_and_grade_agree_with_playing_it_out() {
        let (mut guessy, mut grades) = (0, [0; 9]);
        for (field, start, mut rng) in small_boards(1500, 5) {
            let context = || {
                format!(
                    "from {}\n{}",
                    field.size.name(start),
                    field.revealed().to_text()
                )
            };
            let mut view = View::closed(field.size, None);
            field.open(&mut view, start);
            let numbers = view
                .cells
                .iter()
                .filter(|c| matches!(c, Cell::Open(n) if *n > 0))
                .count();
            if numbers > 9 {
                continue;
            }
            let expected = grade_by_playing(&field, start, &mut rng);
            assert_eq!(solvable(&field, start), expected.is_some(), "{}", context());
            match expected {
                Some(expected) => {
                    assert_eq!(grade(&field, start), Ok(expected), "{}", context());
                    grades[expected] += 1;
                }
                None => guessy += 1,
            }
        }
        assert!(
            guessy > 200 && grades[1] > 200 && grades[2] > 50 && grades[3] > 5,
            "{guessy} {grades:?}"
        );
    }

    #[test]
    fn every_layout_that_passes_is_equally_likely() {
        // All ways to put 3 mines on a 4x3 board opened in the corner.
        let size = Size { w: 4, h: 3 };
        let mut passing = Vec::new();
        for bits in 0u32..1 << 12 {
            let mined: Vec<bool> = (0..12).map(|c| bits >> c & 1 == 1).collect();
            let field = Field { size, mined };
            if field.mines() == 3 && !field.mined[0] && field.number(0) == 0 && solvable(&field, 0)
            {
                passing.push(field);
            }
        }
        assert!(passing.len() > 10);
        let mut counts = vec![0.0; passing.len()];
        let expected = 200.0;
        for seed in 0..passing.len() as u64 * expected as u64 {
            let dealt = deal(size, 3, 0, seed, None).unwrap();
            counts[passing.iter().position(|f| *f == dealt.field).unwrap()] += 1.0;
        }
        let chi: f64 = counts
            .iter()
            .map(|n: &f64| (n - expected).powi(2) / expected)
            .sum();
        // About three standard deviations above the mean of a chi-squared distribution.
        let freedom = passing.len() as f64 - 1.0;
        assert!(
            chi < freedom + 3.5 * (2.0 * freedom).sqrt(),
            "chi {chi}, {counts:?}"
        );
    }

    #[test]
    fn threads_do_not_change_what_is_dealt() {
        let size = Size { w: 16, h: 16 };
        for seed in 0..12 {
            for wanted in [None, Some(3)] {
                let dealt = deal(size, 45, 100, seed, wanted).unwrap();
                let first = (0..TRIES)
                    .find(|&i| {
                        let field = layout(size, 45, 100, seed, i);
                        solvable(&field, 100) && wanted.is_none_or(|w| grade(&field, 100) == Ok(w))
                    })
                    .unwrap();
                assert_eq!(dealt.tries, first + 1);
                assert_eq!(dealt.field, layout(size, 45, 100, seed, first));
            }
        }
    }

    #[test]
    fn a_seed_means_the_same_board_forever() {
        // If this fails, everyone's saved seeds have changed.
        let dealt = deal(Size { w: 9, h: 9 }, 10, 40, 7, None).unwrap();
        let text = "\
mines: 10
1 2 * 1 . . . . .
* 2 1 2 1 1 . 1 1
1 2 1 2 * 1 1 2 *
. 1 * 2 1 1 1 * 3
. 1 1 1 . . 1 2 *
1 1 . . . 1 1 2 1
* 1 . . . 1 * 1 .
1 1 . . 1 2 2 1 .
. . . . 1 * 1 . .
";
        assert_eq!(dealt.field.revealed().to_text(), text);
        assert_eq!((dealt.grade, dealt.tries), (1, 1));
    }

    #[test]
    fn hopeless_orders_are_refused() {
        let size = Size { w: 9, h: 9 };
        assert!(check(size, 0).is_err());
        assert!(check(size, 72).is_ok());
        assert!(check(size, 73).unwrap_err().contains("leaves room for 72"));
        assert!(check(Size { w: 3, h: 3 }, 1).is_err());
        assert!(check(Size { w: 1, h: 5 }, 2).is_ok());
        assert!(check(Size { w: 1, h: 5 }, 3).is_err());
        // Room for the mines, but no luck: 60 of 81 squares mined is far too dense.
        let refusal = deal(size, 60, 40, 1, None).err().unwrap();
        assert!(refusal.contains("use fewer mines"), "{refusal}");
        let refusal = deal(size, 1, 40, 1, Some(9)).err().unwrap();
        assert!(refusal.contains("at grade 9"), "{refusal}");
    }

    #[test]
    fn luck_never_leads_to_a_dead_end() {
        // However many extra safe squares are opened, something is provably safe until the end.
        let size = Size { w: 12, h: 10 };
        let mut rng = Rng::new(6);
        for seed in 0..40 {
            let start = rng.below(size.area());
            let field = deal(size, 24, start, seed, None).unwrap().field;
            let mut view = View::closed(size, Some(24));
            // A stray flag can hold back part of the opening. That must not matter either.
            view.cells[(start + 1 + rng.below(size.area() - 1)) % size.area()] = Cell::Flagged;
            field.open(&mut view, start);
            loop {
                let safe: Vec<usize> = (0..size.area())
                    .filter(|&c| view.cells[c].is_closed() && !field.mined[c])
                    .collect();
                if safe.is_empty() {
                    break;
                }
                let survey = survey(&view, &unknown(&view)).unwrap();
                assert!(!survey.with(Verdict::Safe).is_empty(), "{}", view.to_text());
                let lucky = safe[rng.below(safe.len())];
                view.cells[lucky] = Cell::Closed;
                field.open(&mut view, lucky);
            }
        }
    }
}
