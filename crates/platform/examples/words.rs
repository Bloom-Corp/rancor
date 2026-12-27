//! For so many seconds: says what the mouse marks, and what text that was.
use rancor_platform::{reader, seek};
use std::sync::{atomic::Ordering::Relaxed, Arc};
fn main() {
    let secs = std::env::args().nth(1).and_then(|a| a.parse().ok()).unwrap_or(15);
    seek::MARKS.store(true, Relaxed);
    seek::start(Arc::new(|m| {
        if let seek::Mouse::Marked(m) = m {
            println!("{m:?}");
            reader::marked(m, vec![], Arc::new(|c| println!("{:?} {:?}", c.text.chars().take(80).collect::<String>(), c.around)));
        }
    }));
    std::thread::sleep(std::time::Duration::from_secs(secs));
}
