//! JSON that somebody copied, made easy to read. The order of what is in it stays, and so does every number as it was
//! written: only the spaces between the parts change.

/// Two spaces for every step inwards. Nothing when it is no JSON, or only a single value.
pub fn tidy(text: &str) -> Option<String> {
    let text = text.trim().trim_start_matches('\u{feff}').trim_start();
    if !text.starts_with(['{', '[']) || serde_json::from_str::<serde::de::IgnoredAny>(text).is_err() {
        return None;
    }
    let mut out = String::with_capacity(text.len() * 2);
    let line = |out: &mut String, deep: usize| {
        out.push('\n');
        out.extend(std::iter::repeat_n("  ", deep));
    };
    let (mut deep, mut quoted, mut escaped) = (0usize, false, false);
    let mut it = text.chars().filter(|c| *c != '\r').peekable();
    while let Some(c) = it.next() {
        if quoted {
            out.push(c);
            quoted = escaped || c != '"';
            escaped = !escaped && c == '\\';
            continue;
        }
        match c {
            '"' => {
                quoted = true;
                out.push(c);
            }
            '{' | '[' => {
                out.push(c);
                while it.peek().is_some_and(|n| n.is_whitespace()) {
                    it.next();
                }
                // Something with nothing in it stays together.
                if let Some(end) = it.next_if(|n| matches!(n, '}' | ']')) {
                    out.push(end);
                } else {
                    deep += 1;
                    line(&mut out, deep);
                }
            }
            '}' | ']' => {
                deep = deep.saturating_sub(1);
                line(&mut out, deep);
                out.push(c);
            }
            ',' => {
                out.push(c);
                line(&mut out, deep);
            }
            ':' => out += ": ",
            c if c.is_whitespace() => {}
            c => out.push(c),
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn what_is_in_it_stays_as_it_was() {
        let t = tidy(r#" {"b":1.50,"a":[1,2,{"x":"a, \"b\": {c}"}],"none":{},"empty":[ ],"e":1e9} "#).unwrap();
        assert_eq!(t, "{\n  \"b\": 1.50,\n  \"a\": [\n    1,\n    2,\n    {\n      \"x\": \"a, \\\"b\\\": {c}\"\n    }\n  ],\n  \"none\": {},\n  \"empty\": [],\n  \"e\": 1e9\n}");
        // Once more changes nothing.
        assert_eq!(tidy(&t).unwrap(), t);
        assert_eq!(tidy(r#"{"p":"C:\\","q":1}"#).unwrap(), "{\n  \"p\": \"C:\\\\\",\n  \"q\": 1\n}");
    }
    #[test]
    fn what_is_none_is_left_alone() {
        for t in ["", "hello", "{", "{a:1}", "[1,]", "12", "\"word\"", "{} {}"] {
            assert_eq!(tidy(t), None, "{t}");
        }
    }
}
