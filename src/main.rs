//! The `surefoot` command.

use std::io::{self, IsTerminal, Read, Write};
use std::process::ExitCode;
use surefoot::board::{column_name, Cell, Size, View};
use surefoot::count::{clues, survey, Clue, Known, Survey, Trouble, Verdict};
use surefoot::deal::{check, deal};
use surefoot::explain::{wrap, Speaker};
use surefoot::game::percent;
use surefoot::proof::{derive, smallest_conflict, Goal};
use surefoot::ui::{play, random_seed, Setup};

const HELP: &str = "\
surefoot: Minesweeper that never needs a guess, and proves the move you missed

usage:
  surefoot [BOARD] [--seed N] [--grade N]
      play
  surefoot solve [FILE] [--mines N] [--why SQUARE]
      say what a position proves, square by square, and explain the easiest move
  surefoot deal [BOARD] [--seed N] [--grade N] [--start SQUARE] [--opening]
      print a board

BOARD is beginner (9x9, 10 mines, the default), intermediate (16x16, 40 mines),
expert (30x16, 99 mines), or a size like 20x12 along with --mines N.

options:
  --seed N        the same seed and first square always give the same board
  --grade N       only boards whose hardest step combines exactly N numbers
  --mines N       how many mines there are
  --why SQUARE    prove that a square like D5 is safe, or a mine
  --start SQUARE  the square opened first (default: the middle one)
  --opening       print what the player sees after the first move, not the mines
  -h, --help      print this
  -V, --version   print the version

solve reads FILE, or standard input. Each line is a row, spaces optional:
  #  closed      F  flagged      .  open, touching no mine
  *  a mine      1 to 8  open, touching that many
A line 'mines: N' gives the total, which the chances depend on.

keys in the game:
  arrows or hjkl  move           ?  hint, with its proof
  space           open           u  carry on after hitting a mine
  f               flag           r  reveal the board after hitting a mine
  n               new board      q  quit
Space on a number whose mines are all flagged opens the rest around it. The
mouse works too: left opens, right flags.

exit status:
  0  done
  1  solve could not prove any square safe, or could not settle the --why square
  2  bad usage or input, or a position that no arrangement of mines fits
";

/// How wide proofs are wrapped when they are printed.
const WIDTH: usize = 80;

#[derive(Default)]
struct Options {
    words: Vec<String>,
    seed: Option<u64>,
    grade: Option<usize>,
    mines: Option<usize>,
    why: Option<String>,
    start: Option<String>,
    opening: bool,
}

fn parse(args: &[String]) -> Result<Options, String> {
    fn number<T: std::str::FromStr>(name: &str, value: &str) -> Result<T, String> {
        value
            .parse()
            .map_err(|_| format!("{name} needs a whole number, not '{value}'"))
    }
    let mut options = Options::default();
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        if !arg.starts_with("--") {
            if arg.starts_with('-') && arg != "-" {
                return Err(format!("unknown option {arg}"));
            }
            options.words.push(arg.clone());
            continue;
        }
        let (name, mut attached) = match arg.split_once('=') {
            Some((name, value)) => (name, Some(value.to_string())),
            None => (arg.as_str(), None),
        };
        let mut value = || {
            attached
                .take()
                .or_else(|| args.next().cloned())
                .ok_or(format!("{name} needs a value"))
        };
        match name {
            "--seed" => options.seed = Some(number(name, &value()?)?),
            "--grade" => options.grade = Some(number(name, &value()?)?),
            "--mines" => options.mines = Some(number(name, &value()?)?),
            "--why" => options.why = Some(value()?),
            "--start" => options.start = Some(value()?),
            "--opening" => options.opening = true,
            _ => return Err(format!("unknown option {name}")),
        }
        if attached.is_some() {
            return Err(format!("{name} takes no value"));
        }
    }
    if options.grade == Some(0) {
        return Err("--grade starts at 1".into());
    }
    Ok(options)
}

/// Refuses options that the chosen command would ignore.
fn only(command: &str, given: &[(&str, bool)]) -> Result<(), String> {
    match given.iter().find(|(_, given)| *given) {
        Some((name, _)) => Err(format!("{name} means nothing to {command}")),
        None => Ok(()),
    }
}

fn board(words: &[String], mines: Option<usize>) -> Result<(Size, usize), String> {
    let word = match words {
        [] => "beginner",
        [word] => word,
        [_, extra, ..] => return Err(format!("unexpected argument '{extra}'")),
    };
    let (size, mines) = match word {
        "beginner" => (Size::new(9, 9)?, mines.unwrap_or(10)),
        "intermediate" => (Size::new(16, 16)?, mines.unwrap_or(40)),
        "expert" => (Size::new(30, 16)?, mines.unwrap_or(99)),
        _ => {
            let (w, h) = word
                .split_once(['x', 'X'])
                .and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?)))
                .ok_or_else(|| {
                    format!("'{word}' is not a board: use beginner, intermediate, expert or a size like 20x12")
                })?;
            let mines = mines.ok_or(format!("a {word} board needs --mines N"))?;
            (Size::new(w, h)?, mines)
        }
    };
    check(size, mines)?;
    Ok((size, mines))
}

fn run_deal(options: Options) -> Result<(String, u8), String> {
    only("deal", &[("--why", options.why.is_some())])?;
    let (size, mines) = board(&options.words[1..], options.mines)?;
    let start = match &options.start {
        Some(name) => size.parse_name(name)?,
        None => size.at(size.w / 2, size.h / 2),
    };
    let seed = options.seed.unwrap_or_else(random_seed);
    let dealt = deal(size, mines, start, seed, options.grade)?;
    let view = match options.opening {
        true => {
            let mut view = View::closed(size, Some(mines));
            dealt.field.open(&mut view, start);
            view
        }
        false => dealt.field.revealed(),
    };
    let text = format!(
        "seed: {seed}\nstart: {}\ngrade: {}\ntries: {}\n{}",
        size.name(start),
        dealt.grade,
        dealt.tries,
        view.to_text()
    );
    Ok((text, 0))
}

fn read_position(file: Option<&String>) -> Result<View, String> {
    let mut text = String::new();
    let (name, read) = match file.map(String::as_str) {
        None | Some("-") => {
            if io::stdin().is_terminal() {
                eprintln!("surefoot: reading a position from the terminal, end it with Ctrl-D");
            }
            ("standard input", io::stdin().read_to_string(&mut text))
        }
        Some(path) => (
            path,
            std::fs::File::open(path).and_then(|mut f| f.read_to_string(&mut text)),
        ),
    };
    read.map_err(|e| format!("{name}: {e}"))?;
    View::parse(&text).map_err(|e| format!("{name}: {e}"))
}

fn run_solve(options: Options, color: bool) -> Result<(String, u8), String> {
    only(
        "solve",
        &[
            ("--seed", options.seed.is_some()),
            ("--grade", options.grade.is_some()),
            ("--start", options.start.is_some()),
            ("--opening", options.opening),
        ],
    )?;
    if let Some(extra) = options.words.get(2) {
        return Err(format!("unexpected argument '{extra}'"));
    }
    let mut view = read_position(options.words.get(1))?;
    view.mines = options.mines.or(view.mines);
    if let Some(mines) = view.mines.filter(|&m| m > view.size.area()) {
        return Err(format!(
            "{mines} mines do not fit on {} squares",
            view.size.area()
        ));
    }
    let unknown = vec![Known::Nothing; view.size.area()];
    let survey = survey(&view, &unknown).map_err(|trouble| match trouble {
        Trouble::Impossible => blame(&view, &unknown),
        Trouble::Tangled => TANGLED.into(),
    })?;
    let speaker = Speaker::new(&view);
    let prove = |goal| derive(&view, &survey, goal).map_err(|_| TANGLED.to_string());
    let written = |paragraphs: &[(usize, String)]| wrap(paragraphs, WIDTH).join("\n") + "\n";

    if let Some(name) = &options.why {
        let cell = view.size.parse_name(name)?;
        let name = view.size.name(cell);
        if !view.cells[cell].is_closed() {
            return Err(format!(
                "{name} is not closed, so there is nothing to prove"
            ));
        }
        if let Some(steps) = prove(Goal::Settle(cell))? {
            return Ok((written(&speaker.proof(&steps)), 0));
        }
        let chance = match view.mines {
            Some(_) => format!(
                "{} of the arrangements that fit have a mine there",
                percent(survey.risk[cell])
            ),
            None => "some arrangements that fit have a mine there and some do not".into(),
        };
        return Ok((format!("{name} is not settled: {chance}.\n"), 1));
    }

    let mut text = chart(&view, &survey, color);
    text.push('\n');
    let (safe, mines) = (survey.with(Verdict::Safe), survey.with(Verdict::Mine));
    let undecided = survey.with(Verdict::Undecided);
    let wrong: Vec<usize> = (safe.iter().copied())
        .filter(|&c| view.cells[c] == Cell::Flagged)
        .collect();
    if !wrong.is_empty() {
        text.push_str(&written(&[(
            0,
            format!("Flagged but safe: {}.", speaker.squares(&wrong)),
        )]));
    }
    let middle = view.size.at(view.size.w / 2, view.size.h / 2);
    if let Some(steps) = prove(Goal::AnySafe { near: middle })? {
        let counts = format!(
            "{} safe, {} sure to be mines, {} undecided. The easiest to see:",
            safe.len(),
            mines.len(),
            undecided.len()
        );
        text.push_str(&written(&[(0, counts)]));
        text.push_str(&written(&speaker.proof(&steps)));
        return Ok((text, 0));
    }
    if undecided.is_empty() {
        text.push_str("Nothing is left to open.\n");
        return Ok((text, 0));
    }
    let advice = match (view.mines, survey.least_risky()) {
        (Some(_), Some(cell)) => format!(
            "No closed square is provably safe. The least risky is {}, with a {} chance of a mine.",
            view.size.name(cell),
            percent(survey.risk[cell])
        ),
        _ => "No closed square is provably safe. Add --mines N to see the chances.".into(),
    };
    text.push_str(&written(&[(0, advice)]));
    Ok((text, 1))
}

const TANGLED: &str = "the numbers in this position interlock too much to count";

/// Names the fewest numbers that contradict each other.
fn blame(view: &View, unknown: &[Known]) -> String {
    let (numbers, counter) = clues(view, unknown);
    let all: Vec<Clue> = numbers.into_iter().chain(counter).collect();
    match smallest_conflict(&all, all.len()) {
        Ok(Some(conflict)) => {
            let clues: Vec<Clue> = conflict.iter().map(|&i| all[i].clone()).collect();
            Speaker::new(view).conflict(&clues)
        }
        _ => "no arrangement of mines fits this position".into(),
    }
}

/// The position with a verdict on every closed square.
fn chart(view: &View, survey: &Survey, color: bool) -> String {
    let paint = |text: String, code: &str| match color {
        true => format!("\x1b[{code}m{text}\x1b[0m"),
        false => text,
    };
    let size = view.size;
    let mut out = "    ".to_string();
    for x in 0..size.w {
        out.push_str(&format!("{:>4}", column_name(x)));
    }
    out.push('\n');
    for y in 0..size.h {
        out.push_str(&format!("{:>4}", y + 1));
        for x in 0..size.w {
            let cell = size.at(x, y);
            out.push_str(&match survey.verdicts[cell] {
                None => format!("{:>4}", view.cells[cell].symbol()),
                Some(Verdict::Safe) => paint(format!("{:>4}", "ok"), "1;32"),
                Some(Verdict::Mine) => paint(format!("{:>4}", "*"), "31"),
                Some(Verdict::Undecided) if view.mines.is_none() => format!("{:>4}", "?"),
                Some(Verdict::Undecided) => {
                    // The column is one character short of ">99%".
                    let chance = percent(survey.risk[cell]);
                    format!("{:>4}", chance.trim_start_matches('>'))
                }
            });
        }
        out.push('\n');
    }
    out
}

fn run_play(options: Options, words: &[String]) -> Result<(String, u8), String> {
    only(
        "the game",
        &[
            ("--why", options.why.is_some()),
            ("--start", options.start.is_some()),
            ("--opening", options.opening),
        ],
    )?;
    let (size, mines) = board(words, options.mines)?;
    if !io::stdin().is_terminal() || !io::stdout().is_terminal() {
        return Err("the game needs a terminal: see 'surefoot --help' for solve and deal".into());
    }
    play(Setup {
        size,
        mines,
        seed: options.seed.unwrap_or_else(random_seed),
        grade: options.grade,
    })
    .map_err(|e| e.to_string())?;
    Ok((String::new(), 0))
}

fn run(args: &[String]) -> Result<(String, u8), String> {
    if args.iter().any(|a| a == "-h" || a == "--help") {
        return Ok((HELP.into(), 0));
    }
    if args.iter().any(|a| a == "-V" || a == "--version") {
        return Ok((format!("surefoot {}\n", env!("CARGO_PKG_VERSION")), 0));
    }
    let options = parse(args)?;
    let color =
        io::stdout().is_terminal() && std::env::var_os("NO_COLOR").is_none_or(|v| v.is_empty());
    match options.words.first().map(String::as_str) {
        Some("solve") => run_solve(options, color),
        Some("deal") => run_deal(options),
        Some("play") => {
            let words = options.words[1..].to_vec();
            run_play(options, &words)
        }
        _ => {
            let words = options.words.clone();
            run_play(options, &words)
        }
    }
}

fn main() -> ExitCode {
    let args: Result<Vec<String>, _> = std::env::args_os()
        .skip(1)
        .map(|a| a.into_string())
        .collect();
    let outcome = match args {
        Ok(args) => run(&args),
        Err(_) => Err("arguments have to be valid text".into()),
    };
    match outcome {
        Ok((text, status)) => {
            // A reader that stops early, like head, is not an error.
            let _ = io::stdout().write_all(text.as_bytes());
            ExitCode::from(status)
        }
        Err(message) => {
            eprintln!("surefoot: {message}");
            ExitCode::from(2)
        }
    }
}
