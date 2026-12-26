//! Small, display-only hints for slow folders across window launches.
//! No names, file contents or tree listings are written. Always recount.
//! Only worker threads touch the disk, and a missing cache is fine.
use super::*;
use std::{
    hash::{DefaultHasher, Hash, Hasher}, io::Read, sync::{Mutex, OnceLock},
    time::{SystemTime, UNIX_EPOCH},
};

const LIMIT: usize = 2048;
const WEEK: u64 = 7 * 86400;
const MAGIC: &[u8] = b"RX11SZ01";
type Hints = std::collections::HashMap<u64, (u64, u64)>;
static HINTS: OnceLock<Mutex<Hints>> = OnceLock::new();
static WRITER: Mutex<()> = Mutex::new(());

fn file() -> Option<PathBuf> {
    let path = PathBuf::from(env::var_os("LOCALAPPDATA")?);
    path.is_absolute().then(|| path.join(r"Explorer11\folder-sizes-v1.bin"))
}

fn now() -> u64 { SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs() }

fn key(dir: &Path, name: &str, stamp: u64) -> u64 {
    let mut hasher = DefaultHasher::new();
    (dir, name, stamp).hash(&mut hasher);
    hasher.finish()
}

fn decode(data: &[u8], now: u64) -> Hints {
    let mut hints = Hints::new();
    let Some(data) = data.strip_prefix(MAGIC) else { return hints };
    let (records, extra) = data.as_chunks::<24>();
    if !extra.is_empty() || records.len() > LIMIT { return hints; }
    for record in records {
        let [id, bytes, saved] = std::array::from_fn(|i| u64::from_le_bytes(record[i*8..i*8+8].try_into().unwrap()));
        if bytes != SIZE_UNKNOWN && saved <= now && now - saved < WEEK { hints.insert(id, (bytes, saved)); }
    }
    hints
}

fn read() -> Hints {
    let mut data = vec![];
    if let Some(path) = file() && let Ok(f) = fs::File::open(path)
        && f.take((LIMIT * 24 + MAGIC.len() + 1) as u64).read_to_end(&mut data).is_ok() {
        return decode(&data, now());
    }
    Hints::new()
}

pub(super) fn load() { HINTS.get_or_init(|| Mutex::new(read())); }

pub(super) fn get(dir: &Path, name: &str, stamp: u64) -> Option<u64> {
    let hints = HINTS.get()?.try_lock().ok()?;
    hints.get(&key(dir, name, stamp)).map(|(bytes, _)| *bytes)
}

fn encode(hints: &Hints) -> Vec<u8> {
    let mut records: Vec<_> = hints.iter().collect();
    records.sort_unstable_by_key(|(_, (_, saved))| std::cmp::Reverse(*saved));
    let mut data = MAGIC.to_vec();
    for (&id, &(bytes, saved)) in records.into_iter().take(LIMIT) {
        for n in [id, bytes, saved] { data.extend_from_slice(&n.to_le_bytes()); }
    }
    data
}

pub(super) fn remember(dir: &Path, name: &str, stamp: u64, bytes: u64) {
    if stamp == 0 || bytes == SIZE_UNKNOWN { return; }
    let Some(path) = file() else { return };
    let id = key(dir, name, stamp);
    let Ok(_writer) = WRITER.lock() else { return };
    let now = now();
    // Merge other windows' hints before replacing the bounded local file.
    let mut hints = read();
    if let Some(&(last, saved)) = hints.get(&id) && (last == bytes || now.saturating_sub(saved) < 60) { return; }
    hints.insert(id, (bytes, now));
    let data = encode(&hints);
    if let Some(current) = HINTS.get() && let Ok(mut current) = current.lock() { *current = decode(&data, now); }
    let _ = winrust_common::style::write_atomic_bytes(&path, &data);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn hints_are_bounded_and_have_no_filenames() {
        let dir = Path::new(r"C:\Unlisted");
        let id = key(dir, "Project", 10);
        let mut hints = Hints::new();
        hints.insert(id, (8_000_000_000, 900));
        let data = encode(&hints);
        assert_eq!(decode(&data, 905), hints);
        assert_eq!(data.len(), MAGIC.len() + 24);
        assert_ne!(id, key(dir, "Project", 11));
        assert_ne!(id, key(Path::new(r"D:\Unlisted"), "Project", 10));
        assert!(decode(&data, WEEK + 900).is_empty());
        assert!(decode(&data[..data.len()-1], 905).is_empty());
        for i in 0..4000 { hints.insert(i, (100, 905)); }
        assert_eq!(decode(&encode(&hints), 910).len(), LIMIT);
    }
}
