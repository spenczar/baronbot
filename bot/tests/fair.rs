//! Checks of the fair test itself (docs/02-fair-test.md, "Done when").

use bot::fair::{
    Results, Summary, Test, fresh_starts, journal_line, parse_journal_line, report, run, run_from,
    seats, summarize,
};
use bot::player::Player;

fn test(
    a: &Player,
    b: &Player,
    players: usize,
    deals: usize,
    seed: u64,
    threads: usize,
) -> (Results, Summary, String) {
    let starts = fresh_starts(players);
    let t = Test {
        a,
        field: std::slice::from_ref(b),
        starts: &starts,
        source: "fresh setups",
        deals,
        seed,
        threads,
        max_moves: 3000,
    };
    let r = run(&t);
    let s = summarize(&r);
    let text = report(&t, &s, "");
    (r, s, text)
}

fn random(salt: u64) -> Player {
    Player::parse(&format!("random,salt={salt}")).unwrap()
}

/// With the same random numbers, the games of a deal are one game played n times, so A
/// wins exactly one game's worth of wins out of n.
#[test]
fn a_player_against_itself_scores_exactly_one_in_n() {
    for n in [3, 4] {
        let (_, s, text) = test(&random(0), &random(0), n, 200, 1, 8);
        assert!(s.deals > 150, "too many stalls:\n{text}");
        let even = 1.0 / n as f64;
        assert!(
            (s.win.mean - even).abs() < 1e-12 && s.win.se < 1e-12,
            "{text}"
        );
        assert!(
            (s.share.mean - even).abs() < 1e-12 && s.share.se < 1e-12,
            "{text}"
        );
    }
}

#[test]
fn the_report_does_not_depend_on_threads() {
    let one = test(&random(0), &random(1), 3, 60, 7, 1).2;
    let many = test(&random(0), &random(1), 3, 60, 7, 6).2;
    assert_eq!(one, many);
}

/// A test taken up from the journal of one that stopped part way ends as if it had not
/// stopped, and records only the games it plays.
#[test]
fn a_test_taken_up_from_its_journal_ends_the_same() {
    let (a, b) = (random(0), random(1));
    let starts = fresh_starts(3);
    let t = Test {
        a: &a,
        field: std::slice::from_ref(&b),
        starts: &starts,
        source: "fresh setups",
        deals: 40,
        seed: 5,
        threads: 4,
        max_moves: 3000,
    };
    let whole = report(&t, &summarize(&run(&t)), "");
    let lines = std::sync::Mutex::new(Vec::new());
    let first = Test { deals: 25, ..t };
    run_from(&first, Vec::new(), &|g, game| {
        lines.lock().unwrap().push(journal_line(g, game, 3))
    });
    let lines = lines.into_inner().unwrap();
    assert_eq!(lines.len(), 75);
    // every other game, as if the test stopped with some games of a deal played
    let done: Vec<_> = lines
        .iter()
        .step_by(2)
        .map(|l| parse_journal_line(l, 3).unwrap())
        .collect();
    let played = std::sync::atomic::AtomicUsize::new(0);
    let r = run_from(&t, done.clone(), &|_, _| {
        played.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    });
    assert_eq!(played.into_inner(), 120 - done.len());
    assert_eq!(report(&t, &summarize(&r), ""), whole);
}

/// Two players of equal strength, made different only by their salt. Across seeds, their
/// win rates should scatter about as much as the reported standard error says. With 20
/// seeds the measured spread is itself uncertain by about 16%, so the bounds are wide.
#[test]
fn the_error_bar_matches_the_scatter() {
    let (mut means, mut ses) = (Vec::new(), Vec::new());
    for seed in 0..20 {
        let (_, s, _) = test(&random(0), &random(1), 3, 200, 1000 + seed, 8);
        means.push(s.win.mean);
        ses.push(s.win.se);
    }
    let k = means.len() as f64;
    let mean = means.iter().sum::<f64>() / k;
    let spread = (means.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / (k - 1.0)).sqrt();
    let se = ses.iter().sum::<f64>() / k;
    let ratio = spread / se;
    eprintln!("mean {mean:.4}  spread {spread:.4}  reported se {se:.4}  ratio {ratio:.2}");
    assert!(
        (0.6..1.5).contains(&ratio),
        "spread {spread:.4} against se {se:.4}"
    );
    assert!(
        (mean - 1.0 / 3.0).abs() < 3.0 * se / k.sqrt(),
        "mean {mean:.4}"
    );
}

/// A field takes the seats A leaves in turn: every game of a deal meets the same opponents
/// in the same order around the table, and the next deal starts one further on.
#[test]
fn a_field_takes_the_other_seats_in_turn() {
    let a = random(0);
    let field = [random(1), random(2), random(3)];
    let starts = fresh_starts(3);
    let t = Test {
        a: &a,
        field: &field,
        starts: &starts,
        source: "fresh setups",
        deals: 6,
        seed: 1,
        threads: 1,
        max_moves: 3000,
    };
    for deal in 0..6 {
        for seat in 0..3 {
            let at = seats(&t, deal, seat, 3);
            assert!(std::ptr::eq(at[seat], &a));
            let others: Vec<u64> = (0..3).filter(|&p| p != seat).map(|p| at[p].salt).collect();
            assert_eq!(others, vec![1 + deal as u64 % 3, 1 + (deal as u64 + 1) % 3]);
        }
    }
}
