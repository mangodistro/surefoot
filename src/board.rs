//! Boards: coordinates, what a player can see, what is really there, and the text format.

use std::fmt;

/// The most squares a board may have.
///
/// The solver counts arrangements of mines in `f64`. There are at most 2^1000 of them on
/// 1000 squares, which is inside the range of a double, so no count can overflow, and as
/// every count is a whole number none can underflow either. A count of zero therefore means
/// "impossible" and not "too small to represent", which is what every verdict rests on.
pub const MAX_AREA: usize = 1000;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Size {
    pub w: usize,
    pub h: usize,
}

impl Size {
    pub fn new(w: usize, h: usize) -> Result<Size, String> {
        if w == 0 || h == 0 {
            return Err("a board needs at least one row and one column".into());
        }
        if w.saturating_mul(h) > MAX_AREA {
            return Err(format!(
                "{w}x{h} is too big: a board can have at most {MAX_AREA} squares"
            ));
        }
        Ok(Size { w, h })
    }

    pub fn area(self) -> usize {
        self.w * self.h
    }

    pub fn at(self, x: usize, y: usize) -> usize {
        y * self.w + x
    }

    pub fn xy(self, cell: usize) -> (usize, usize) {
        (cell % self.w, cell / self.w)
    }

    /// The up to eight squares touching `cell`, in reading order.
    pub fn around(self, cell: usize) -> impl Iterator<Item = usize> {
        let (x, y) = self.xy(cell);
        let (w, h) = (self.w, self.h);
        (y.saturating_sub(1)..=(y + 1).min(h - 1))
            .flat_map(move |ny| {
                (x.saturating_sub(1)..=(x + 1).min(w - 1)).map(move |nx| ny * w + nx)
            })
            .filter(move |&n| n != cell)
    }

    /// Spreadsheet-style name: column letters, then the row number. The top left is A1.
    pub fn name(self, cell: usize) -> String {
        let (x, y) = self.xy(cell);
        format!("{}{}", column_name(x), y + 1)
    }

    pub fn parse_name(self, name: &str) -> Result<usize, String> {
        let bad = || format!("'{name}' is not a square: write the column, then the row, like D5");
        let split = name
            .find(|c: char| !c.is_ascii_alphabetic())
            .ok_or_else(bad)?;
        let (letters, digits) = name.split_at(split);
        if letters.is_empty() || letters.len() > 3 || !digits.bytes().all(|b| b.is_ascii_digit()) {
            return Err(bad());
        }
        let column = letters.bytes().fold(0, |acc, b| {
            acc * 26 + (b.to_ascii_uppercase() - b'A') as usize + 1
        });
        let row: usize = digits.parse().map_err(|_| bad())?;
        if row == 0 {
            return Err(bad());
        }
        if column > self.w || row > self.h {
            return Err(format!(
                "{} is off the board, which ends at {}",
                name.to_ascii_uppercase(),
                self.name(self.area() - 1)
            ));
        }
        Ok(self.at(column - 1, row - 1))
    }
}

impl fmt::Display for Size {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{}x{}", self.w, self.h)
    }
}

pub fn column_name(x: usize) -> String {
    let mut n = x + 1;
    let mut letters = Vec::new();
    while n > 0 {
        n -= 1;
        letters.push((b'A' + (n % 26) as u8) as char);
        n /= 26;
    }
    letters.iter().rev().collect()
}

/// One square as the player sees it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Cell {
    Closed,
    /// Closed, and marked by the player. The mark is an opinion: nothing trusts it.
    Flagged,
    Open(u8),
    /// A mine in plain sight.
    Mine,
}

impl Cell {
    pub fn is_closed(self) -> bool {
        matches!(self, Cell::Closed | Cell::Flagged)
    }

    pub fn symbol(self) -> char {
        match self {
            Cell::Closed => '#',
            Cell::Flagged => 'F',
            Cell::Open(0) => '.',
            Cell::Open(n) => (b'0' + n) as char,
            Cell::Mine => '*',
        }
    }

    fn from_symbol(c: char) -> Option<Cell> {
        Some(match c {
            '#' => Cell::Closed,
            'F' => Cell::Flagged,
            '.' => Cell::Open(0),
            '0'..='8' => Cell::Open(c as u8 - b'0'),
            '*' => Cell::Mine,
            _ => return None,
        })
    }
}

/// Everything the player can see.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct View {
    pub size: Size,
    /// How many mines the board holds, if that is known.
    pub mines: Option<usize>,
    pub cells: Vec<Cell>,
}

/// Header lines `surefoot deal` writes. They are accepted on input so that its output can be
/// piped back in, and only `mines` means anything there.
const HEADERS: [&str; 5] = ["mines", "seed", "start", "grade", "tries"];

impl View {
    pub fn closed(size: Size, mines: Option<usize>) -> View {
        View {
            size,
            mines,
            cells: vec![Cell::Closed; size.area()],
        }
    }

    /// Reads a position. Each line is a row of symbols, spaces optional; `name: value` lines
    /// are headers. A board copied off the screen, with its row and column labels, also works.
    pub fn parse(text: &str) -> Result<View, String> {
        let mut mines = None;
        let mut rows: Vec<Vec<Cell>> = Vec::new();
        let mut labelled = false;
        for (number, line) in text.lines().enumerate() {
            let fail = |what: String| format!("line {}: {what}", number + 1);
            let line = line.trim();
            if line.is_empty() {
                continue;
            }
            if let Some((name, value)) = line.split_once(':') {
                let name = name.trim().to_ascii_lowercase();
                if !HEADERS.contains(&name.as_str()) {
                    return Err(fail(format!("unknown header '{name}'")));
                }
                if name == "mines" {
                    let count = value.trim().parse().map_err(|_| {
                        fail(format!("'{}' is not a number of mines", value.trim()))
                    })?;
                    mines = Some(count);
                }
                continue;
            }
            // Column letters, on two lines if the board is wider than the alphabet. No square
            // is written with an A, so these cannot be mistaken for a row.
            let letters = |c: char| c.is_ascii_uppercase() || c == ' ';
            if rows.is_empty() && line.contains('A') && line.chars().all(letters) {
                labelled = true;
                continue;
            }
            let body = if labelled {
                let label = (rows.len() + 1).to_string();
                line.strip_prefix(label.as_str())
                    .filter(|rest| rest.starts_with([' ', '[']))
                    .ok_or_else(|| fail(format!("expected the label of row {label}")))?
            } else {
                line
            };
            let mut row = Vec::new();
            for c in body.chars() {
                match Cell::from_symbol(c) {
                    Some(cell) => row.push(cell),
                    // Square brackets are the cursor of a board copied off the screen.
                    None if c.is_whitespace() || (labelled && matches!(c, '[' | ']')) => {}
                    None => {
                        return Err(fail(format!(
                            "'{c}' is not a square: use # closed, F flagged, * mine, . or a number"
                        )))
                    }
                }
            }
            if let Some(first) = rows.first() {
                if first.len() != row.len() {
                    return Err(fail(format!(
                        "this row has {} squares and the first has {}",
                        row.len(),
                        first.len()
                    )));
                }
            }
            rows.push(row);
        }
        if rows.is_empty() {
            return Err("there is no board in the input".into());
        }
        let size = Size::new(rows[0].len(), rows.len())?;
        Ok(View {
            size,
            mines,
            cells: rows.concat(),
        })
    }

    pub fn to_text(&self) -> String {
        let mut out = String::new();
        if let Some(mines) = self.mines {
            out.push_str(&format!("mines: {mines}\n"));
        }
        for row in self.cells.chunks(self.size.w) {
            let symbols: Vec<String> = row.iter().map(|c| c.symbol().to_string()).collect();
            out.push_str(&symbols.join(" "));
            out.push('\n');
        }
        out
    }
}

/// Where the mines really are.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Field {
    pub size: Size,
    pub mined: Vec<bool>,
}

impl Field {
    pub fn mines(&self) -> usize {
        self.mined.iter().filter(|&&m| m).count()
    }

    pub fn number(&self, cell: usize) -> u8 {
        self.size.around(cell).filter(|&n| self.mined[n]).count() as u8
    }

    /// Opens `cell` in `view`, and everything reachable from it through squares that touch no
    /// mine. Flagged squares are left alone, as they are when a player clicks. Returns the
    /// squares opened. `cell` must not be a mine.
    pub fn open(&self, view: &mut View, cell: usize) -> Vec<usize> {
        let mut opened = Vec::new();
        let mut todo = vec![cell];
        while let Some(c) = todo.pop() {
            if view.cells[c] != Cell::Closed {
                continue;
            }
            let number = self.number(c);
            view.cells[c] = Cell::Open(number);
            opened.push(c);
            if number == 0 {
                todo.extend(self.size.around(c));
            }
        }
        opened
    }

    /// The whole board, face up.
    pub fn revealed(&self) -> View {
        let cells = (0..self.size.area())
            .map(|c| match self.mined[c] {
                true => Cell::Mine,
                false => Cell::Open(self.number(c)),
            })
            .collect();
        View {
            size: self.size,
            mines: Some(self.mines()),
            cells,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn columns_count_like_a_spreadsheet() {
        let names: Vec<String> = [0, 25, 26, 51, 52, 701, 702]
            .iter()
            .map(|&x| column_name(x))
            .collect();
        assert_eq!(names, ["A", "Z", "AA", "AZ", "BA", "ZZ", "AAA"]);
    }

    #[test]
    fn every_square_name_reads_back() {
        for size in [
            Size { w: 1, h: 1 },
            Size { w: 30, h: 16 },
            Size { w: 1000, h: 1 },
        ] {
            for cell in 0..size.area() {
                let name = size.name(cell);
                assert_eq!(size.parse_name(&name), Ok(cell), "{name}");
                assert_eq!(size.parse_name(&name.to_lowercase()), Ok(cell));
            }
        }
    }

    #[test]
    fn bad_square_names_are_refused() {
        let size = Size { w: 9, h: 9 };
        for name in [
            "",
            "A",
            "5",
            "5A",
            "A0",
            "A-1",
            "A1B",
            "A 1",
            "é1",
            "AAAA1",
            "A99999999999999999999",
        ] {
            assert!(size.parse_name(name).is_err(), "{name:?} was accepted");
        }
        assert_eq!(
            size.parse_name("j1").unwrap_err(),
            "J1 is off the board, which ends at I9"
        );
        assert!(size.parse_name("A10").is_err());
    }

    #[test]
    fn neighbours_stop_at_the_edges() {
        let size = Size { w: 4, h: 3 };
        let near = |c| size.around(c).collect::<Vec<_>>();
        assert_eq!(near(0), [1, 4, 5]);
        assert_eq!(near(3), [2, 6, 7]);
        assert_eq!(near(5), [0, 1, 2, 4, 6, 8, 9, 10]);
        assert_eq!(near(11), [6, 7, 10]);
        assert_eq!(Size { w: 1, h: 1 }.around(0).count(), 0);
    }

    #[test]
    fn a_position_survives_a_round_trip() {
        let text = "mines: 3\n. 1 # F\n1 2 * 8\n";
        let view = View::parse(text).unwrap();
        assert_eq!(view.size, Size { w: 4, h: 2 });
        assert_eq!(view.mines, Some(3));
        assert_eq!(view.to_text(), text);
    }

    #[test]
    fn spaces_blank_lines_and_zeros_are_optional_spellings() {
        let tight = View::parse("01#\n\n11#\n").unwrap();
        let loose = View::parse("  . 1 #  \n1 1 #").unwrap();
        assert_eq!(tight, loose);
        assert_eq!(tight.mines, None);
    }

    #[test]
    fn a_board_copied_off_the_screen_reads_the_same() {
        let copied = View::parse("     A B C\n  1  . 1 #\n  2  1[2]#\n  3  # # F\n").unwrap();
        let plain = View::parse(". 1 #\n1 2 #\n# # F\n").unwrap();
        assert_eq!(copied, plain);
        // The cursor can sit against the row label.
        let edge = View::parse("     A B\n  1 [#]1\n").unwrap();
        assert_eq!(edge, View::parse("#1").unwrap());
        // Row 1 must not be mistaken for row 11, nor a missing row pass unnoticed.
        assert!(View::parse("A B\n1 # #\n3 # #\n").is_err());
        assert!(View::parse("A B\n11 # #\n").is_err());
    }

    #[test]
    fn broken_input_names_the_line() {
        let err = |text: &str| View::parse(text).unwrap_err();
        assert!(err("1 #\n1 # #\n").starts_with("line 2: this row has 3 squares"));
        assert!(err("1 #\n1 ?\n").starts_with("line 2: '?' is not a square"));
        assert!(err("1 9\n").starts_with("line 1: '9' is not a square"));
        assert!(err("mines: ten\n1 #\n").starts_with("line 1: 'ten' is not a number of mines"));
        assert!(err("mines: -1\n1 #\n").starts_with("line 1:"));
        assert!(err("mine: 3\n1 #\n").starts_with("line 1: unknown header 'mine'"));
        assert_eq!(err(" \n\n"), "there is no board in the input");
        assert!(err(&"#".repeat(MAX_AREA + 1)).contains("too big"));
        assert!(err("1 [#]\n").contains("'['"));
    }

    #[test]
    fn opening_a_blank_square_opens_its_whole_region() {
        // One mine in the top right corner of a 4x3 board.
        let size = Size { w: 4, h: 3 };
        let mut mined = vec![false; 12];
        mined[3] = true;
        let field = Field { size, mined };
        let mut view = View::closed(size, Some(1));
        let opened = field.open(&mut view, 8);
        assert_eq!(opened.len(), 11);
        assert_eq!(view.to_text(), "mines: 1\n. . 1 #\n. . 1 1\n. . . .\n");
    }

    #[test]
    fn opening_a_number_opens_nothing_else_and_flags_block_the_flood() {
        let size = Size { w: 4, h: 3 };
        let mut mined = vec![false; 12];
        mined[3] = true;
        let field = Field { size, mined };
        let mut view = View::closed(size, Some(1));
        assert_eq!(field.open(&mut view, 2), [2]);
        assert_eq!(field.open(&mut view, 2), [0; 0], "already open");
        view.cells[0] = Cell::Flagged;
        field.open(&mut view, 8);
        assert_eq!(view.cells[0], Cell::Flagged);
    }
}
