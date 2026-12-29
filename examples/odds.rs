//! How often a random board can be finished without guessing, and how hard the ones that can
//! are. Prints the table in the README: cargo run --release --example odds

use surefoot::board::Size;
use surefoot::deal::{grade, scatter, solvable, Rng};

fn main() {
    println!("board   mines  no guess needed  hardest step combines 1, 2, 3, 4, 5 or more numbers");
    for (w, h, mines, layouts) in [(9, 9, 10, 20_000), (16, 16, 40, 8_000), (30, 16, 99, 8_000)] {
        let size = Size { w, h };
        let start = size.at(w / 2, h / 2);
        let mut rng = Rng::new(1);
        let mut grades = [0; 5];
        for _ in 0..layouts {
            let field = scatter(size, mines, start, &mut rng);
            if solvable(&field, start) {
                let hardest = grade(&field, start).expect("no dealt board is that tangled");
                grades[hardest.min(5) - 1] += 1;
            }
        }
        let passed: usize = grades.iter().sum();
        let share = |n: usize, of: usize| format!("{:.1}%", 100.0 * n as f64 / of as f64);
        let spread: Vec<String> = grades
            .iter()
            .map(|&n| format!("{:>6}", share(n, passed)))
            .collect();
        println!(
            "{:<7} {mines:>5}  {:>15}  {}",
            size.to_string(),
            share(passed, layouts),
            spread.join(" ")
        );
    }
}
