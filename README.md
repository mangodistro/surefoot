# surefoot

Minesweeper for the terminal that never needs a guess. Every board it deals can be finished by
proof alone, and when you ask for a hint or open a mine it shows you the proof you missed, each
step resting on as few numbers as possible.

```
9x9   10 mines, 0 flagged   grade 2   seed 54 from E5
     A B C D E F G H I
  1  # # # # # # # # #
  2  # # # # # # # # #
  3  # # # # # # # # #
  4  # # # 1 1 1 1 # #
  5  # # # 1[.]. 1 # #
  6  # # # 1 . . 1 # #
  7  # # # 1 . . 2 # #
  8  # # # 1 1 1 1 # #
  9  # # # # # # # # #

H5 is safe. Suppose H5 is a mine. Then the 1 at G6 is full, so H6 and H7 are
clear. But now the 2 at G7 needs 2 mines and has only H8 left.

arrows move   space open   f flag   ? hint   n new   q quit
```

It also reads positions from other games and says what they prove, and prints boards for use
elsewhere.

## Why

Only 15% of random expert boards can be finished without guessing, even when the first click
opens an area. On the others you eventually flip a coin, and a loss teaches nothing. A loss on a
fair board does have a reason, but being shown where the mines were is not being shown what you
could have known. surefoot deals only the fair boards and explains the losses.

## Install

```console
$ cargo install --git https://github.com/mangodistro/surefoot
```

Or clone the repository and run `cargo build --release`; the binary is `target/release/surefoot`.
There are no dependencies outside the Rust standard library. It needs Rust 1.82 or later, and was
built and tested with 1.97 on Linux.

## Playing

```console
$ surefoot                      # 9x9 with 10 mines
$ surefoot expert               # 30x16 with 99, fits an 80x24 terminal
$ surefoot 20x12 --mines 40
$ surefoot expert --grade 3     # the hardest step combines exactly 3 numbers
```

| key | |
|---|---|
| arrows or `hjkl` | move |
| space | open a square, or everything around a number that has all its flags |
| `f` | flag |
| `?` | hint, with its proof |
| `u`, `r` | after hitting a mine: carry on, or reveal the board |
| `n`, `q` | new board, quit |

The mouse works too: left opens, right flags.

The board is dealt around the first square you open, which is always blank. Its *grade*, shown in
the top line, is how many numbers the hardest step has to combine. At grade 1 every step follows
from a single number. `--seed` deals a board again if the size, mines, grade option and first
square are the same.

Open a mine and you see what you were risking and what you could have done:

```
C3 was a mine. The chance of that was 33%, and you did not have to take it:
H5 is safe. Suppose H5 is a mine. Then the 1 at G6 is full, so H6 and H7 are
clear. But now the 2 at G7 needs 2 mines and has only H8 left.
```

A guess you survive gets the same treatment. The last line of the game adds it all up, as in
`Cleared in 22 moves, with 1 mine, 2 hints.`

## Analysing a position

`surefoot solve` reads a position from a file or standard input, one line per row: `#` closed, `F`
flagged, `*` a mine in view, `.` open and touching nothing, `1` to `8` open. A line `mines: N`
gives the total. A board copied out of the game's own screen works as well, labels included.

```console
$ cat position.txt
mines: 9
# # 1 . 2 # # #
1 1 1 . 2 # # #
. . . . 1 2 # #
1 1 1 . . 1 2 #
# # 3 1 1 . 1 1
# # # # 1 . . .
$ surefoot solve position.txt
       A   B   C   D   E   F   G   H
   1  ok   *   1   .   2   * 25% 25%
   2   1   1   1   .   2   *  ok 25%
   3   .   .   .   .   1   2   *  ok
   4   1   1   1   .   .   1   2   *
   5  ok   *   3   1   1   .   1   1
   6 25%   *  ok   *   1   .   .   .

5 safe, 8 sure to be mines, 4 undecided. The easiest to see:
C6 is safe, in 2 steps.
1. D6 is a mine. The 1 at E5 has only D6 for its mine.
2. C6 is safe. The 1 at D5 already touches its mine, D6.
```

The percentages come from counting every arrangement that fits, not from sampling. Without the
total they cannot be worked out, and undecided squares show `?`.

`--why SQUARE` asks about one square. Most answers are a sentence or two. This position, with
three numbers that each share a square with the other two, needs an argument by cases:

```console
$ printf '* # *\n# 4 #\n3 * 3\n* # *\n' | surefoot solve --why B1
B1 is a mine. Suppose B1 is clear. Now A2 is either a mine or clear.
  If A2 is a mine, the 4 at B2 is full, so C2 is clear. Then the 3 at C3 has
  only B4 left, so that is a mine. But now the 3 at A3 touches 4 mines.
  If A2 is clear, the 4 at B2 has only C2 left, so that is a mine. Then the 3 at
  C3 is full, so B4 is clear. But now the 3 at A3 has no square left for its
  last mine.
```

If a number was copied wrongly, the smallest set of numbers that contradict each other is named:

```console
$ printf '1 1 1 .\n# # # .\n1 3 1 .\n' | surefoot solve
surefoot: no arrangement of mines fits this position: the 1 at A1 and the 3 at B3 cannot both be right
```

The exit status is 0 if a square was proved safe or nothing is left to open, 1 if nothing could be
proved, and 2 for bad input or an impossible position.

## Dealing boards

```console
$ surefoot deal --seed 7
seed: 7
start: E5
grade: 1
tries: 1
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
```

`--opening` prints what the player sees after the first move, which `solve` can read.

`cargo run --release --example odds` reproduces the figure under *Why*, and shows how hard the
fair boards are:

```
board   mines  no guess needed  hardest step combines 1, 2, 3, 4, 5 or more numbers
9x9        10            90.9%   72.7%  25.0%   1.2%   0.9%   0.3%
16x16      40            70.4%   35.6%  59.1%   3.5%   1.1%   0.8%
30x16      99            15.2%    0.7%  75.7%  14.3%   5.2%   4.0%
```

## Design decisions

**Proof means every arrangement.** A square is safe if none of the arrangements of mines that fit
the numbers and the total has a mine there. Checking for known patterns would be less work, but it
would reject boards that only need a longer argument. The cost is that a step can be fair and
still brutal, which is what `--grade` is for. This definition also makes the promise hold after a
lucky guess: opening a square only ever rules arrangements out, so whatever was provable stays
provable, and there is a provable move until the board is done.

**Boards are thrown away, not repaired.** Layouts are drawn at random until one passes. The
alternative is to move mines around until the stuck part comes loose, which can cope with denser
boards but favours some layouts over others in ways that are hard to describe. Here every layout
that passes is equally likely. Expert takes about 7 tries and 30 ms. With 125 mines on the same
board it is over a thousand tries, still well under a second. At 150 it gives up after 50,000
tries, about two seconds, and says so. The tries are shared between threads, and the winner is the
first by number and not by time, so a seed gives the same board on any machine.

**The smallest proof is a minimum hitting set.** To prove a square safe, suppose it is a mine.
Pick some of the numbers, satisfy them under that supposition, go on adding numbers until no more
fit, and see which ones were left out. Any proof must use at least one of those. Collect a few
such left-out sets, and the smallest selection that hits all of them is the next one to try. The
first selection that cannot be satisfied is a proof, and nothing smaller can be. The search is
exponential in the size of the proof, which the table above says is nearly always tiny. What it
minimises is how many numbers you have to look at. That is not quite the same as how hard they are
to spot.

**The order of the count was wrong at first.** Squares touched by the same numbers are
interchangeable, so the solver sweeps over groups of them and merges partial assignments that
leave every number needing the same. The first version always took the group that left the fewest
numbers half-finished. That sounds right and is a trap: it hops between places that are cheap to
start, and the states of several half-finished places multiply. On 200 expert positions with up to
a third of the squares opened at random it averaged 14 ms, took 0.3 s at worst, and ran into the
memory limit on 4. Now it carries on with whichever number it started longest ago, so the
half-finished ones form a single front that moves across the board. The same positions average
1.1 ms, 22 ms at worst, and all of them finish.

**Doubles, and at most 1000 squares.** Every verdict rests on some count being exactly zero, so no
count may overflow or fade to nothing. On 1000 squares there are at most 2^1000 arrangements,
which a double can hold, and a count of whole things is either zero or at least one. The price is
the size limit. An undecided square is never displayed as 0% or 100%, however close it gets.

**`stty` instead of a dependency.** The Rust standard library cannot turn off a terminal's line
editing and echo. The choices were a crate, foreign function declarations with a struct layout per
operating system, or running `stty`. It runs `stty`, which costs a process per redraw and rules
out Windows for the game.

**A loss does not turn the board up.** You may want to carry on, and seeing the mines would spoil
it. The mine you hit stays in view, and the rest of the board can still be finished by proof.

## Limits

- The game needs `stty`, so it runs on Unix-like systems only. `solve` and `deal` do not use it.
  Only Linux has been tested.
- `solve` refuses positions whose numbers interlock too much to count in about 200 MB. That takes
  a large board with openings scattered all over it.
- Late in a game a proof can depend on the number of mines left. It then says how many mines are
  already accounted for without proving each one.
- A resized terminal is noticed at the next key press.
- If the game is killed outright the terminal stays in raw mode. `reset` brings it back.

## Tests

`cargo test` runs 70 tests in a few seconds. The core is checked against slow versions that try
everything: verdicts and chances against all arrangements on 3000 small positions, proof sizes
against every subset of the numbers, grades against boards played out in random order, and every
line of every argument against the numbers it names. A chi-squared test checks that dealing has no
favourites. Raw mode and the restoring of the screen are not covered by the suite; those were
checked by driving the program through a pseudo-terminal.

## License

MIT
