//! A trial is consumed before any UI starts. There is deliberately no
//! persistent "keep" setting until independent policy rollback is proven.
use std::{fs, path::Path, time::Duration};

pub const TOKEN: &[u8] = b"winrust-preview-v1";

pub fn consume(file: &Path) -> bool {
    let Ok(meta) = file.symlink_metadata() else { return false };
    if !meta.is_file() || meta.len() != TOKEN.len() as u64 { return false; }
    let valid = meta.modified().and_then(|m| m.elapsed().map_err(std::io::Error::other))
        .is_ok_and(|age| age < Duration::from_secs(3600))
        && fs::read(file).is_ok_and(|data| data == TOKEN);
    fs::remove_file(file).is_ok() && valid
}

#[derive(Debug, PartialEq, Eq)]
pub enum Action { Wait, Running, Restart, Rescue, Stop }

#[derive(Default)]
pub struct Health {
    started: Duration,
    healthy: Option<Duration>,
    failures: u8,
    missing: Option<Duration>,
}

impl Health {
    pub fn tick(&mut self, now: Duration, alive: bool, ready: bool, ending: bool) -> Action {
        if ending { return Action::Stop; }
        if !alive {
            if self.failures >= 2 { return Action::Rescue; }
            self.failures += 1;
            self.healthy = None;
            self.missing = None;
            self.started = now;
            return Action::Restart;
        }
        if ready {
            self.missing = None;
            if now.saturating_sub(*self.healthy.get_or_insert(now)) >= Duration::from_secs(120) {
                self.failures = 0;
            }
            return Action::Running;
        }
        let since = if self.healthy.is_some() { now } else { self.started };
        let missing = *self.missing.get_or_insert(since);
        self.healthy = None;
        if now.saturating_sub(missing) >= Duration::from_secs(15) { Action::Rescue } else { Action::Wait }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Action::*;
    use Duration as D;

    #[test]
    fn trial_is_single_use_even_under_concurrent_start() {
        let p = std::env::temp_dir().join(format!("winrust-trial-{}", std::process::id()));
        fs::create_dir(&p).unwrap();
        let file = p.join("once");
        assert!(!consume(&file));
        fs::write(&file, vec![0; TOKEN.len()]).unwrap();
        assert!(!consume(&file));
        fs::write(&file, TOKEN).unwrap();
        fs::File::options().write(true).open(&file).unwrap()
            .set_modified(std::time::SystemTime::now() - D::from_secs(3601)).unwrap();
        assert!(!consume(&file));
        assert!(!file.exists());
        fs::write(&file, TOKEN).unwrap();
        let n = std::thread::scope(|s| {
            let a = s.spawn(|| consume(&file));
            let b = consume(&file);
            usize::from(a.join().unwrap()) + usize::from(b)
        });
        assert_eq!(n, 1);
        assert!(!consume(&file));
        fs::remove_dir(p).unwrap();
    }

    #[test]
    fn hung_ui_does_not_spawn_duplicate_desktops() {
        let mut h = Health::default();
        assert_eq!(h.tick(D::ZERO, true, false, false), Wait);
        assert_eq!(h.tick(D::from_secs(15), true, false, false), Rescue);
        assert_eq!(h.tick(D::from_secs(17), true, true, false), Running);
        assert_eq!(h.tick(D::from_secs(90), true, false, false), Wait);
        assert_eq!(h.tick(D::from_secs(105), true, false, false), Rescue);
    }

    #[test]
    fn repeated_crashes_stop_but_stable_sessions_refresh_the_budget() {
        let mut h = Health::default();
        for expected in [Restart, Restart, Rescue] {
            assert_eq!(h.tick(D::ZERO, false, false, false), expected);
        }
        for s in [1, 122] { assert_eq!(h.tick(D::from_secs(s), true, true, false), Running); }
        assert_eq!(h.tick(D::from_secs(123), false, false, false), Restart);
        assert_eq!(h.tick(D::from_secs(124), false, false, true), Stop);
    }
}
