//! A game in progress: the rules, and a verdict on every move.

use crate::board::{Cell, Field, Size, View};
use crate::count::{survey, Known, Source, Survey, Trouble, Verdict};
use crate::deal::deal;
use crate::explain::Speaker;
use crate::proof::{derive, Goal, Step};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum State {
    /// Nothing opened yet. The board is dealt around the first move.
    Fresh,
    Playing,
    /// The last move opened this mine.
    Lost(usize),
    /// Given up after a loss, with the board face up.
    Shown,
    Won,
}

/// How the game has gone so far.
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub struct Tally {
    pub moves: usize,
    /// Moves that could not have been proved safe, and were not mines.
    pub guesses: usize,
    pub mines: usize,
    pub hints: usize,
}

pub struct Game {
    seed: u64,
    wanted: Option<usize>,
    field: Option<Field>,
    /// The first square opened. With the seed, it determines the board.
    pub start: Option<usize>,
    pub view: View,
    pub state: State,
    pub tally: Tally,
    /// The hardest step of this board, once it has been dealt.
    pub grade: Option<usize>,
    /// What there is to say about the last move: paragraphs, with how far to indent each.
    pub note: Vec<(usize, String)>,
    /// Squares the note is about, and the numbers it argues from.
    pub about: Vec<usize>,
    pub because: Vec<usize>,
}

impl Game {
    pub fn new(size: Size, mines: usize, seed: u64, wanted: Option<usize>) -> Game {
        Game {
            seed,
            wanted,
            field: None,
            start: None,
            view: View::closed(size, Some(mines)),
            state: State::Fresh,
            tally: Tally::default(),
            grade: None,
            note: vec![(0, "Open any square. The board is dealt around it.".into())],
            about: Vec::new(),
            because: Vec::new(),
        }
    }

    pub fn seed(&self) -> u64 {
        self.seed
    }

    pub fn flags(&self) -> usize {
        self.view
            .cells
            .iter()
            .filter(|&&c| c == Cell::Flagged)
            .count()
    }

    fn say(&mut self, text: impl Into<String>) {
        self.note.push((0, text.into()));
    }

    fn hush(&mut self) {
        self.note.clear();
        self.about.clear();
        self.because.clear();
    }

    fn name(&self, cell: usize) -> String {
        self.view.size.name(cell)
    }

    fn survey(&self) -> Result<Survey, Trouble> {
        survey(&self.view, &vec![Known::Nothing; self.view.size.area()])
    }

    /// Opens a closed square, or everything around a number that has all its flags.
    pub fn open(&mut self, cell: usize) {
        match self.state {
            State::Lost(_) | State::Shown | State::Won => return,
            State::Fresh if self.view.cells[cell] == Cell::Closed => return self.first(cell),
            _ => {}
        }
        let mut around = None;
        let targets = match self.view.cells[cell] {
            Cell::Closed => vec![cell],
            Cell::Flagged => {
                self.hush();
                return self.say(format!(
                    "{} is flagged. Take the flag off to open it.",
                    self.name(cell)
                ));
            }
            Cell::Mine => return,
            Cell::Open(number) => {
                let near: Vec<usize> = self.view.size.around(cell).collect();
                let marked = near
                    .iter()
                    .filter(|&&c| matches!(self.view.cells[c], Cell::Flagged | Cell::Mine))
                    .count();
                let closed: Vec<usize> = near
                    .into_iter()
                    .filter(|&c| self.view.cells[c] == Cell::Closed)
                    .collect();
                if closed.is_empty() {
                    return;
                }
                if marked != number as usize {
                    self.hush();
                    return self.say(format!(
                        "The {number} at {} touches {marked} marked {}. It opens the rest once that is {number}.",
                        self.name(cell),
                        if marked == 1 { "mine" } else { "mines" },
                    ));
                }
                around = Some(cell);
                closed
            }
        };
        self.open_all(targets, around);
    }

    fn first(&mut self, cell: usize) {
        self.hush();
        let mines = self.view.mines.expect("a game knows its mines");
        match deal(self.view.size, mines, cell, self.seed, self.wanted) {
            Err(reason) => self.say(format!(
                "From {}, {reason}. Another square may do better.",
                self.name(cell)
            )),
            Ok(dealt) => {
                dealt.field.open(&mut self.view, cell);
                self.field = Some(dealt.field);
                self.start = Some(cell);
                self.state = State::Playing;
                self.tally.moves = 1;
                self.grade = Some(dealt.grade);
                self.say(match dealt.grade {
                    1 => "Every step on this board follows from a single number.".into(),
                    n => format!("The hardest step on this board combines {n} numbers."),
                });
                self.finish();
            }
        }
    }

    /// Opens `targets`, which are the squares around the number at `around` if that is given.
    fn open_all(&mut self, targets: Vec<usize>, around: Option<usize>) {
        self.hush();
        self.tally.moves += 1;
        let field = self.field.as_ref().expect("a board is dealt before play");
        let hit = targets.iter().copied().find(|&c| field.mined[c]);
        let survey = self.survey();
        match (hit, survey) {
            (Some(mine), survey) => {
                self.tally.mines += 1;
                self.state = State::Lost(mine);
                if let Some(number) = around {
                    let clue = Speaker::new(&self.view).clue(Source::Number(number));
                    self.say(format!("One of the flags around {clue} is wrong."));
                }
                self.explain_loss(mine, survey);
                self.view.cells[mine] = Cell::Mine;
            }
            (None, survey) => {
                if let Ok(survey) = survey {
                    self.note_guess(&targets, &survey);
                }
                let field = self.field.as_ref().unwrap();
                for cell in targets {
                    field.open(&mut self.view, cell);
                }
                self.finish();
            }
        }
    }

    /// Says so if a move that worked out was not one that could be proved.
    fn note_guess(&mut self, targets: &[usize], survey: &Survey) {
        let risky = targets
            .iter()
            .copied()
            .filter(|&c| survey.verdicts[c] != Some(Verdict::Safe))
            .max_by(|&a, &b| survey.risk[a].total_cmp(&survey.risk[b]));
        let Some(risky) = risky else { return };
        self.tally.guesses += 1;
        self.say(format!(
            "That was a guess: {} had a {} chance of being a mine. One you could prove:",
            self.name(risky),
            percent(survey.risk[risky])
        ));
        self.show_safe(risky, survey);
    }

    fn explain_loss(&mut self, mine: usize, survey: Result<Survey, Trouble>) {
        let name = self.name(mine);
        let Ok(survey) = survey else {
            return self.say(format!("{name} was a mine."));
        };
        if survey.verdicts[mine] == Some(Verdict::Mine) {
            self.say(format!("{name} was a mine, and the board said so."));
            if let Ok(Some(steps)) = derive(&self.view, &survey, Goal::Settle(mine)) {
                self.show(&steps);
            }
        } else {
            self.say(format!(
                "{name} was a mine. The chance of that was {}, and you did not have to take it:",
                percent(survey.risk[mine])
            ));
            self.show_safe(mine, &survey);
        }
    }

    fn show_safe(&mut self, near: usize, survey: &Survey) {
        match derive(&self.view, survey, Goal::AnySafe { near }) {
            Ok(Some(steps)) => self.show(&steps),
            Ok(None) => unreachable!("a dealt board always has a provable move"),
            Err(_) => self.say("The position is too tangled to show it."),
        }
    }

    fn show(&mut self, steps: &[Step]) {
        self.note.extend(Speaker::new(&self.view).proof(steps));
        self.about = steps.last().unwrap().cells.clone();
        for clue in steps.iter().flat_map(|s| &s.by) {
            if let Source::Number(at) = clue.source {
                self.because.push(at);
            }
        }
    }

    fn finish(&mut self) {
        let field = self.field.as_ref().unwrap();
        let cleared = (field.mined.iter().zip(&self.view.cells))
            .all(|(&mined, cell)| mined || matches!(cell, Cell::Open(_)));
        if !cleared {
            return;
        }
        self.state = State::Won;
        self.hush();
        for cell in &mut self.view.cells {
            if *cell == Cell::Closed {
                *cell = Cell::Flagged;
            }
        }
        let Tally {
            moves,
            guesses,
            mines,
            hints,
        } = self.tally;
        let mut marks = Vec::new();
        for (n, one, many) in [
            (guesses, "guess", "guesses"),
            (mines, "mine", "mines"),
            (hints, "hint", "hints"),
        ] {
            match n {
                0 => {}
                1 => marks.push(format!("1 {one}")),
                n => marks.push(format!("{n} {many}")),
            }
        }
        let plural = if moves == 1 { "move" } else { "moves" };
        self.say(match marks.is_empty() {
            true => format!("Cleared in {moves} {plural}, every one of them provable."),
            false => format!("Cleared in {moves} {plural}, with {}.", marks.join(", ")),
        });
    }

    pub fn flag(&mut self, cell: usize) {
        if !matches!(self.state, State::Fresh | State::Playing) {
            return;
        }
        let flipped = match self.view.cells[cell] {
            Cell::Closed => Cell::Flagged,
            Cell::Flagged => Cell::Closed,
            _ => return,
        };
        self.view.cells[cell] = flipped;
        if self.state == State::Playing {
            self.hush();
        }
    }

    /// Points out a provably wrong flag if there is one, and otherwise a square that can be
    /// opened, with the proof.
    pub fn hint(&mut self, near: usize) {
        if self.state != State::Playing {
            return;
        }
        self.hush();
        self.tally.hints += 1;
        let survey = match self.survey() {
            Ok(survey) => survey,
            Err(_) => return self.say("This position is too tangled to count."),
        };
        let wrong = survey
            .with(Verdict::Safe)
            .into_iter()
            .find(|&c| self.view.cells[c] == Cell::Flagged);
        match wrong {
            Some(cell) => {
                self.say(format!("The flag at {} is wrong.", self.name(cell)));
                match derive(&self.view, &survey, Goal::Settle(cell)) {
                    Ok(Some(steps)) => self.show(&steps),
                    _ => self.say("The position is too tangled to show why."),
                }
            }
            None => self.show_safe(near, &survey),
        }
    }

    /// After a loss, carries on with the mine left in view.
    pub fn take_back(&mut self) {
        if let State::Lost(mine) = self.state {
            self.state = State::Playing;
            self.hush();
            self.say(format!(
                "Carrying on, with the mine at {} in view.",
                self.name(mine)
            ));
        }
    }

    /// After a loss, turns the whole board up. Flags that were wrong stay where they are.
    pub fn give_up(&mut self) {
        if let (State::Lost(_), Some(field)) = (self.state, &self.field) {
            for (cell, shown) in field.revealed().cells.into_iter().enumerate() {
                let wrong_flag = self.view.cells[cell] == Cell::Flagged && !field.mined[cell];
                if !wrong_flag {
                    self.view.cells[cell] = shown;
                }
            }
            self.state = State::Shown;
            self.hush();
        }
    }
}

/// A chance in per cent. Something undecided is never shown as 0% or 100%.
pub fn percent(chance: f64) -> String {
    let rounded = (chance * 100.0).round();
    if rounded < 1.0 {
        "<1%".into()
    } else if rounded > 99.0 {
        ">99%".into()
    } else {
        format!("{rounded}%")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(game: &Game) -> String {
        game.note
            .iter()
            .map(|(_, t)| t.as_str())
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// A beginner's game with the first move made.
    fn begun(seed: u64) -> Game {
        let mut game = Game::new(Size { w: 9, h: 9 }, 10, seed, None);
        game.open(40);
        assert_eq!(game.state, State::Playing);
        game
    }

    fn mined(game: &Game, cell: usize) -> bool {
        game.field.as_ref().unwrap().mined[cell]
    }

    /// The first closed square with this verdict that is or is not really a mine.
    fn find(game: &Game, verdict: Verdict, mine: bool) -> Option<usize> {
        let survey = game.survey().unwrap();
        survey
            .with(verdict)
            .into_iter()
            .find(|&c| mined(game, c) == mine)
    }

    #[test]
    fn hints_alone_clear_every_board_without_a_guess() {
        for (w, h, mines, games) in [(9, 9, 10, 12), (16, 16, 40, 6), (30, 16, 99, 3)] {
            for seed in 0..games {
                let size = Size { w, h };
                let mut game = Game::new(size, mines, seed, None);
                game.open(size.at(w / 2, h / 2));
                while game.state == State::Playing {
                    game.hint(0);
                    let targets = game.about.clone();
                    assert!(!targets.is_empty(), "{}", text(&game));
                    for cell in targets {
                        game.open(cell);
                    }
                }
                assert_eq!(game.state, State::Won);
                assert_eq!((game.tally.guesses, game.tally.mines), (0, 0));
                assert_eq!(game.flags(), mines, "the mines of a won board are flagged");
                assert!(text(&game).starts_with("Cleared in "), "{}", text(&game));
            }
        }
    }

    #[test]
    fn a_clean_win_says_so() {
        let mut game = begun(1);
        while game.state == State::Playing {
            let safe = find(&game, Verdict::Safe, false).unwrap();
            game.open(safe);
        }
        let moves = game.tally.moves;
        assert_eq!(
            text(&game),
            format!("Cleared in {moves} moves, every one of them provable.")
        );
    }

    #[test]
    fn surviving_a_guess_is_pointed_out() {
        let mut game = (0..)
            .map(begun)
            .find(|g| find(g, Verdict::Undecided, false).is_some())
            .unwrap();
        let lucky = find(&game, Verdict::Undecided, false).unwrap();
        game.open(lucky);
        assert_eq!(game.tally.guesses, 1);
        let said = text(&game);
        assert!(
            said.starts_with(&format!("That was a guess: {} had a ", game.name(lucky))),
            "{said}"
        );
        assert!(
            !mined(&game, game.about[0]),
            "the square it points to is safe"
        );
    }

    #[test]
    fn a_loss_shows_the_safe_square_that_was_there() {
        let mut game = (0..)
            .map(begun)
            .find(|g| find(g, Verdict::Undecided, true).is_some())
            .unwrap();
        let fatal = find(&game, Verdict::Undecided, true).unwrap();
        game.open(fatal);
        assert_eq!(game.state, State::Lost(fatal));
        let said = text(&game);
        assert!(said.contains("you did not have to take it"), "{said}");
        assert!(!mined(&game, game.about[0]));
        // Nothing else happens until the player decides.
        let before = game.view.clone();
        game.open(game.about[0]);
        game.flag(game.about[0]);
        game.hint(0);
        assert_eq!(game.view, before);
        assert_eq!(game.tally.hints, 0);
        // The mine stays in view, and the board can still be finished by proof.
        game.take_back();
        assert_eq!(game.state, State::Playing);
        assert_eq!(game.view.cells[fatal], Cell::Mine);
        while game.state == State::Playing {
            let safe = find(&game, Verdict::Safe, false).unwrap();
            game.open(safe);
        }
        assert!(text(&game).ends_with(", with 1 mine."), "{}", text(&game));
    }

    #[test]
    fn opening_a_provable_mine_shows_the_proof() {
        let mut game = (0..)
            .map(begun)
            .find(|g| find(g, Verdict::Mine, true).is_some())
            .unwrap();
        let fatal = find(&game, Verdict::Mine, true).unwrap();
        let name = game.name(fatal);
        game.open(fatal);
        let said = text(&game);
        assert!(
            said.starts_with(&format!("{name} was a mine, and the board said so.")),
            "{said}"
        );
        assert!(said.contains(&format!("{name} is a mine")), "{said}");
    }

    /// A number with a mine and a safe square both still closed around it.
    fn number_to_open_around(game: &Game) -> (usize, Vec<usize>, Vec<usize>) {
        (0..81)
            .filter(|&c| matches!(game.view.cells[c], Cell::Open(n) if n > 0))
            .find_map(|c| {
                let closed = game
                    .view
                    .size
                    .around(c)
                    .filter(|&d| game.view.cells[d].is_closed());
                let (mines, safe): (Vec<_>, Vec<_>) = closed.partition(|&d| mined(game, d));
                (!mines.is_empty() && !safe.is_empty()).then_some((c, mines, safe))
            })
            .unwrap()
    }

    #[test]
    fn a_number_with_all_its_flags_opens_the_rest() {
        let mut game = begun(1);
        let (number, mines, safe) = number_to_open_around(&game);
        game.open(number);
        assert!(
            text(&game).contains("touches 0 marked mines"),
            "{}",
            text(&game)
        );
        assert_eq!(game.tally.moves, 1, "nothing was opened");
        for &c in &mines {
            game.flag(c);
        }
        game.open(number);
        assert!(safe
            .iter()
            .all(|&c| matches!(game.view.cells[c], Cell::Open(_))));
        assert_eq!(game.tally.moves, 2);
        assert!(mines.iter().all(|&c| game.view.cells[c] == Cell::Flagged));
        // With nothing left to open it is not a move.
        game.open(number);
        assert_eq!(game.tally.moves, 2);
    }

    #[test]
    fn a_wrong_flag_can_blow_up_and_is_blamed() {
        let mut game = (0..)
            .map(begun)
            .find(|g| number_to_open_around(g).1.len() == 1)
            .unwrap();
        let (number, mines, safe) = number_to_open_around(&game);
        game.flag(safe[0]);
        game.open(number);
        assert_eq!(game.state, State::Lost(mines[0]));
        let clue = format!(
            "One of the flags around the 1 at {} is wrong.",
            game.name(number)
        );
        assert!(text(&game).starts_with(&clue), "{}", text(&game));
        // Once given up, the wrong flag is still there to be seen.
        game.give_up();
        assert_eq!(game.state, State::Shown);
        assert_eq!(game.view.cells[safe[0]], Cell::Flagged);
        assert!((0..81).all(|c| c == safe[0] || !game.view.cells[c].is_closed()));
        game.take_back();
        assert_eq!(game.state, State::Shown, "too late to carry on");
    }

    #[test]
    fn a_hint_starts_with_a_provably_wrong_flag() {
        let mut game = begun(1);
        let safe = find(&game, Verdict::Safe, false).unwrap();
        game.flag(safe);
        game.hint(0);
        let said = text(&game);
        assert!(
            said.starts_with(&format!("The flag at {} is wrong.", game.name(safe))),
            "{said}"
        );
        assert_eq!(game.about, [safe]);
        assert_eq!(game.tally.hints, 1);
    }

    #[test]
    fn flags_keep_a_square_shut() {
        let mut game = begun(1);
        let closed = find(&game, Verdict::Safe, false).unwrap();
        game.flag(closed);
        assert_eq!(game.flags(), 1);
        game.open(closed);
        assert_eq!(game.view.cells[closed], Cell::Flagged);
        assert!(text(&game).contains("is flagged"));
        game.flag(closed);
        assert_eq!(game.flags(), 0);
        // Flagging an open square does nothing.
        game.flag(40);
        assert_eq!(game.flags(), 0);
    }

    #[test]
    fn a_seed_and_first_square_fix_the_board() {
        let play = |seed, first| {
            let mut game = Game::new(Size { w: 9, h: 9 }, 10, seed, None);
            game.open(first);
            game.field.unwrap()
        };
        assert_eq!(play(5, 40), play(5, 40));
        assert_ne!(play(5, 40), play(6, 40));
        assert_ne!(play(5, 40), play(5, 0));
    }

    #[test]
    fn a_first_move_that_finds_no_board_can_be_tried_elsewhere() {
        let mut game = Game::new(Size { w: 9, h: 9 }, 60, 1, None);
        game.open(40);
        assert_eq!(game.state, State::Fresh);
        assert!(
            text(&game).contains("Another square may do better"),
            "{}",
            text(&game)
        );
        assert_eq!(game.tally.moves, 0);
    }

    #[test]
    fn chances_are_never_rounded_to_certainty() {
        let shown: Vec<String> = [0.0001, 0.0049, 0.0051, 0.125, 0.994, 0.996]
            .iter()
            .map(|&p| percent(p))
            .collect();
        assert_eq!(shown, ["<1%", "<1%", "1%", "13%", "99%", ">99%"]);
    }
}
