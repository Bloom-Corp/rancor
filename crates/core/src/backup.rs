//! Everything somebody has set up, in one file.
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// What such a file is called at the end.
pub const EXT: &str = "rancor";
/// What belongs in it. Nothing else is ever written back, whatever a file says.
pub const PARTS: [&str; 6] = ["config.toml", "todos.json", "events.json", "layouts.json", "emoji.json", "notes.json"];

#[derive(Serialize, Deserialize)]
struct Whole {
    /// How it is laid out, for later.
    rancor: u32,
    made: i64,
    parts: BTreeMap<String, String>,
}
pub fn pack(now: i64, parts: impl IntoIterator<Item = (String, String)>) -> String {
    let parts = parts.into_iter().filter(|p| PARTS.contains(&p.0.as_str())).collect();
    serde_json::to_string_pretty(&Whole { rancor: 1, made: now, parts }).unwrap_or_default()
}
/// When it was made and what is in it; `None` if it is something else, or too new.
pub fn unpack(text: &str) -> Option<(i64, BTreeMap<String, String>)> {
    let mut w: Whole = serde_json::from_str(text).ok().filter(|w: &Whole| w.rancor == 1)?;
    w.parts.retain(|k, _| PARTS.contains(&k.as_str()));
    // Without the settings it is not what it says.
    w.parts.get("config.toml")?.parse::<toml::Table>().ok()?;
    Some((w.made, w.parts))
}
/// One part of it as what it is.
pub fn part<T: serde::de::DeserializeOwned>(all: &BTreeMap<String, String>, name: &str) -> Option<T> {
    serde_json::from_str(all.get(name)?).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn there_and_back() {
        let v = [("config.toml", "[look]\ntint = 0.5\n"), ("todos.json", "[]"), ("..\\evil.exe", "x")].map(|(a, b)| (a.to_string(), b.to_string()));
        let (made, parts) = unpack(&pack(77, v)).unwrap();
        assert_eq!((made, parts.len(), parts["todos.json"].as_str()), (77, 2, "[]"));
    }
    #[test]
    fn other_files_are_left_alone() {
        for t in ["", "{}", "[1]", r#"{"rancor":1,"made":1,"parts":{}}"#, r#"{"rancor":2,"made":1,"parts":{"config.toml":""}}"#, r#"{"rancor":1,"made":1,"parts":{"config.toml":"= ["}}"#] {
            assert!(unpack(t).is_none(), "{t}");
        }
    }
}
