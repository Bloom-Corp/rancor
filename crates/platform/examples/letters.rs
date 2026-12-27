//! How long does it take to find everything that can be clicked in the window in front, or in this one? Says only how many.
use rancor_platform::{reader, wins};
use std::sync::{mpsc::channel, Arc, Mutex};
fn main() {
    let h = std::env::args().nth(1).and_then(|a| a.parse().ok()).unwrap_or_else(wins::foreground);
    let (tx, rx) = channel();
    let tx = Mutex::new(tx);
    let post: rancor_platform::Post<reader::Spots> = Arc::new(move |s| {
        let _ = tx.lock().unwrap().send((s.all.len(), s.ms));
    });
    for _ in 0..5 {
        reader::spots(h, post.clone());
        println!("{:?}", rx.recv().unwrap());
    }
}
