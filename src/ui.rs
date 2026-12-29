//! The full-screen game: drawing, keys and mouse.

use crate::board::{column_name, Cell, Size};
use crate::explain::wrap;
use crate::game::{Game, State};
use std::collections::hash_map::RandomState;
use std::hash::{BuildHasher, Hasher};
use std::io::{self, Read, Write};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// Columns to the left of the board, for the row labels.
const MARGIN: usize = 4;

/// The fewest columns and lines that leave room for the text around a board.
const LEAST_COLUMNS: usize = 60;
const LEAST_NOTE: usize = 3;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Key {
    Up,
    Down,
    Left,
    Right,
    Char(char),
    /// Button 0, 1 or 2 pressed at this column and line of the screen, counted from 0.
    Click(u8, usize, usize),
}

/// Turns bytes from the terminal into keys. An escape sequence can arrive in pieces, so an
/// unfinished one is kept until the rest of it turns up.
#[derive(Default)]
pub struct Keys {
    pending: Vec<u8>,
}

impl Keys {
    pub fn feed(&mut self, bytes: &[u8]) -> Vec<Key> {
        self.pending.extend_from_slice(bytes);
        let mut keys = Vec::new();
        let mut at = 0;
        while at < self.pending.len() {
            let rest = &self.pending[at..];
            let used = match rest {
                [0x1b, b'[' | b'O', body @ ..] => {
                    let Some(end) = body.iter().position(|b| (0x40..0x7f).contains(b)) else {
                        break;
                    };
                    keys.extend(escape(&body[..end], body[end]));
                    end + 3
                }
                [0x1b] => break,
                [0x1b, ..] => 1,
                [byte, ..] => {
                    if byte.is_ascii() {
                        keys.push(Key::Char(*byte as char));
                    }
                    1
                }
                [] => unreachable!(),
            };
            at += used;
        }
        self.pending.drain(..at);
        keys
    }
}

fn escape(body: &[u8], last: u8) -> Option<Key> {
    if let Some(numbers) = body.strip_prefix(b"<") {
        let text = std::str::from_utf8(numbers).ok()?;
        let mut parts = text.split(';').map(|n| n.parse::<usize>().ok());
        let (button, x, y) = (parts.next()??, parts.next()??, parts.next()??);
        // Presses only, and no wheel or movement. Shift, Alt and Ctrl do not matter.
        let plain = button & !0b11100;
        return (last == b'M' && plain < 3 && x > 0 && y > 0)
            .then(|| Key::Click(plain as u8, x - 1, y - 1));
    }
    match last {
        b'A' => Some(Key::Up),
        b'B' => Some(Key::Down),
        b'C' => Some(Key::Right),
        b'D' => Some(Key::Left),
        _ => None,
    }
}

/// How many lines of column letters a board needs. Past Z, the first letter goes above.
fn label_lines(size: Size) -> usize {
    column_name(size.w - 1).len()
}

/// The square drawn at this place on the screen.
pub fn square_at(size: Size, column: usize, line: usize) -> Option<usize> {
    let x = column.checked_sub(MARGIN + 1)?;
    let y = line.checked_sub(1 + label_lines(size))?;
    // Each square has its symbol in every second column. The gap after it counts as its own.
    (x / 2 < size.w && y < size.h).then(|| size.at(x / 2, y))
}

pub struct Look {
    pub columns: usize,
    pub lines: usize,
    pub color: bool,
}

impl Look {
    fn paint(&self, text: &str, style: &str, color: &str) -> String {
        let codes: Vec<&str> = [style, if self.color { color } else { "" }]
            .into_iter()
            .filter(|c| !c.is_empty())
            .collect();
        match codes.is_empty() {
            true => text.into(),
            false => format!("\x1b[{}m{text}\x1b[0m", codes.join(";")),
        }
    }
}

/// What keeps this board from fitting on the screen, if anything does.
pub fn too_small(size: Size, columns: usize, lines: usize) -> Option<String> {
    let need_columns = (MARGIN + 2 * size.w + 1).max(LEAST_COLUMNS);
    let need_lines = size.h + label_lines(size) + 2 + LEAST_NOTE;
    (columns < need_columns || lines < need_lines).then(|| {
        format!(
            "a {size} board needs a terminal of {need_columns} columns and {need_lines} lines, and this one has {columns} and {lines}"
        )
    })
}

fn clock(time: Duration) -> String {
    let seconds = time.as_secs();
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

/// Draws the whole screen, one string per line. `page` turns to later parts of a text that is
/// too long for the lines left under the board, and starts over after the last.
pub fn draw(
    game: &Game,
    cursor: usize,
    time: Option<Duration>,
    page: usize,
    look: &Look,
) -> Vec<String> {
    let size = game.view.size;
    let mut head = vec![
        format!("{size}"),
        format!(
            "{} mines, {} flagged",
            game.view.mines.unwrap_or(0),
            game.flags()
        ),
    ];
    head.extend(game.grade.map(|g| format!("grade {g}")));
    head.push(match game.start {
        Some(start) => format!("seed {} from {}", game.seed(), size.name(start)),
        None => format!("seed {}", game.seed()),
    });
    head.extend(time.map(|t| format!("time {}", clock(t))));
    let mut out = vec![look.paint(&head.join("   "), "1", "")];

    let names: Vec<Vec<char>> = (0..size.w)
        .map(|x| column_name(x).chars().collect())
        .collect();
    let deep = label_lines(size);
    for level in 0..deep {
        let mut line = " ".repeat(MARGIN);
        for name in &names {
            line.push(' ');
            // Short names sit on the bottom line.
            line.push(match (level + name.len()).checked_sub(deep) {
                Some(i) => name[i],
                None => ' ',
            });
        }
        out.push(line.trim_end().into());
    }

    let (cx, cy) = size.xy(cursor);
    for y in 0..size.h {
        let mut line = format!("{:>3} ", y + 1);
        for x in 0..=size.w {
            line.push(match (y == cy, x) {
                (true, x) if x == cx => '[',
                (true, x) if x == cx + 1 => ']',
                _ => ' ',
            });
            if x < size.w {
                line.push_str(&square(game, size.at(x, y), look));
            }
        }
        out.push(line.trim_end().into());
    }

    let room = look.lines.saturating_sub(out.len() + 1);
    let mut note = wrap(&game.note, look.columns.saturating_sub(1));
    if note.len() > room && room > 1 {
        let pages = note.len().div_ceil(room - 1);
        let page = page % pages;
        note = note.chunks(room - 1).nth(page).unwrap().to_vec();
        note.push(format!(
            "-- part {} of {pages}, tab for the next --",
            page + 1
        ));
    }
    let spare = room.saturating_sub(note.len());
    out.extend((spare > 0).then(String::new));
    out.append(&mut note);
    out.extend((spare > 1).then(String::new));
    out.push(look.paint(
        match game.state {
            State::Fresh | State::Playing => {
                "arrows move   space open   f flag   ? hint   n new   q quit"
            }
            State::Lost(_) => "u carry on   r reveal   n new   q quit",
            State::Shown | State::Won => "n new   q quit",
        },
        "2",
        "",
    ));
    out.truncate(look.lines);
    out
}

fn square(game: &Game, cell: usize, look: &Look) -> String {
    let seen = game.view.cells[cell];
    let wrong = game.state == State::Shown && seen == Cell::Flagged;
    let symbol = if wrong { 'x' } else { seen.symbol() }.to_string();
    let color = match seen {
        Cell::Closed => "",
        Cell::Flagged => "33",
        Cell::Mine => "31",
        Cell::Open(n) => ["", "94", "32", "91", "95", "33", "36", "37", "90"][n as usize],
    };
    if game.state == State::Lost(cell) {
        look.paint(&symbol, "7", "31")
    } else if game.about.contains(&cell) {
        look.paint(&symbol, "7", "32")
    } else if game.because.contains(&cell) {
        look.paint(&symbol, "1;4", color)
    } else if matches!(seen, Cell::Closed | Cell::Open(0)) {
        look.paint(&symbol, "2", "")
    } else {
        look.paint(&symbol, "", color)
    }
}

/// Runs `stty` on this terminal. The standard library has no way to turn off line editing and
/// echo, and this avoids both a dependency and hand-written foreign function declarations.
fn stty(args: &[&str]) -> io::Result<String> {
    let done = Command::new("stty")
        .args(args)
        .stdin(Stdio::inherit())
        .output()
        .map_err(|e| io::Error::new(e.kind(), format!("cannot run stty: {e}")))?;
    if !done.status.success() {
        let why = String::from_utf8_lossy(&done.stderr).trim().to_string();
        return Err(io::Error::other(format!(
            "cannot set up the terminal: {why}"
        )));
    }
    Ok(String::from_utf8_lossy(&done.stdout).trim().to_string())
}

fn screen_size() -> (usize, usize) {
    let answer = stty(&["size"]).unwrap_or_default();
    let mut numbers = answer
        .split(' ')
        .filter_map(|n| n.parse().ok())
        .filter(|&n| n > 0);
    match (numbers.next(), numbers.next()) {
        (Some(lines), Some(columns)) => (columns, lines),
        _ => (80, 24),
    }
}

/// The other screen, no cursor, no wrapping at the edge, mouse presses reported; and back.
const ENTER: &str = "\x1b[?1049h\x1b[?25l\x1b[?7l\x1b[?1000h\x1b[?1006h";
const LEAVE: &str = "\x1b[?1006l\x1b[?1000l\x1b[?7h\x1b[?25h\x1b[?1049l";

/// Goes back to the normal screen. If the terminal is gone there is nothing to go back to, and
/// a second panic on the way out of a first would only hide it.
fn leave() {
    let mut out = io::stdout();
    let _ = write!(out, "{LEAVE}");
    let _ = out.flush();
}

/// The terminal in raw mode, put back as it was when this is dropped.
struct Raw {
    before: String,
}

impl Raw {
    fn enter() -> io::Result<Raw> {
        let before = stty(&["-g"])?;
        stty(&["-icanon", "-echo", "-isig", "min", "1", "time", "0"])?;
        let raw = Raw { before };
        // A panic message must not vanish along with the other screen.
        let report = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            leave();
            report(info);
        }));
        let mut out = io::stdout();
        write!(out, "{ENTER}")?;
        out.flush()?;
        Ok(raw)
    }
}

impl Drop for Raw {
    fn drop(&mut self) {
        leave();
        let _ = stty(&[&self.before]);
    }
}

/// A seed short enough to read out to someone.
pub fn random_seed() -> u64 {
    RandomState::new().build_hasher().finish() % 1_000_000
}

pub struct Setup {
    pub size: Size,
    pub mines: usize,
    pub seed: u64,
    pub grade: Option<usize>,
}

pub fn play(setup: Setup) -> io::Result<()> {
    let color = std::env::var_os("NO_COLOR").is_none_or(|v| v.is_empty());
    let (columns, lines) = screen_size();
    if let Some(why) = too_small(setup.size, columns, lines) {
        return Err(io::Error::other(why));
    }
    let raw = Raw::enter()?;
    let new = |seed| Game::new(setup.size, setup.mines, seed, setup.grade);
    let mut game = new(setup.seed);
    let mut cursor = setup.size.at(setup.size.w / 2, setup.size.h / 2);
    let mut keys = Keys::default();
    let mut started = None;
    let mut time = None;
    let mut page = 0;
    let mut input = io::stdin().lock();
    let show = |game: &Game, cursor, time, page| -> io::Result<()> {
        let (columns, lines) = screen_size();
        let look = Look {
            columns,
            lines,
            color,
        };
        let frame = draw(game, cursor, time, page, &look).join("\x1b[K\r\n");
        let mut out = io::stdout();
        write!(out, "\x1b[H{frame}\x1b[K\x1b[J")?;
        out.flush()
    };
    loop {
        show(&game, cursor, time, page)?;
        let mut bytes = [0; 256];
        let count = input.read(&mut bytes)?;
        if count == 0 {
            break;
        }
        for key in keys.feed(&bytes[..count]) {
            let (x, y) = setup.size.xy(cursor);
            let mut open = None;
            let before = game.note.clone();
            match key {
                Key::Up | Key::Char('k') => cursor = setup.size.at(x, y.saturating_sub(1)),
                Key::Left | Key::Char('h') => cursor = setup.size.at(x.saturating_sub(1), y),
                Key::Down | Key::Char('j') => {
                    cursor = setup.size.at(x, (y + 1).min(setup.size.h - 1))
                }
                Key::Right | Key::Char('l') => {
                    cursor = setup.size.at((x + 1).min(setup.size.w - 1), y)
                }
                Key::Char(' ' | '\r' | '\n') => open = Some(cursor),
                Key::Char('f') => game.flag(cursor),
                Key::Char('?') => game.hint(cursor),
                Key::Char('u') => {
                    game.take_back();
                    time = None;
                }
                Key::Char('r') => game.give_up(),
                Key::Char('\t') => page += 1,
                Key::Char('n') => {
                    game = new(random_seed());
                    (started, time) = (None, None);
                }
                // 3 is Ctrl-C, which arrives as a key in raw mode.
                Key::Char('q' | '\x03') => {
                    drop(raw);
                    return Ok(());
                }
                Key::Char(_) => {}
                Key::Click(button, column, line) => {
                    if let Some(cell) = square_at(setup.size, column, line) {
                        cursor = cell;
                        match button {
                            2 => game.flag(cell),
                            _ => open = Some(cell),
                        }
                    }
                }
            }
            if let Some(cell) = open {
                if game.state == State::Fresh {
                    game.note = vec![(0, "Dealing...".into())];
                    show(&game, cursor, time, 0)?;
                }
                game.open(cell);
                if game.state != State::Fresh && started.is_none() {
                    started = Some(Instant::now());
                }
            }
            if game.note != before {
                page = 0;
            }
            if matches!(game.state, State::Lost(_) | State::Won) && time.is_none() {
                time = started.map(|s: Instant| s.elapsed());
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::board::View;

    const PLAIN: Look = Look {
        columns: 80,
        lines: 24,
        color: false,
    };

    /// The text of a line without its escape sequences.
    fn bare(line: &str) -> String {
        let mut out = String::new();
        let mut rest = line;
        while let Some((before, after)) = rest.split_once('\x1b') {
            out.push_str(before);
            rest = after
                .split_once('m')
                .expect("only color sequences are used")
                .1;
        }
        out + rest
    }

    fn begun(w: usize, h: usize, mines: usize) -> Game {
        let size = Size { w, h };
        let mut game = Game::new(size, mines, 3, None);
        game.open(size.at(w / 2, h / 2));
        game
    }

    #[test]
    fn keys_and_their_escape_sequences() {
        let mut keys = Keys::default();
        assert_eq!(
            keys.feed(b"f\x1b[A\x1b[B\x1bOC\x1b[D\r"),
            [
                Key::Char('f'),
                Key::Up,
                Key::Down,
                Key::Right,
                Key::Left,
                Key::Char('\r')
            ]
        );
        // Sequences this program has no use for are swallowed whole.
        assert_eq!(keys.feed(b"\x1b[5~\x1b[1;5P\x1b[Hq"), [Key::Char('q')]);
        // Text that is not ASCII is nobody's key.
        assert_eq!(keys.feed("éq".as_bytes()), [Key::Char('q')]);
    }

    #[test]
    fn a_sequence_can_arrive_in_pieces() {
        let mut keys = Keys::default();
        for piece in [&b"\x1b"[..], b"[", b"<0;1", b"2;5"] {
            assert_eq!(keys.feed(piece), []);
        }
        assert_eq!(keys.feed(b"M?"), [Key::Click(0, 11, 4), Key::Char('?')]);
        // A lone Escape waits, and is dropped when something else follows.
        assert_eq!(keys.feed(b"\x1b"), []);
        assert_eq!(keys.feed(b"q"), [Key::Char('q')]);
    }

    #[test]
    fn only_presses_of_the_three_buttons_count() {
        let mut keys = Keys::default();
        assert_eq!(keys.feed(b"\x1b[<2;1;1M"), [Key::Click(2, 0, 0)]);
        assert_eq!(
            keys.feed(b"\x1b[<4;3;3M"),
            [Key::Click(0, 2, 2)],
            "with shift held"
        );
        let ignored: [&[u8]; 5] = [
            b"\x1b[<0;1;1m",
            b"\x1b[<64;1;1M",
            b"\x1b[<35;1;1M",
            b"\x1b[<0;0;1M",
            b"\x1b[<0;1M",
        ];
        for bytes in ignored {
            assert_eq!(keys.feed(bytes), [], "{:?}", String::from_utf8_lossy(bytes));
        }
    }

    #[test]
    fn a_click_lands_on_the_square_drawn_there() {
        for (w, h, mines) in [(9, 9, 10), (30, 16, 60)] {
            let game = begun(w, h, mines);
            let size = game.view.size;
            let lines = draw(&game, 0, None, 0, &PLAIN);
            let mut found = vec![0; size.area()];
            for (y, line) in lines.iter().enumerate() {
                for (x, symbol) in bare(line).chars().enumerate() {
                    if let Some(cell) = square_at(size, x, y) {
                        found[cell] += 1;
                        // Each square answers to its symbol and the gap after it.
                        if (x - MARGIN) % 2 == 1 {
                            assert_eq!(
                                symbol,
                                game.view.cells[cell].symbol(),
                                "{}",
                                size.name(cell)
                            );
                        }
                    }
                }
            }
            assert!(found.iter().all(|&n| n > 0), "every square can be clicked");
            assert_eq!(square_at(size, MARGIN, 5), None, "the row label");
            assert_eq!(square_at(size, 0, 0), None);
            assert_eq!(square_at(size, MARGIN + 1 + 2 * w, 5), None);
            assert_eq!(square_at(size, MARGIN + 1, 1 + label_lines(size) + h), None);
        }
    }

    #[test]
    fn a_board_copied_from_the_screen_can_be_read_back() {
        for (w, h, mines) in [(9, 9, 10), (30, 16, 60)] {
            let mut game = begun(w, h, mines);
            game.flag(
                (0..w * h)
                    .find(|&c| game.view.cells[c] == Cell::Closed)
                    .unwrap(),
            );
            for cursor in [0, w - 1, w * h - 1] {
                let lines = draw(&game, cursor, None, 0, &PLAIN);
                let labels = label_lines(game.view.size);
                let copied: Vec<String> =
                    lines[1..1 + labels + h].iter().map(|l| bare(l)).collect();
                let read = View::parse(&copied.join("\n")).unwrap();
                assert_eq!(read.cells, game.view.cells);
            }
        }
    }

    #[test]
    fn a_board_that_fits_is_drawn_within_the_screen() {
        let mut game = begun(30, 16, 99);
        assert_eq!(too_small(game.view.size, 80, 24), None);
        while game.state == State::Playing {
            game.hint(0);
            for page in 0..4 {
                let lines = draw(&game, 479, None, page, &PLAIN);
                assert!(lines.len() <= 24, "{} lines", lines.len());
                assert!(
                    lines.iter().all(|l| bare(l).chars().count() <= 80),
                    "{lines:#?}"
                );
            }
            for cell in game.about.clone() {
                game.open(cell);
            }
        }
    }

    #[test]
    fn a_long_text_is_paged() {
        let mut game = begun(9, 9, 10);
        game.note = (0..30).map(|i| (0, format!("line {i}"))).collect();
        let shown = |page| -> Vec<String> {
            draw(&game, 0, None, page, &PLAIN)
                .into_iter()
                .filter(|l| l.starts_with("line ") || l.starts_with("-- part"))
                .collect()
        };
        // Eleven lines of text are left under the board, and one more says how to go on.
        assert_eq!(shown(0).len(), 12);
        assert_eq!(shown(0)[0], "line 0");
        assert_eq!(shown(1)[0], "line 11");
        assert_eq!(
            shown(2).last().unwrap(),
            "-- part 3 of 3, tab for the next --"
        );
        assert_eq!(shown(2)[7], "line 29");
        assert_eq!(shown(3), shown(0));
    }

    #[test]
    fn a_small_terminal_is_refused_with_the_size_it_would_take() {
        let expert = Size { w: 30, h: 16 };
        let why = too_small(expert, 60, 24).unwrap();
        assert_eq!(
            why,
            "a 30x16 board needs a terminal of 65 columns and 23 lines, and this one has 60 and 24"
        );
        assert!(too_small(expert, 80, 22).is_some());
        assert_eq!(too_small(expert, 65, 23), None);
    }

    #[test]
    fn color_is_optional_but_emphasis_stays() {
        let mut game = begun(9, 9, 10);
        game.hint(0);
        let codes = |color| -> Vec<String> {
            let look = Look { color, ..PLAIN };
            let text = draw(&game, 0, None, 0, &look).join("");
            text.split("\x1b[")
                .skip(1)
                .map(|s| s.split_once('m').unwrap().0.to_string())
                .collect()
        };
        let color = |code: &str| code.split(';').any(|c| c.len() == 2);
        assert!(codes(true).iter().any(|c| color(c)));
        assert!(!codes(false).iter().any(|c| color(c)));
        assert!(
            codes(false).iter().any(|c| c == "7"),
            "the square a hint is about stands out"
        );
    }
}
