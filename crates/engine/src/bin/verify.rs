use suyan_core::*;
use suyan_engine::*;
// Run the actual per-key path with learning disabled. Keep personal entries
// out of process arguments, logs and failure messages.
fn measure(engine: &mut Engine, path: std::path::PathBuf, private: bool) -> anyhow::Result<()> {
    use std::time::Instant;
    let entries = std::fs::read_to_string(path)?;
    engine.settings.learning = false;
    engine.settings.fuzzy = false;
    engine.settings.page = 8;
    let start = Instant::now();
    let mut session = engine.session(false)?;
    let init = start.elapsed().as_millis();
    let mut times = vec![];
    let (mut total, mut first, mut visible, mut later, mut submitted) = (0, 0, 0, 0, 0);
    for line in entries
        .lines()
        .filter(|l| !l.starts_with('#') && !l.is_empty())
    {
        let mut parts = line.split('\t');
        let expected = parts.next().unwrap();
        let raw = parts
            .next()
            .ok_or_else(|| anyhow::anyhow!("missing code at row {}", total + 1))?;
        anyhow::ensure!(
            !raw.is_empty() && raw.bytes().all(|b| b.is_ascii_alphabetic() || b == b'\''),
            "invalid code at row {}",
            total + 1
        );
        total += 1;
        for c in raw.chars() {
            let now = Instant::now();
            session.input(Key::Char(c));
            times.push(now.elapsed().as_micros());
        }
        let rank = session.frame.choices.iter().position(|w| w == expected);
        if rank == Some(0) {
            first += 1;
        } else if !private {
            println!(
                "miss\t{}\t{}",
                expected,
                session.frame.choices.first().map_or("-", String::as_str)
            );
        }
        if rank.is_some() {
            visible += 1;
        }
        let mut found = rank;
        // A full first page of homophones is possible. Check the next pages
        // without revealing which private spelling needed a page turn.
        if private {
            while found.is_none() && session.frame.more && session.frame.page < 4 {
                session.input(Key::Next);
                found = session.frame.choices.iter().position(|w| w == expected);
            }
            if rank.is_none() && found.is_some() {
                later += 1;
            }
        }
        if let Some(index) = found {
            let frame = session.input(Key::Pick(index));
            if frame.commit == expected && frame.preedit.is_empty() {
                submitted += 1;
            }
        }
        session.input(Key::Esc);
    }
    anyhow::ensure!(total > 0, "empty test set");
    let first_key = times[0];
    times.sort_unstable();
    println!(
        "total={total} first={first} visible={visible} later={later} submitted={submitted} init_ms={init} keys={} p50_us={} p95_us={} p99_us={} max_us={} first_key_us={first_key}",
        times.len(),
        times[times.len() / 2],
        times[times.len() * 95 / 100],
        times[times.len() * 99 / 100],
        times.last().unwrap()
    );
    check_submissions(visible, later, submitted)
}

fn check_submissions(visible: usize, later: usize, submitted: usize) -> anyhow::Result<()> {
    anyhow::ensure!(visible + later > 0, "no expected candidate found");
    anyhow::ensure!(
        visible + later == submitted,
        "candidate and commit mismatch"
    );
    Ok(())
}

#[test]
fn benchmark_requires_a_real_commit_but_allows_ranking_misses() {
    assert!(check_submissions(0, 0, 0).is_err());
    assert!(check_submissions(1, 0, 0).is_err());
    assert!(check_submissions(1, 1, 1).is_err());
    assert!(check_submissions(0, 1, 1).is_ok());
    assert!(check_submissions(1, 0, 1).is_ok());
}

fn main() -> anyhow::Result<()> {
    let mut e = Engine::open()?;
    if let Some(mask) = std::env::args().nth(1) {
        if mask == "--personal" {
            return measure(&mut e, home().join("rime/lyshen_personal.txt"), true);
        }
        if mask == "--bench" {
            let path = std::env::args_os()
                .nth(2)
                .ok_or_else(|| anyhow::anyhow!("expected test TSV"))?;
            return measure(&mut e, path.into(), false);
        }
        let mask: u8 = mask.parse()?;
        e.settings.learning = false;
        e.settings.fuzzy = mask != 0;
        e.settings.fuzzy_retroflex = mask & 1 != 0;
        e.settings.fuzzy_nasals = mask & 2 != 0;
        e.settings.fuzzy_n_l = mask & 4 != 0;
        e.settings.page = 8;
        let mut s = e.session(false)?;
        for raw in std::env::args().skip(2) {
            for c in raw.chars() {
                s.input(Key::Char(c));
            }
            println!("{raw}\t{}", s.frame.choices.join(" "));
            if std::env::var_os("LYSHEN_CHECK_PICKS").is_some() {
                let choices = s.frame.choices.clone();
                for (i, shown) in choices.iter().take(3).enumerate() {
                    if i > 0 {
                        s.input(Key::Esc);
                        for c in raw.chars() {
                            s.input(Key::Char(c));
                        }
                    }
                    let picked = s.input(Key::Pick(i));
                    if !picked.commit.is_empty() {
                        anyhow::ensure!(
                            &picked.commit == shown,
                            "{raw} picked {i} {:?}, expected {shown}",
                            picked.commit
                        );
                    }
                }
            }
            s.input(Key::Esc);
        }
        return Ok(());
    }
    let mut s = e.session(false)?;
    for raw in [
        "nihao",
        "nh",
        "beijdx",
        "wojintianxiangqubeijing",
        "yinhang",
        "xi'an",
        "AIzhushou",
        "docker",
        "shujuku",
        "jintian",
        "ceshi",
        "woshizhongguoren",
    ] {
        for c in raw.chars() {
            s.input(Key::Char(c));
        }
        println!(
            "{} -> {} {:?} => {}",
            raw,
            s.frame.preedit.clone(),
            s.frame.choices.clone(),
            s.input(Key::Space).commit
        );
        s.input(Key::Esc);
    }
    Ok(())
}
