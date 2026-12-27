//! The error table and the log reader, on real logs of the deployed program.

use backrun_onchain_sdk::*;

fn logs(name: &str) -> Vec<&'static str> {
    let block = include_str!("data/failure-logs.txt").split("== ").find(|b| b.lines().next() == Some(name)).expect(name);
    block.lines().skip(1).collect()
}

#[test]
fn real_logs() {
    assert_eq!(read_failure(&logs("landed")), None);
    for (name, code, action) in [("55", 55, Action::Forget), ("144", 144, Action::FixSetup), ("0", 0, Action::FixSetup)] {
        let f = read_failure(&logs(name)).unwrap();
        assert_eq!((f.program, f.reason.clone(), f.action()), (constants::PROGRAM_ID, Reason::Code(code), action));
        assert_eq!(f.program_code().unwrap().code, code);
    }
    // A DEX's own error comes out of our instruction with the DEX's number.
    let f = read_failure(&logs("pump6027")).unwrap();
    assert_eq!((f.program, f.reason.clone(), f.action()), (constants::PUMP_AMM, Reason::Code(6027), Action::DropPool));
    assert_eq!(f.program_code(), None);
    for name in ["compute_a", "compute_b"] {
        assert_eq!(read_failure(&logs(name)).unwrap().action(), Action::MoreCompute);
    }
}

#[test]
fn whose_error_it_is() {
    // The Token program's 1 inside our instruction is not our code 1.
    let us = constants::PROGRAM_ID;
    let token = constants::SPL_TOKEN;
    let inside = [format!("Program {token} failed: custom program error: 0x1"), format!("Program {us} failed: custom program error: 0x1")];
    let f = read_failure(&inside).unwrap();
    assert_eq!((f.program, f.action(), f.program_code()), (token, Action::DropPool, None));
    // Another instruction of the transaction; nothing of ours ran.
    assert_eq!(read_failure(&inside[..1]).unwrap().action(), Action::NotOurs);
    // A program's free text cannot pose as a failure.
    assert_eq!(read_failure(&[format!("Program log: Program {us} failed: custom program error: 0x37")]), None);
    // A number the program does not have.
    assert_eq!(read_failure(&[format!("Program {us} failed: custom program error: 0x3e7")]).unwrap().action(), Action::Alert);
    assert_eq!(read_failure::<&str>(&[]), None);
}

/// "3, 40..42" -> 3, 40, 41, 42
fn numbers(cell: &str) -> Vec<u32> {
    let mut out = vec![];
    for p in cell.split(|c: char| !(c.is_ascii_digit() || c == '.')).filter(|p| p.starts_with(|c: char| c.is_ascii_digit())) {
        match p.split_once("..") {
            Some((a, b)) => out.extend(a.parse::<u32>().unwrap()..=b.parse().unwrap()),
            None => out.push(p.trim_matches('.').parse().unwrap()),
        }
    }
    out
}

/// The README's two tables and the code say the same.
#[test]
fn the_readme_agrees() {
    let readme = include_str!("../README.md").replace("\r\n", "\n");
    let (codes, actions) = readme.split_once("## Error codes the program can return").unwrap().1.split_once("### What to do with an error").unwrap();
    let mut seen = vec![];
    for row in codes.lines().filter(|l| l.starts_with("| ") && l.as_bytes()[2].is_ascii_digit()) {
        let cells: Vec<&str> = row.trim_matches('|').splitn(3, " | ").map(str::trim).collect();
        for n in numbers(cells[0]) {
            let c = program_code(n).unwrap_or_else(|| panic!("{n} is not in the code"));
            assert!(c.name == cells[1] || cells[1].contains('*'), "{n} {}", c.name);
            assert_eq!(c.meaning, cells[2], "{n}");
            seen.push(n);
        }
    }
    seen.sort();
    assert_eq!(seen, PROGRAM_CODES.iter().map(|c| c.code).collect::<Vec<_>>());
    let row = |start: &str| actions.lines().find(|l| l.starts_with(&format!("| {start}"))).expect(start).split('|').nth(2).map(numbers).unwrap();
    for (start, action) in [
        ("No trade", Action::Forget), ("The pool", Action::DropPool), ("Your setup", Action::FixSetup), ("The vault holds", Action::SmallerCeiling),
        ("Your build", Action::FixBuild), ("Vault lending", Action::UseOwnFunds), ("A pool or token", Action::BanPool),
    ] {
        let listed = row(start);
        for c in PROGRAM_CODES {
            assert_eq!(c.action == action, listed.contains(&c.code), "{} {action:?}", c.code);
        }
    }
}
