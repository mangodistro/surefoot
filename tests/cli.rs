//! The command as a user meets it: arguments, input, output and exit status.

use std::io::Write;
use std::process::{Command, Output, Stdio};

fn surefoot(args: &[&str], input: &str) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_surefoot"))
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    // The command may finish without reading its input.
    let _ = child.stdin.take().unwrap().write_all(input.as_bytes());
    child.wait_with_output().unwrap()
}

/// Standard output, standard error and exit status.
fn run(args: &[&str], input: &str) -> (String, String, i32) {
    let done = surefoot(args, input);
    (
        String::from_utf8(done.stdout).unwrap(),
        String::from_utf8(done.stderr).unwrap(),
        done.status.code().unwrap(),
    )
}

/// Runs a command that should be refused, and returns the complaint.
fn refused(args: &[&str], input: &str) -> String {
    let (out, err, status) = run(args, input);
    assert_eq!((out.as_str(), status), ("", 2), "{args:?} said {err}");
    err
}

#[test]
fn help_and_version() {
    for flag in ["--help", "-h"] {
        let (out, err, status) = run(&[flag], "");
        assert_eq!((err.as_str(), status), ("", 0));
        assert!(out.starts_with("surefoot: Minesweeper"));
        assert!(out.lines().all(|l| l.chars().count() <= 80));
    }
    // It wins over whatever else is there.
    assert_eq!(run(&["solve", "--nonsense", "--help"], "").2, 0);
    let (out, _, status) = run(&["--version"], "");
    assert_eq!(
        (out, status),
        (format!("surefoot {}\n", env!("CARGO_PKG_VERSION")), 0)
    );
}

#[test]
fn solve_charts_a_position_and_explains_a_move() {
    let position = "mines: 10\n\
        . . . . 1 # # # #\n\
        . . . . 2 # # # #\n\
        . . . . 1 # # # #\n\
        1 1 1 . 1 1 # # #\n\
        # # 1 . . 1 # # #\n\
        # # 1 . . 1 # # #\n\
        # # 1 1 1 1 # # #\n\
        # # # # # # # # #\n\
        # # # # # # # # #\n";
    let (out, err, status) = run(&["solve"], position);
    assert_eq!((err.as_str(), status), ("", 0));
    let rows: Vec<Vec<&str>> = out
        .lines()
        .take(10)
        .map(|l| l.split_whitespace().collect())
        .collect();
    assert_eq!(rows[0], ["A", "B", "C", "D", "E", "F", "G", "H", "I"]);
    // E4 touches only F3, which makes F3 the mine of E3 too. So F2 is clear and F1 is not.
    let column_f: Vec<&str> = rows[1..=4].iter().map(|row| row[6]).collect();
    assert_eq!(column_f, ["*", "ok", "*", "1"]);
    assert!(out.contains("The easiest to see:\n"), "{out}");
    assert!(!out.contains('\x1b'), "no color in a pipe");
}

#[test]
fn a_dealt_opening_always_has_a_provable_move() {
    for board in [
        &["beginner"][..],
        &["intermediate"],
        &["expert"],
        &["14x9", "--mines", "20"],
    ] {
        for seed in ["1", "2", "3"] {
            let deal = [&["deal", "--opening", "--seed", seed], board].concat();
            let (opening, _, status) = run(&deal, "");
            assert_eq!(status, 0);
            let (out, _, status) = run(&["solve", "-"], &opening);
            assert_eq!(status, 0, "{opening}\n{out}");
        }
    }
}

#[test]
fn deals_are_repeatable_and_say_how_to_repeat_them() {
    let args = [
        "deal",
        "intermediate",
        "--seed",
        "42",
        "--start",
        "c4",
        "--grade",
        "2",
    ];
    let (first, _, status) = run(&args, "");
    assert_eq!(status, 0);
    assert!(
        first.starts_with("seed: 42\nstart: C4\ngrade: 2\ntries: "),
        "{first}"
    );
    assert!(first.contains("\nmines: 40\n"));
    assert_eq!(first.matches('*').count(), 40);
    assert_eq!(run(&args, "").0, first);
    let (other, _, _) = run(&["deal", "intermediate", "--seed", "43"], "");
    assert_ne!(first, other);
    // Without a seed, the one that was picked is printed, and it works.
    let (random, _, _) = run(&["deal"], "");
    let seed = random
        .lines()
        .next()
        .unwrap()
        .strip_prefix("seed: ")
        .unwrap();
    assert_eq!(run(&["deal", "--seed", seed], "").0, random);
}

#[test]
fn an_opening_hides_the_mines_of_the_same_board() {
    let board = |args: &[&str]| -> Vec<String> {
        let (out, _, _) = run(args, "");
        out.lines()
            .skip_while(|l| l.contains(':'))
            .map(String::from)
            .collect()
    };
    let full = board(&["deal", "--seed", "9"]);
    let opening = board(&["deal", "--seed", "9", "--opening"]);
    let (full, opening) = (full.join("\n"), opening.join("\n"));
    assert!(!opening.contains('*'));
    assert!(opening.contains('#') && opening.contains('.'));
    for (shown, real) in opening.chars().zip(full.chars()) {
        assert!(shown == real || shown == '#', "{shown} is really {real}");
    }
}

#[test]
fn nothing_provable_is_status_1() {
    let (out, err, status) = run(&["solve"], "mines: 1\n# #\n1 1\n");
    assert_eq!((err.as_str(), status), ("", 1));
    assert!(out.contains("50% 50%"));
    assert!(
        out.ends_with("The least risky is A1, with a 50% chance of a\nmine.\n"),
        "{out}"
    );
    let (out, _, status) = run(&["solve"], "# #\n1 1\n");
    assert_eq!(status, 1);
    assert!(out.contains("Add --mines N to see the chances."));
    // The option stands in for the missing header, and wins over one that is there.
    assert!(run(&["solve", "--mines=1"], "# #\n1 1\n").0.contains("50%"));
    assert_eq!(
        run(&["solve", "--mines", "2"], "mines: 1\n# # #\n1 1 .\n").2,
        2
    );
}

#[test]
fn why_proves_one_square_or_says_it_cannot() {
    let position = "mines: 2\n# # # #\n1 2 2 1\n";
    let why = |square: &str| run(&["solve", "--why", square], position);
    let (out, _, status) = why("b1");
    assert_eq!(status, 0);
    assert!(
        out.starts_with("B1 is a mine. Suppose B1 is clear."),
        "{out}"
    );
    assert_eq!(why("A1").2, 0);
    let (out, _, status) = run(&["solve", "--why", "A1"], "mines: 1\n# # #\n1 1 #\n");
    assert_eq!(
        (out.as_str(), status),
        (
            "A1 is not settled: 50% of the arrangements that fit have a mine there.\n",
            1
        )
    );
    assert!(refused(&["solve", "--why", "A2"], position).contains("A2 is not closed"));
    assert!(refused(&["solve", "--why", "E1"], position).contains("off the board"));
    assert!(refused(&["solve", "--why", "7"], position).contains("not a square"));
}

#[test]
fn a_finished_board_leaves_nothing_to_do() {
    let (out, _, status) = run(&["solve"], "1 1\n1 F\n");
    assert_eq!(status, 0);
    assert!(out.ends_with("Nothing is left to open.\n"), "{out}");
    let (_, _, status) = run(&["solve"], "1 1\n1 *\n");
    assert_eq!(status, 0);
}

#[test]
fn wrong_flags_are_reported() {
    // A flag that could be right is not commented on.
    let (out, _, status) = run(&["solve"], "F #\n1 1\n");
    assert_eq!(status, 1);
    assert!(!out.contains("Flagged"), "{out}");
    let (out, _, status) = run(&["solve"], "* 1 F\n1 1 #\n");
    assert_eq!(status, 0);
    assert!(out.contains("Flagged but safe: C1.\n"), "{out}");
}

#[test]
fn impossible_positions_name_the_numbers_at_fault() {
    let err = refused(&["solve"], "1 1 1 .\n# # # .\n1 3 1 .\n");
    assert_eq!(
        err,
        "surefoot: no arrangement of mines fits this position: the 1 at A1 and the 3 at B3 cannot \
         both be right\n"
    );
}

#[test]
fn bad_usage_is_refused_with_a_reason() {
    for (args, reason) in [
        (
            &["solve", "--seed", "1"][..],
            "--seed means nothing to solve",
        ),
        (&["deal", "--why", "A1"], "--why means nothing to deal"),
        (&["--opening"], "--opening means nothing to the game"),
        (&["deal", "9by9"], "'9by9' is not a board"),
        (&["deal", "20x12"], "needs --mines N"),
        (&["deal", "50x50", "--mines", "9"], "at most 1000 squares"),
        (&["deal", "0x5", "--mines", "1"], "at least one row"),
        (&["deal", "9x9", "--mines", "80"], "leaves room for 72"),
        (&["deal", "9x9", "--mines", "0"], "at least one mine"),
        (
            &["deal", "beginner", "expert"],
            "unexpected argument 'expert'",
        ),
        (&["deal", "--start", "J1"], "J1 is off the board"),
        (
            &["deal", "--seed", "-1"],
            "--seed needs a whole number, not '-1'",
        ),
        (&["deal", "--seed"], "--seed needs a value"),
        (&["deal", "--grade", "0"], "--grade starts at 1"),
        (&["deal", "--opening=yes"], "--opening takes no value"),
        (&["--frobnicate"], "unknown option --frobnicate"),
        (&["-x"], "unknown option -x"),
        (&["solve", "a", "b"], "unexpected argument 'b'"),
        (&["solve", "no/such/file"], "no/such/file: "),
        (&["expert"], "the game needs a terminal"),
        (&["play", "expert"], "the game needs a terminal"),
    ] {
        let err = refused(args, "");
        assert!(
            err.starts_with("surefoot: ") && err.contains(reason),
            "{args:?} said {err}"
        );
        assert_eq!(err.lines().count(), 1, "{err}");
    }
}

#[test]
fn bad_input_is_refused_with_its_place() {
    assert!(refused(&["solve"], "").contains("standard input: there is no board"));
    assert!(refused(&["solve"], "1 #\n1 # #\n").contains("standard input: line 2: this row has 3"));
    let done = Command::new(env!("CARGO_BIN_EXE_surefoot"))
        .args(["solve", env!("CARGO_BIN_EXE_surefoot")])
        .output()
        .unwrap();
    assert_eq!(done.status.code(), Some(2), "a file that is not text");
    let huge = refused(&["solve"], "mines: 18446744073709551615\n# #\n1 1\n");
    assert!(huge.contains("do not fit on 4 squares"), "{huge}");
}

#[test]
fn a_reader_that_leaves_early_is_not_an_error() {
    let mut child = Command::new(env!("CARGO_BIN_EXE_surefoot"))
        .args(["deal", "40x25", "--mines", "150", "--seed", "1"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    drop(child.stdout.take());
    let done = child.wait_with_output().unwrap();
    assert_eq!(String::from_utf8_lossy(&done.stderr), "");
    assert_eq!(done.status.code(), Some(0));
}
