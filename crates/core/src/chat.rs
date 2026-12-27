//! The assistant: what goes to a model and what comes back, and what of it may be done. Three ways of speaking with a model are
//! known: Anthropic's, the one many other servers share, and Ollama's own. Nothing here goes online.
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};

/// Who thinks.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Brain {
    /// Nobody yet. The assistant is off.
    #[default]
    None,
    /// A model on this computer.
    Here,
    /// Claude, with the user's own key.
    Claude,
    /// Claude Code, which is installed here and knows its user.
    Code,
    /// Another server, with the user's own key.
    Server,
}
/// How it is spoken with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tongue {
    Claude,
    Ollama,
    Open,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Mind {
    pub brain: Brain,
    pub model: String,
    /// Where the server is, for those that have an address.
    pub url: String,
    /// It may only talk.
    pub talk_only: bool,
}
pub const CLAUDE: [(&str, &str); 4] =
    [("claude-opus-5-6", "Claude Opus 5.6"), ("claude-sonnet-5-6", "Claude Sonnet 5.6"), ("claude-haiku-5-5", "Claude Haiku 5.5"), ("claude-fable-5-2", "Claude Fable 5.2")];
pub const OLLAMA: &str = "http://127.0.0.1:11434";
/// LM Studio and others that listen on this computer.
pub const NEAR: [&str; 2] = ["http://127.0.0.1:1234", "http://127.0.0.1:8080"];
/// So many words fit in the head of a model on this computer. More would not fit into small graphics cards.
const ROOM: u32 = 16_384;
/// The answers of tools that a small model still sees whole.
const FRESH: usize = 4;

impl Mind {
    pub fn on(&self) -> bool {
        match self.brain {
            Brain::None => false,
            Brain::Code => true,
            Brain::Claude => !self.model.is_empty(),
            Brain::Here | Brain::Server => !self.model.is_empty() && !self.url.is_empty(),
        }
    }
    pub fn tongue(&self) -> Tongue {
        match self.brain {
            Brain::Claude | Brain::Code => Tongue::Claude,
            _ if self.url.trim_end_matches('/').ends_with(":11434") => Tongue::Ollama,
            _ => Tongue::Open,
        }
    }
    /// What it is called where people see it.
    pub fn name(&self) -> String {
        if self.brain == Brain::Code {
            return "Claude Code".into();
        }
        CLAUDE.iter().find(|m| m.0 == self.model).map_or_else(|| self.model.clone(), |m| m.1.into())
    }
    /// Where a question goes.
    pub fn place(&self) -> String {
        match self.tongue() {
            Tongue::Claude => "https://api.anthropic.com/v1/messages".into(),
            Tongue::Ollama => format!("{}/api/chat", self.url.trim_end_matches('/')),
            Tongue::Open => format!("{}/chat/completions", base(&self.url)),
        }
    }
    /// Where it says which models it has.
    pub fn list(&self) -> String {
        match self.tongue() {
            Tongue::Claude => "https://api.anthropic.com/v1/models".into(),
            Tongue::Ollama => format!("{}/api/tags", self.url.trim_end_matches('/')),
            Tongue::Open => format!("{}/models", base(&self.url)),
        }
    }
    /// Without the kind of what is sent.
    pub fn headers(&self, key: &str) -> Vec<(&'static str, String)> {
        match self.tongue() {
            Tongue::Claude => {
                let mut v = vec![("x-api-key", key.to_string()), ("anthropic-version", "2026-10-21".into())];
                if self.newest() {
                    v.push(("anthropic-beta", "server-side-fallback-2026-07-01,thinking-display-updates-2026-08-18".into()));
                }
                v
            }
            _ if key.is_empty() => vec![],
            _ => vec![("Authorization", format!("Bearer {key}"))],
        }
    }
    /// Opus, Sonnet and Fable tell what they are doing between two steps, and another model takes over when one refuses.
    fn newest(&self) -> bool {
        !self.model.contains("haiku")
    }
    /// The whole question. `said`: everything so far, exactly as it was sent and received.
    pub fn body(&self, system: &str, tools: &[Value], said: &[Value]) -> Value {
        match self.tongue() {
            Tongue::Claude => {
                let tools: Vec<Value> = tools.iter().map(|t| json!({ "name": t["name"], "description": t["description"], "input_schema": t["inputSchema"] })).collect();
                let mut b = json!({
                    "model": self.model, "max_tokens": 32_000, "stream": true,
                    "system": system, "messages": said,
                    "output_config": { "effort": "medium" },
                    "cache_control": { "type": "ephemeral" },
                });
                b["thinking"] = json!({ "type": "adaptive" });
                if self.newest() {
                    b["thinking"]["display"] = "updates".into();
                    b["fallbacks"] = "default".into();
                }
                if !tools.is_empty() {
                    b["tools"] = tools.into();
                }
                b
            }
            t => {
                let mut all = vec![json!({ "role": "system", "content": system })];
                all.extend(short(said));
                let mut b = json!({ "model": self.model, "stream": true, "messages": all });
                if !tools.is_empty() {
                    b["tools"] = tools
                        .iter()
                        .map(|t| json!({ "type": "function", "function": { "name": t["name"], "description": t["description"], "parameters": t["inputSchema"] } }))
                        .collect::<Vec<_>>()
                        .into();
                }
                if t == Tongue::Ollama {
                    b["options"] = json!({ "num_ctx": ROOM });
                } else {
                    b["stream_options"] = json!({ "include_usage": true });
                }
                b
            }
        }
    }
    pub fn asked(&self, text: &str) -> Value {
        json!({ "role": "user", "content": text })
    }
    /// What the tools have said, as the next messages.
    pub fn done(&self, v: &[Done]) -> Vec<Value> {
        match self.tongue() {
            Tongue::Claude => {
                let all: Vec<Value> = v
                    .iter()
                    .map(|d| {
                        let mut c = vec![];
                        if !d.text.is_empty() || d.picture.is_none() {
                            c.push(json!({ "type": "text", "text": if d.text.is_empty() { "Done." } else { &d.text } }));
                        }
                        if let Some((data, kind)) = &d.picture {
                            c.push(json!({ "type": "image", "source": { "type": "base64", "media_type": kind, "data": data } }));
                        }
                        json!({ "type": "tool_result", "tool_use_id": d.id, "content": c, "is_error": d.failed })
                    })
                    .collect();
                vec![json!({ "role": "user", "content": all })]
            }
            t => v
                .iter()
                .map(|d| {
                    let text = if d.picture.is_some() { "There is a picture, but you cannot see pictures here. Use `look` or `read`." } else { &d.text };
                    let text = if d.failed { format!("Error: {text}") } else { text.to_string() };
                    if t == Tongue::Ollama {
                        json!({ "role": "tool", "tool_name": d.name, "content": text })
                    } else {
                        json!({ "role": "tool", "tool_call_id": d.id, "content": text })
                    }
                })
                .collect(),
        }
    }
}
/// Many write the version behind the address, many leave it out.
fn base(url: &str) -> String {
    let u = url.trim().trim_end_matches('/');
    let last = u.rsplit('/').next().unwrap_or("");
    let has = last.strip_prefix('v').is_some_and(|n| n.starts_with(|c: char| c.is_ascii_digit())) || last == "openai";
    if has {
        u.into()
    } else {
        format!("{u}/v1")
    }
}
/// An address a key may be sent to: a safe line, or this computer.
pub fn sound(url: &str) -> bool {
    let u = url.trim();
    if u.is_empty() || u.contains(|c: char| c.is_whitespace() || c.is_control() || "\"'<>\\@#?".contains(c)) {
        return false;
    }
    let host = |s: &str| s.split('/').next().unwrap_or("").to_string();
    match (u.strip_prefix("https://"), u.strip_prefix("http://")) {
        (Some(r), _) => host(r).len() > 2,
        (_, Some(r)) => {
            let h = host(r);
            let h = h.split(':').next().unwrap_or("");
            h == "127.0.0.1" || h == "localhost"
        }
        _ => false,
    }
}
/// A small model forgets the beginning when too much comes after it, so what tools said long ago is left out for it.
fn short(said: &[Value]) -> Vec<Value> {
    let is = |v: &Value| v["role"] == "tool";
    let old = said.iter().filter(|v| is(v)).count().saturating_sub(FRESH);
    let mut n = 0;
    said.iter()
        .map(|v| {
            let mut v = v.clone();
            if is(&v) {
                n += 1;
                if n <= old && v["content"].as_str().is_some_and(|s| s.len() > 200) {
                    v["content"] = "(left out, as it is old. Look again if you need it)".into();
                }
            }
            v
        })
        .collect()
}

/// What a tool has said.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Done {
    pub id: String,
    pub name: String,
    pub text: String,
    pub picture: Option<(String, String)>,
    pub failed: bool,
}
/// A tool the model wants to use.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Call {
    pub id: String,
    pub name: String,
    pub args: Map<String, Value>,
    /// What came for `args` could not be read.
    pub broken: bool,
}
/// Something that has just arrived.
#[derive(Clone, Debug, PartialEq)]
pub enum Bit {
    Text(String),
    /// What it is about to do. A new one begins with `true`.
    Note(bool, String),
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Stop {
    #[default]
    /// It never came to an end.
    Cut,
    End,
    Tools,
    /// It is not done, but may not write more at once.
    Long,
    Refused,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Reply {
    /// To be sent back with the next question, exactly so.
    pub message: Value,
    pub text: String,
    pub calls: Vec<Call>,
    pub stop: Stop,
    /// How much was read and written, in tokens.
    pub used: (u64, u64),
    pub wrong: Option<String>,
}
/// Reads an answer line by line as it arrives.
pub struct Reader {
    tongue: Tongue,
    blocks: Vec<Value>,
    /// The arguments of the tools, in pieces.
    parts: Vec<String>,
    text: String,
    calls: Vec<(String, String, String)>,
    done: Vec<Call>,
    r: Reply,
}
impl Reader {
    pub fn new(tongue: Tongue) -> Reader {
        Reader { tongue, blocks: vec![], parts: vec![], text: String::new(), calls: vec![], done: vec![], r: Reply::default() }
    }
    pub fn line(&mut self, l: &str) -> Option<Bit> {
        let l = l.trim();
        let l = if self.tongue == Tongue::Ollama { l } else { l.strip_prefix("data:")?.trim() };
        self.event(&serde_json::from_str(l).ok()?)
    }
    /// One thing the server says.
    pub fn event(&mut self, v: &Value) -> Option<Bit> {
        let e = &v["error"];
        if !e.is_null() {
            let t = e["message"].as_str().or(e.as_str()).unwrap_or("error");
            self.r.wrong = Some(crate::hands::trim(t, 300));
            return None;
        }
        match self.tongue {
            Tongue::Claude => self.claude(v),
            Tongue::Open => self.open(v),
            Tongue::Ollama => self.ollama(v),
        }
    }
    fn claude(&mut self, v: &Value) -> Option<Bit> {
        let i = v["index"].as_u64().unwrap_or(0) as usize;
        match v["type"].as_str()? {
            "message_start" => {
                let u = &v["message"]["usage"];
                self.r.used.0 = ["input_tokens", "cache_read_input_tokens", "cache_creation_input_tokens"].iter().filter_map(|k| u[k].as_u64()).sum();
                None
            }
            "content_block_start" => {
                if self.blocks.len() <= i && i < 4096 {
                    self.blocks.resize(i + 1, Value::Null);
                    self.parts.resize(i + 1, String::new());
                }
                *self.blocks.get_mut(i)? = v["content_block"].clone();
                let t = v["content_block"]["text"].as_str().filter(|t| !t.is_empty())?;
                Some(Bit::Text(t.into()))
            }
            "content_block_delta" => {
                let d = &v["delta"];
                let b = self.blocks.get_mut(i)?;
                let add = |b: &mut Value, k: &str, s: &str| {
                    let was = b[k].as_str().unwrap_or("");
                    let first = was.is_empty();
                    b[k] = format!("{was}{s}").into();
                    first
                };
                match d["type"].as_str()? {
                    "text_delta" => {
                        let t = d["text"].as_str()?;
                        // Two texts in one answer are two paragraphs.
                        let gap = b["text"].as_str().is_none_or(str::is_empty) && i > 0;
                        add(b, "text", t);
                        let gap = gap && self.blocks[..i].iter().any(|b| b["type"] == "text");
                        Some(Bit::Text(if gap { format!("\n\n{t}") } else { t.into() }))
                    }
                    "thinking_delta" => {
                        let t = d["thinking"].as_str().filter(|t| !t.is_empty())?;
                        let first = add(b, "thinking", t);
                        Some(Bit::Note(first, t.into()))
                    }
                    "signature_delta" => {
                        b["signature"] = d["signature"].clone();
                        None
                    }
                    "input_json_delta" => {
                        *self.parts.get_mut(i)? += d["partial_json"].as_str()?;
                        None
                    }
                    "citations_delta" => {
                        match b["citations"].as_array_mut() {
                            Some(c) => c.push(d["citation"].clone()),
                            None => b["citations"] = json!([d["citation"]]),
                        }
                        None
                    }
                    _ => None,
                }
            }
            "message_delta" => {
                self.r.used.1 = v["usage"]["output_tokens"].as_u64().unwrap_or(self.r.used.1);
                self.r.stop = match v["delta"]["stop_reason"].as_str().unwrap_or("") {
                    "end_turn" | "stop_sequence" => Stop::End,
                    "tool_use" => Stop::Tools,
                    "max_tokens" | "pause_turn" | "model_context_window_exceeded" => Stop::Long,
                    "refusal" => Stop::Refused,
                    _ => self.r.stop,
                };
                None
            }
            _ => None,
        }
    }
    fn open(&mut self, v: &Value) -> Option<Bit> {
        if let Some(n) = v["usage"]["prompt_tokens"].as_u64() {
            self.r.used = (n, v["usage"]["completion_tokens"].as_u64().unwrap_or(0));
        }
        let c = &v["choices"][0];
        for t in c["delta"]["tool_calls"].as_array().into_iter().flatten() {
            let i = t["index"].as_u64().map_or(self.calls.len(), |i| i as usize).min(63);
            if self.calls.len() <= i {
                self.calls.resize(i + 1, Default::default());
            }
            let k = &mut self.calls[i];
            if let Some(s) = t["id"].as_str().filter(|s| !s.is_empty()) {
                k.0 = s.into();
            }
            k.1 += t["function"]["name"].as_str().unwrap_or("");
            k.2 += t["function"]["arguments"].as_str().unwrap_or("");
        }
        match c["finish_reason"].as_str() {
            Some("length") => self.r.stop = Stop::Long,
            Some("content_filter") => self.r.stop = Stop::Refused,
            Some(_) => self.r.stop = Stop::End,
            None => {}
        }
        self.say(c["delta"]["content"].as_str()?)
    }
    fn ollama(&mut self, v: &Value) -> Option<Bit> {
        for t in v["message"]["tool_calls"].as_array().into_iter().flatten() {
            let id = format!("call_{}", self.done.len());
            let args = t["function"]["arguments"].as_object().cloned();
            self.done.push(Call { id, name: t["function"]["name"].as_str().unwrap_or("").into(), broken: args.is_none(), args: args.unwrap_or_default() });
        }
        if v["done"] == true {
            self.r.used = (v["prompt_eval_count"].as_u64().unwrap_or(0), v["eval_count"].as_u64().unwrap_or(0));
            self.r.stop = if v["done_reason"] == "length" { Stop::Long } else { Stop::End };
        }
        self.say(v["message"]["content"].as_str()?)
    }
    fn say(&mut self, t: &str) -> Option<Bit> {
        if t.is_empty() {
            return None;
        }
        self.text += t;
        Some(Bit::Text(t.into()))
    }
    pub fn end(mut self) -> Reply {
        let args = |s: &str| if s.trim().is_empty() { Some(Map::new()) } else { serde_json::from_str::<Map<String, Value>>(s).ok() };
        match self.tongue {
            Tongue::Claude => {
                for (b, p) in self.blocks.iter_mut().zip(&self.parts) {
                    if b["type"] == "tool_use" {
                        let a = args(p);
                        self.r.calls.push(Call { id: b["id"].as_str().unwrap_or("").into(), name: b["name"].as_str().unwrap_or("").into(), broken: a.is_none(), args: a.clone().unwrap_or_default() });
                        b["input"] = Value::Object(a.unwrap_or_default());
                    }
                }
                let texts: Vec<&str> = self.blocks.iter().filter(|b| b["type"] == "text").filter_map(|b| b["text"].as_str()).filter(|t| !t.is_empty()).collect();
                self.r.text = texts.join("\n\n");
                self.r.message = json!({ "role": "assistant", "content": self.blocks });
            }
            t => {
                self.r.text = self.text;
                self.r.calls = self.done;
                for (i, (id, name, a)) in self.calls.into_iter().enumerate().filter(|c| !c.1 .1.is_empty()) {
                    let v = args(&a);
                    self.r.calls.push(Call { id: if id.is_empty() { format!("call_{i}") } else { id }, name, broken: v.is_none(), args: v.unwrap_or_default() });
                }
                let mut m = json!({ "role": "assistant", "content": self.r.text });
                if !self.r.calls.is_empty() {
                    m["tool_calls"] = self
                        .r
                        .calls
                        .iter()
                        .map(|c| {
                            if t == Tongue::Ollama {
                                json!({ "function": { "name": c.name, "arguments": c.args } })
                            } else {
                                json!({ "id": c.id, "type": "function", "function": { "name": c.name, "arguments": Value::Object(c.args.clone()).to_string() } })
                            }
                        })
                        .collect::<Vec<_>>()
                        .into();
                    if self.r.stop != Stop::Cut {
                        self.r.stop = Stop::Tools;
                    }
                }
                self.r.message = m;
            }
        }
        self.r
    }
}

// What it may do.

/// One thing it wants to do: with which tool, to what, and why, in its own words.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Step {
    pub tool: String,
    pub on: String,
    pub say: String,
}
/// What the user has said yes to. Whatever is not in it is asked for again.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Plan(pub Vec<Step>);
/// The tools that change something. The others only read, and which programs may be read is asked elsewhere.
pub const HANDS: [&str; 6] = ["act", "open", "place", "files", "computer", "room"];
/// Throwing files away is a thing of its own in a plan, so that nobody agrees to it by saying yes to tidying up.
pub const BIN: &str = "bin";

pub fn plan_tool() -> Value {
    let tools = [&HANDS[..], &[BIN]].concat();
    json!({
        "name": "plan",
        "description": "Before you change anything on this computer, say here what you are going to do. The user sees it and says yes or no, and you may do what is in it and nothing else. Put everything the task needs into one plan. Only looking and answering needs no plan. If you need something that is not in it, make another plan with just that.",
        "inputSchema": { "type": "object", "additionalProperties": false, "required": ["steps"], "properties": {
            "steps": { "type": "array", "minItems": 1, "maxItems": 12, "items": { "type": "object", "additionalProperties": false, "required": ["tool", "on", "say"], "properties": {
                "tool": { "type": "string", "enum": tools },
                "on": { "type": "string", "description": "act and place: the program, by the name `windows` gives it. open: exactly what you will open. files: the whole path of the folder everything stays in. bin: the whole path of a file or folder that goes to the recycle bin; files alone does not allow that. computer: exactly the wish. room: what for, in a few words." },
                "say": { "type": "string", "description": "What you will do there, in one short sentence in the language of the user." }
            } } }
        } }
    })
}
fn plain(s: &str) -> String {
    let l = s.trim().trim_matches('"').to_lowercase();
    l.strip_suffix(".exe").unwrap_or(&l).trim().into()
}
impl Plan {
    pub fn read(a: &Map<String, Value>) -> Result<Plan, String> {
        let v = match a.get("steps") {
            Some(Value::String(s)) => serde_json::from_str(s).unwrap_or(Value::Null),
            Some(v) => v.clone(),
            None => Value::Null,
        };
        let v: Vec<Step> = serde_json::from_value(v).map_err(|_| "`steps` has to be a list of { tool, on, say }")?;
        let v: Vec<Step> = v.into_iter().map(|s| Step { tool: s.tool.trim().to_lowercase(), on: crate::hands::trim(s.on.trim(), 260), say: crate::hands::trim(s.say.trim(), 160) }).collect();
        if v.is_empty() || v.len() > 12 {
            return Err("between 1 and 12 steps, please".into());
        }
        if let Some(s) = v.iter().find(|s| s.tool != BIN && !HANDS.contains(&s.tool.as_str())) {
            return Err(format!("\"{}\" needs no plan, or there is no such tool. Plan only: {}", s.tool, HANDS.join(", ")));
        }
        if let Some(s) = v.iter().find(|s| s.on.is_empty() || ["files", BIN].contains(&s.tool.as_str()) && !folder(&s.on)) {
            return Err(format!("say on what for \"{}\"; for files the whole path of a folder, such as C:\\Users\\me\\Documents\\Letters", s.tool));
        }
        Ok(Plan(v))
    }
    /// `names`: by any of which the thing is known; for files all paths there are.
    pub fn covers(&self, tool: &str, names: &[&str]) -> bool {
        let of = || self.0.iter().filter(|s| s.tool == tool);
        match tool {
            "room" => of().next().is_some(),
            "files" | BIN => {
                let inside = |p: &str| {
                    let p = slashes(p);
                    of().any(|s| p == slashes(&s.on) || p.starts_with(&format!("{}\\", slashes(&s.on))))
                };
                !names.is_empty() && names.iter().all(|n| !n.contains("..") && inside(n))
            }
            // What has been opened may be put somewhere, and what is worked in as well.
            "place" => self.0.iter().filter(|s| ["place", "act", "open"].contains(&s.tool.as_str())).any(|s| same(&s.on, names)),
            _ => of().any(|s| same(&s.on, names)),
        }
    }
    /// Both together.
    pub fn and(&mut self, more: Plan) {
        for s in more.0 {
            if !self.0.contains(&s) {
                self.0.push(s);
            }
        }
    }
}
fn same(on: &str, names: &[&str]) -> bool {
    let on = plain(on);
    !on.is_empty() && names.iter().any(|n| plain(n) == on)
}
fn slashes(p: &str) -> String {
    p.trim().replace('/', "\\").trim_end_matches('\\').to_lowercase()
}
/// A whole path, and no drive alone.
fn folder(p: &str) -> bool {
    let p = slashes(p);
    let b = p.as_bytes();
    b.len() > 3 && b[0].is_ascii_alphabetic() && &p[1..3] == ":\\" && !p.contains("..")
}

/// What the model is told before anything else.
pub fn told(tools: bool, room: bool, language: &str, day: &str) -> String {
    let mut s = format!(
        "You are the assistant of Rancor, the desktop of this Windows computer. Answer in the language of the user; the computer is set to {language}. Today is {day}.
Be brief and plain: a few sentences, no headings unless the answer is long, no flattery. Say it when you do not know something."
    );
    if tools {
        s += "

You can use this computer with your tools.
- Before you change anything, call `plan` once with everything you are going to do. The user sees it and says yes or no. Then do it without asking again in words.
- For things such as volume, brightness, timers, quiet, dark look and profiles use `computer`, not the settings window.
- When it is done, say in one sentence what has changed. If something did not work, say so.

";
        s += crate::mcp::TOLD;
        if room {
            s += crate::mcp::TOLD_ROOM;
        }
    } else {
        s += " You cannot see or use this computer. If the user asks for that, tell them that it can be switched on in this window under More.";
    }
    s
}

/// What stands in the window, in order.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "is", content = "of", rename_all = "kebab-case")]
pub enum Shown {
    You(String),
    Answer(String),
    /// What it said between two steps.
    Note(String),
    /// A tool it used: which, on what, and whether that worked.
    Step(String, String, bool),
    /// What it asked for, and the answer, once there is one.
    Plan(Plan, Option<bool>),
    Wrong(String),
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Talk {
    /// When it began.
    pub id: i64,
    pub mind: Mind,
    /// What the model was told at the beginning, and whether it has tools. That has to stay the same as well.
    pub told: String,
    pub tools: bool,
    pub shown: Vec<Shown>,
    /// What the model has to be sent each time. It must stay as it is, or the model takes its own thoughts for somebody else's.
    pub said: Vec<Value>,
    pub used: (u64, u64),
}
impl Talk {
    pub fn title(&self) -> String {
        let t = self.shown.iter().find_map(|s| if let Shown::You(t) = s { Some(t.as_str()) } else { None }).unwrap_or("");
        crate::hands::trim(t.lines().next().unwrap_or(""), 60)
    }
    /// Every tool that was asked for has to be answered, or nothing can be said any more. For those that were cut short.
    pub fn mend(&mut self) {
        let Some(last) = self.said.last() else { return };
        if last["role"] != "assistant" {
            return;
        }
        let ids: Vec<(String, String)> = match self.mind.tongue() {
            Tongue::Claude => last["content"].as_array().into_iter().flatten().filter(|b| b["type"] == "tool_use").map(|b| (b["id"].as_str().unwrap_or("").to_string(), String::new())).collect(),
            _ => last["tool_calls"].as_array().into_iter().flatten().map(|c| (c["id"].as_str().unwrap_or("").to_string(), c["function"]["name"].as_str().unwrap_or("").to_string())).collect(),
        };
        if !ids.is_empty() {
            let v: Vec<Done> = ids.into_iter().map(|(id, name)| Done { id, name, text: "The user stopped this before it was done.".into(), picture: None, failed: true }).collect();
            self.said.extend(self.mind.done(&v));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn read(t: Tongue, lines: &[&str]) -> (Vec<Bit>, Reply) {
        let mut r = Reader::new(t);
        let v = lines.iter().filter_map(|l| r.line(l)).collect();
        (v, r.end())
    }
    fn args(v: Value) -> Map<String, Value> {
        v.as_object().unwrap().clone()
    }
    #[test]
    fn claude_is_heard_as_it_speaks() {
        let (bits, r) = read(
            Tongue::Claude,
            &[
                "event: message_start",
                r#"data: {"type":"message_start","message":{"usage":{"input_tokens":10,"cache_read_input_tokens":90}}}"#,
                r#"data: {"type":"content_block_start","index":0,"content_block":{"type":"thinking","thinking":"","signature":""}}"#,
                r#"data: {"type":"content_block_delta","index":0,"delta":{"type":"thinking_delta","thinking":"I open "}}"#,
                r#"data: {"type":"content_block_delta","index":0,"delta":{"type":"thinking_delta","thinking":"it."}}"#,
                r#"data: {"type":"content_block_delta","index":0,"delta":{"type":"signature_delta","signature":"abc"}}"#,
                r#"data: {"type":"content_block_stop","index":0}"#,
                r#"data: {"type":"ping"}"#,
                r#"data: {"type":"content_block_start","index":1,"content_block":{"type":"text","text":""}}"#,
                r#"data: {"type":"content_block_delta","index":1,"delta":{"type":"text_delta","text":"Żółw"}}"#,
                r#"data: {"type":"content_block_start","index":2,"content_block":{"type":"tool_use","id":"t1","name":"open","input":{}}}"#,
                r#"data: {"type":"content_block_delta","index":2,"delta":{"type":"input_json_delta","partial_json":"{\"what\":"}}"#,
                r#"data: {"type":"content_block_delta","index":2,"delta":{"type":"input_json_delta","partial_json":"\"notepad\"}"}}"#,
                r#"data: {"type":"message_delta","delta":{"stop_reason":"tool_use"},"usage":{"output_tokens":7}}"#,
                r#"data: {"type":"message_stop"}"#,
            ],
        );
        assert_eq!(bits, [Bit::Note(true, "I open ".into()), Bit::Note(false, "it.".into()), Bit::Text("Żółw".into())]);
        assert_eq!((r.stop, r.used, r.text.as_str()), (Stop::Tools, (100, 7), "Żółw"));
        assert_eq!(r.calls, [Call { id: "t1".into(), name: "open".into(), args: args(json!({ "what": "notepad" })), broken: false }]);
        // What goes back is what came.
        assert_eq!(r.message["content"][0], json!({ "type": "thinking", "thinking": "I open it.", "signature": "abc" }));
        assert_eq!(r.message["content"][2]["input"]["what"], "notepad");
    }
    #[test]
    fn an_answer_that_breaks_off_is_no_answer() {
        let (_, r) = read(
            Tongue::Claude,
            &[
                r#"data: {"type":"content_block_start","index":0,"content_block":{"type":"tool_use","id":"t","name":"act","input":{}}}"#,
                r#"data: {"type":"content_block_delta","index":0,"delta":{"type":"input_json_delta","partial_json":"{\"wind"}}"#,
            ],
        );
        assert!(r.stop == Stop::Cut && r.calls[0].broken);
        let (_, r) = read(Tongue::Claude, &[r#"data: {"type":"error","error":{"type":"overloaded_error","message":"Overloaded"}}"#]);
        assert_eq!(r.wrong.as_deref(), Some("Overloaded"));
        let (_, r) = read(Tongue::Ollama, &[r#"{"error":"model not found"}"#]);
        assert_eq!(r.wrong.as_deref(), Some("model not found"));
        let (_, r) = read(Tongue::Claude, &[r#"data: {"type":"message_delta","delta":{"stop_reason":"refusal"},"usage":{}}"#]);
        assert_eq!(r.stop, Stop::Refused);
    }
    #[test]
    fn others_are_heard_as_well() {
        let (bits, r) = read(
            Tongue::Open,
            &[
                r#"data: {"choices":[{"delta":{"role":"assistant","content":"Hi"}}]}"#,
                r#"data: {"choices":[{"delta":{"tool_calls":[{"index":0,"id":"a","function":{"name":"look","arguments":""}}]}}]}"#,
                r#"data: {"choices":[{"delta":{"tool_calls":[{"index":0,"function":{"arguments":"{\"window\":\"w1\"}"}}]}}]}"#,
                r#"data: {"choices":[{"delta":{},"finish_reason":"tool_calls"}]}"#,
                r#"data: {"choices":[],"usage":{"prompt_tokens":5,"completion_tokens":6}}"#,
                "data: [DONE]",
            ],
        );
        assert_eq!((bits.len(), r.stop, r.used), (1, Stop::Tools, (5, 6)));
        assert_eq!((r.calls[0].name.as_str(), r.calls[0].args["window"].as_str()), ("look", Some("w1")));
        assert_eq!(r.message["tool_calls"][0]["function"]["arguments"], r#"{"window":"w1"}"#);
        let (_, r) = read(
            Tongue::Ollama,
            &[
                r#"{"message":{"role":"assistant","content":"a"},"done":false}"#,
                r#"{"message":{"role":"assistant","content":"b","tool_calls":[{"function":{"name":"windows","arguments":{}}}]},"done":false}"#,
                r#"{"message":{"role":"assistant","content":""},"done":true,"done_reason":"stop","prompt_eval_count":3,"eval_count":4}"#,
            ],
        );
        assert_eq!((r.text.as_str(), r.stop, r.used, r.calls.len()), ("ab", Stop::Tools, (3, 4), 1));
    }
    #[test]
    fn each_is_asked_in_its_own_way() {
        let tools = [plan_tool()];
        let c = Mind { brain: Brain::Claude, model: CLAUDE[0].0.into(), ..Default::default() };
        let b = c.body("s", &tools, &[c.asked("hi")]);
        assert_eq!((b["tools"][0]["input_schema"]["type"].as_str(), b["thinking"]["display"].as_str(), b["fallbacks"].as_str()), (Some("object"), Some("updates"), Some("default")));
        assert!(b["tools"][0].get("inputSchema").is_none() && b.get("temperature").is_none());
        let h = Mind { model: "claude-haiku-5-5".into(), ..c.clone() };
        assert!(h.body("s", &[], &[]).get("fallbacks").is_none() && h.headers("k").len() == 2);
        let o = Mind { brain: Brain::Here, model: "m".into(), url: OLLAMA.into(), ..Default::default() };
        assert_eq!((o.tongue(), o.place()), (Tongue::Ollama, "http://127.0.0.1:11434/api/chat".into()));
        assert_eq!(o.body("s", &tools, &[])["messages"][0]["role"], "system");
        let s = |u: &str| Mind { brain: Brain::Server, model: "m".into(), url: u.into(), ..Default::default() }.place();
        assert_eq!(s("https://a.b"), "https://a.b/v1/chat/completions");
        assert_eq!(s("https://a.b/api/v1/"), "https://a.b/api/v1/chat/completions");
        assert_eq!(s("https://a.b/v1beta/openai"), "https://a.b/v1beta/openai/chat/completions");
        assert!(!Mind::default().on() && c.on() && !Mind { model: String::new(), ..o }.on());
    }
    #[test]
    fn a_key_only_goes_over_a_safe_line() {
        assert!(sound("https://openrouter.ai/api/v1") && sound("http://localhost:1234") && sound("http://127.0.0.1:8080/v1"));
        for u in ["", "http://192.168.1.2:11434", "http://example.com", "http://127.0.0.1.evil.com", "ftp://x.y", "https://a b.c", "https://user@evil.com", "http://localhost@evil.com"] {
            assert!(!sound(u), "{u}");
        }
    }
    #[test]
    fn only_what_was_agreed_to() {
        let p = Plan::read(&args(json!({ "steps": [
            { "tool": "act", "on": "Notepad", "say": "Write the list" },
            { "tool": "files", "on": "C:\\Users\\me\\Documents\\Letters\\", "say": "Sort them" },
            { "tool": "computer", "on": "volume 30", "say": "Quieter" },
            { "tool": "open", "on": "https://a.b/c", "say": "Open it" },
        ] })))
        .unwrap();
        assert!(p.covers("act", &["notepad.exe"]) && p.covers("place", &["Notepad"]));
        assert!(!p.covers("act", &["chrome"]) && !p.covers("act", &["notepad2"]) && !p.covers("act", &[]));
        assert!(p.covers("files", &[r"C:\Users\me\Documents\Letters\a.txt", r"c:/users/me/documents/letters/2024"]));
        assert!(!p.covers("files", &[r"C:\Users\me\Documents\Letters\a.txt", r"C:\Users\me\Documents\b.txt"]), "all of them");
        assert!(!p.covers("files", &[r"C:\Users\me\Documents\Letters2\a"]) && !p.covers("files", &[r"C:\Users\me\Documents\Letters\..\x"]) && !p.covers("files", &[]));
        assert!(p.covers("computer", &["Volume 30"]) && !p.covers("computer", &["volume 100"]));
        assert!(p.covers("open", &["https://a.b/c"]) && !p.covers("open", &["https://a.b/c?send=all"]) && !p.covers("room", &[]));
        for bad in [
            json!({}),
            json!({ "steps": [] }),
            json!({ "steps": [{ "tool": "look", "on": "x", "say": "" }] }),
            json!({ "steps": [{ "tool": "files", "on": "C:\\", "say": "" }] }),
            json!({ "steps": [{ "tool": "files", "on": "Documents", "say": "" }] }),
            json!({ "steps": [{ "tool": "act", "on": "", "say": "" }] }),
        ] {
            assert!(Plan::read(&args(bad.clone())).is_err(), "{bad}");
        }
        assert!(Plan::read(&args(json!({ "steps": "[{\"tool\":\"room\",\"on\":\"test\",\"say\":\"t\"}]" }))).unwrap().covers("room", &[]), "some send lists as text");
    }
    #[test]
    fn small_models_get_less_to_remember() {
        let long = "x".repeat(500);
        let v: Vec<Value> = (0..6).map(|i| json!({ "role": "tool", "tool_call_id": i, "content": long })).collect();
        let s = short(&v);
        assert!(s[..2].iter().all(|v| v["content"].as_str().unwrap().len() < 100) && s[2..].iter().all(|v| v["content"] == long.as_str()));
    }
    #[test]
    fn nothing_that_was_asked_for_stays_open() {
        for (brain, url) in [(Brain::Claude, ""), (Brain::Here, OLLAMA), (Brain::Server, "https://a.b")] {
            let mind = Mind { brain, model: "m".into(), url: url.into(), ..Default::default() };
            let mut r = Reader::new(mind.tongue());
            match mind.tongue() {
                Tongue::Claude => drop(r.event(&json!({ "type": "content_block_start", "index": 0, "content_block": { "type": "tool_use", "id": "t", "name": "act", "input": {} } }))),
                Tongue::Open => drop(r.event(&json!({ "choices": [{ "delta": { "tool_calls": [{ "index": 0, "id": "t", "function": { "name": "act", "arguments": "{}" } }] } }] }))),
                Tongue::Ollama => drop(r.event(&json!({ "message": { "tool_calls": [{ "function": { "name": "act", "arguments": {} } }] } }))),
            }
            let mut t = Talk { mind, said: vec![r.end().message], ..Default::default() };
            t.mend();
            assert_eq!(t.said.len(), 2, "{brain:?}");
            t.mend();
            assert_eq!(t.said.len(), 2, "only once");
        }
        let mut t = Talk { shown: vec![Shown::You("Hello\nthere".into())], ..Default::default() };
        t.mend();
        assert_eq!((t.title().as_str(), t.said.len()), ("Hello", 0));
        let s = serde_json::to_string(&t).unwrap();
        assert_eq!(serde_json::from_str::<Talk>(&s).unwrap(), t);
    }
}
