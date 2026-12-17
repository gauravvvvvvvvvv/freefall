//! The command lines the brain sends in `computer.commands`, the same grammar
//! as the Python and Swift parsers:
//!
//! ```text
//! move X Y            click X Y [left|right|middle] [xN]    double X Y
//! drag X1 Y1 X2 Y2    scroll X Y DX DY                       type "text"
//! press KEY[+KEY]     hold KEY | release KEY                 wait MS
//! press #N            type #N "text"                         focus #N
//! open "App or folder"
//! inspect/say/done/note/task/point ...   (no input: acknowledged as noop)
//! point X Y ["label"] | point #N ["label"]     (Guide: show, never act)
//! circle X Y R ["label"] | circle #N           arrow X1 Y1 X2 Y2 ["label"]
//! highlight X Y W H ["label"] | highlight #N   ellipse X Y W H | ellipse #N
//! line X1 Y1 X2 Y2   label X Y "text" | label #N "text"
//! step K X Y ["label"] | step K #N ["label"]   erase @id | erase X Y W H
//! clear
//! draw options: @id, keep, color=NAME|#RRGGBB[AA] (a bare colour name works)
//! ```
//!
//! The brain strips bullets, backticks and `click(...)` brackets, then sends
//! most lines as the model wrote them: `hotkey ctrl+t`, `click 10, 20` and
//! `type hello` arrive like that and must mean here what the brain checked.
//! Element lines always arrive in the form above.
//!
//! Draw lines (above) parse into [`DrawLine`]. A client whose overlay
//! renderer started advertises the `draw` capability and acknowledges them
//! as rendered (`via: overlay`); without a renderer the session stores them
//! and acknowledges stored-not-rendered, never as shown. The remaining
//! x-draw shapes (stroke/card/text/pen/marker/answer) are not parsed yet:
//! they are refused as bad commands and the brain replans.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Button {
    Left,
    Right,
    Middle,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Line {
    Move {
        x: i64,
        y: i64,
    },
    Click {
        x: i64,
        y: i64,
        button: Button,
        count: u32,
    },
    Double {
        x: i64,
        y: i64,
    },
    Drag {
        x1: i64,
        y1: i64,
        x2: i64,
        y2: i64,
    },
    Scroll {
        x: i64,
        y: i64,
        dx: i64,
        dy: i64,
    },
    Type {
        text: String,
    },
    Press {
        keys: Vec<String>,
    },
    Hold {
        key: String,
    },
    Release {
        key: String,
    },
    Wait {
        ms: u64,
    },
    PressElement {
        n: u32,
    },
    TypeElement {
        n: u32,
        text: String,
    },
    FocusElement {
        n: u32,
    },
    /// Open or bring forward an app, or open a folder, by name. Posts no input
    /// events, but it acts.
    Open {
        target: String,
    },
    /// say, done, note, task, inspect, point "text": nothing is posted.
    NoInput {
        verb: String,
    },
    /// Guide drawing: never posts input. Rendered by the client's overlay
    /// when it has one; otherwise stored and acknowledged as not shown.
    Draw(DrawLine),
}

/// Where a drawing sits: frame pixels, or an accessibility element.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DrawTarget {
    Point { x: i64, y: i64 },
    Element { n: u32 },
}

#[derive(Debug, Clone, PartialEq)]
pub enum DrawShape {
    Point {
        target: DrawTarget,
        label: Option<String>,
    },
    Circle {
        target: DrawTarget,
        /// Radius in frame pixels; None for the `#N` form (element frame).
        r: Option<i64>,
        label: Option<String>,
    },
    Arrow {
        x1: i64,
        y1: i64,
        x2: i64,
        y2: i64,
        label: Option<String>,
    },
    Highlight {
        target: DrawTarget,
        /// Width/height in frame pixels; None for the `#N` form.
        size: Option<(i64, i64)>,
        label: Option<String>,
    },
    Ellipse {
        target: DrawTarget,
        size: Option<(i64, i64)>,
        label: Option<String>,
    },
    /// `arrow #N`: the renderer starts the arrow outside the element.
    ArrowTo {
        target: DrawTarget,
        label: Option<String>,
    },
    /// A plain segment: an arrow without the head.
    Segment {
        x1: i64,
        y1: i64,
        x2: i64,
        y2: i64,
    },
    Label {
        target: DrawTarget,
        text: String,
    },
    Step {
        k: u32,
        target: DrawTarget,
        label: Option<String>,
    },
    /// `erase @id` (id on the line) or `erase X Y W H` (rect in frame px).
    Erase {
        rect: Option<(i64, i64, i64, i64)>,
    },
    Clear,
}

#[derive(Debug, Clone, PartialEq)]
pub struct DrawLine {
    pub shape: DrawShape,
    /// `@id`: a later line with the same id replaces this drawing.
    pub id: Option<String>,
    pub keep: bool,
    pub color: Option<String>,
    /// `width=1..24` points for outlines and lines; None: the default.
    pub width: Option<u32>,
}

impl DrawShape {
    /// The place the shape names, when it names one (not arrow/segment
    /// coordinates, erase or clear).
    pub fn target(&self) -> Option<DrawTarget> {
        match self {
            DrawShape::Point { target, .. }
            | DrawShape::Circle { target, .. }
            | DrawShape::Highlight { target, .. }
            | DrawShape::Ellipse { target, .. }
            | DrawShape::ArrowTo { target, .. }
            | DrawShape::Label { target, .. }
            | DrawShape::Step { target, .. } => Some(*target),
            _ => None,
        }
    }
}

pub const MAX_DRAW_LABEL_CHARS: usize = 120;
const DRAW_COLORS: [&str; 16] = [
    "red", "orange", "yellow", "green", "mint", "teal", "cyan", "blue",
    "indigo", "purple", "pink", "brown", "gray", "white", "black", "grey",
];

pub const MAX_TYPE_CHARS: usize = 2_000;
pub const MAX_WAIT_MS: u64 = 10_000;
pub const MAX_OPEN_CHARS: usize = 200;

impl Line {
    pub fn is_element(&self) -> bool {
        matches!(
            self,
            Line::PressElement { .. } | Line::TypeElement { .. } | Line::FocusElement { .. }
        )
    }
    /// The frame-pixel point a pointer line acts on (first point for drag).
    pub fn point(&self) -> Option<(i64, i64)> {
        match *self {
            Line::Move { x, y } | Line::Click { x, y, .. } | Line::Double { x, y } | Line::Scroll { x, y, .. } => {
                Some((x, y))
            }
            Line::Drag { x1, y1, .. } => Some((x1, y1)),
            _ => None,
        }
    }
    pub fn posts_input(&self) -> bool {
        !matches!(self, Line::NoInput { .. } | Line::Wait { .. } | Line::Draw(_))
    }
}

/// Arguments, separated by spaces or commas.
fn tokens(rest: &str) -> impl Iterator<Item = &str> {
    rest.split(|c: char| c.is_whitespace() || c == ',')
        .filter(|t| !t.is_empty())
}

/// A whole or decimal number in the i32 range, rounded half to even like the
/// Python and Swift parsers. No exponents.
fn int(tok: Option<&str>) -> Result<i64, String> {
    let t = tok.ok_or("missing number")?;
    let unsigned = t.strip_prefix('-').unwrap_or(t);
    let (whole, part) = unsigned.split_once('.').unwrap_or((unsigned, "0"));
    if [whole, part]
        .iter()
        .any(|s| s.is_empty() || !s.bytes().all(|b| b.is_ascii_digit()))
    {
        return Err("not a number".into());
    }
    let v = t.parse::<f64>().map_err(|_| "not a number")?;
    if !(i32::MIN as f64..=i32::MAX as f64).contains(&v) {
        return Err("number out of range".into());
    }
    Ok(v.round_ties_even() as i64)
}

/// `#N` and what follows it.
fn element_id(rest: &str) -> Result<(u32, &str), String> {
    let digits = rest.strip_prefix('#').ok_or("missing #N")?;
    let end = digits.find(|c: char| !c.is_ascii_digit()).unwrap_or(digits.len());
    let (n, tail) = digits.split_at(end);
    match n.parse::<u32>() {
        Ok(n) if (1..=100_000).contains(&n) && !tail.starts_with(is_word) => Ok((n, tail.trim())),
        _ => Err("bad element id".into()),
    }
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

fn is_quoted(s: &str) -> bool {
    s.len() >= 2 && s.starts_with(['"', '\'']) && s.chars().next() == s.chars().last()
}

/// The text of a line: quoted (`"` or `'`, with `\\ \" \' \n \t` escapes) or as
/// written. An unknown escape stays as it is, so the client types exactly the
/// text the brain checked.
fn unquote(s: &str) -> Result<String, String> {
    let s = s.trim();
    let Some(quote) = s.chars().next().filter(|c| matches!(c, '"' | '\'')) else {
        return Ok(s.into());
    };
    let mut escaped = false;
    let closed = s[1..].chars().any(|c| {
        let end = !escaped && c == quote;
        escaped = !escaped && c == '\\';
        end
    });
    if !closed {
        return Err("unterminated string".into());
    }
    if !is_quoted(s) {
        return Ok(s.into());
    }
    let mut out = String::new();
    let mut chars = s[1..s.len() - 1].chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some(c @ ('"' | '\'' | '\\')) => out.push(c),
            Some(c) => out.extend(['\\', c]),
            None => out.push('\\'),
        }
    }
    Ok(out)
}

fn typed(text: String) -> Result<String, String> {
    match text.chars().count() {
        0 => Err("type needs text".into()),
        n if n > MAX_TYPE_CHARS => Err("text too long".into()),
        _ => Ok(text),
    }
}

/// `cmd+shift+t`, `ctrl + t`, `cmd++` (cmd and "+").
fn combo(rest: &str) -> Result<Vec<String>, String> {
    if !rest.contains('+') {
        return Ok(vec![tokens(rest).next().ok_or("missing key")?.to_ascii_lowercase()]);
    }
    let text = rest.split_whitespace().collect::<String>().to_ascii_lowercase();
    let mut keys: Vec<String> = text.split('+').map(String::from).collect();
    if text.ends_with("++") {
        keys.truncate(keys.len() - 2);
        keys.push("+".into());
    }
    if keys.iter().any(String::is_empty) {
        return Err("empty key in combo".into());
    }
    Ok(keys)
}

/// Other names the brain accepts for a verb and sends on unchanged.
fn canonical(verb: &str) -> &str {
    match verb {
        "doubleclick" | "double_click" | "dblclick" => "double",
        "rightclick" | "right_click" => "click",
        "mouse_move" | "hover" => "move",
        "key" | "hotkey" | "keypress" => "press",
        "sleep" => "wait",
        "finish" => "done",
        "write" => "type",
        v => v,
    }
}

pub fn parse(line: &str) -> Result<Line, String> {
    let line = line.trim();
    let end = line
        .find(|c: char| !(c.is_ascii_alphabetic() || c == '_'))
        .unwrap_or(line.len());
    let (word, rest) = line.split_at(end);
    if rest.starts_with(is_word) {
        return Err(format!(
            "unknown verb {}",
            line.split_whitespace().next().unwrap_or_default()
        ));
    }
    let word = word.to_ascii_lowercase();
    let right = matches!(word.as_str(), "rightclick" | "right_click");
    let verb = canonical(&word);
    let rest = rest.trim();
    if verb == "focus" || (matches!(verb, "press" | "click" | "type") && rest.starts_with('#')) {
        return element(verb, right, rest);
    }
    if matches!(verb, "circle" | "arrow" | "highlight" | "box" | "ellipse" | "line" | "label" | "step" | "erase" | "clear")
        || (verb == "point" && !rest.starts_with(['"', '\'']))
    {
        return draw(verb, rest).map(Line::Draw);
    }
    let quoted = rest.strip_prefix(':').unwrap_or(rest); // `type: "text"` is accepted too
    let mut toks = tokens(rest);
    Ok(match verb {
        "move" => Line::Move {
            x: int(toks.next())?,
            y: int(toks.next())?,
        },
        "click" => {
            let (x, y) = (int(toks.next())?, int(toks.next())?);
            let mut button = if right { Button::Right } else { Button::Left };
            let mut count = 1;
            for t in toks {
                match t.to_ascii_lowercase().as_str() {
                    "left" => button = Button::Left,
                    "right" => button = Button::Right,
                    "middle" => button = Button::Middle,
                    "x1" => count = 1,
                    "x2" => count = 2,
                    "x3" => count = 3,
                    _ => return Err(format!("unknown click option {t}")),
                }
            }
            Line::Click { x, y, button, count }
        }
        "double" => Line::Double {
            x: int(toks.next())?,
            y: int(toks.next())?,
        },
        "drag" => Line::Drag {
            x1: int(toks.next())?,
            y1: int(toks.next())?,
            x2: int(toks.next())?,
            y2: int(toks.next())?,
        },
        "scroll" => Line::Scroll {
            x: int(toks.next())?,
            y: int(toks.next())?,
            dx: int(toks.next())?,
            dy: int(toks.next())?,
        },
        "type" => Line::Type {
            text: typed(unquote(quoted)?)?,
        },
        "press" => Line::Press { keys: combo(rest)? },
        "hold" | "release" => {
            let mut key = toks.next().ok_or("missing key")?.to_ascii_lowercase();
            if key == "mouse" {
                // hold mouse [left|right|middle] / release mouse [...]: a button, left by default.
                let button = toks
                    .next()
                    .map(str::to_ascii_lowercase)
                    .unwrap_or_else(|| "left".into());
                if !matches!(button.as_str(), "left" | "right" | "middle") {
                    return Err(format!("unknown mouse button {button:?}"));
                }
                key = format!("mouse_{button}");
            }
            if verb == "hold" {
                Line::Hold { key }
            } else {
                Line::Release { key }
            }
        }
        "wait" => match int(toks.next())? {
            ms if (0..=MAX_WAIT_MS as i64).contains(&ms) => Line::Wait { ms: ms as u64 },
            _ => return Err("wait out of range".into()),
        },
        "open" => {
            let target = unquote(quoted)?;
            if target.trim().is_empty()
                || target.chars().count() > MAX_OPEN_CHARS
                || target.chars().any(char::is_control)
            {
                return Err("open needs an app or folder name".into());
            }
            Line::Open { target }
        }
        "inspect" | "say" | "done" | "note" | "task" | "point" => Line::NoInput { verb: verb.into() },
        "" => return Err("empty line".into()),
        other => return Err(format!("unknown verb {other}")),
    })
}

/// Split draw arguments on spaces/commas outside quotes.
fn draw_tokens(rest: &str) -> Result<Vec<String>, String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut quote: Option<char> = None;
    let mut escaped = false;
    for c in rest.chars() {
        match quote {
            Some(q) => {
                cur.push(c);
                if escaped {
                    escaped = false;
                } else if c == '\\' {
                    escaped = true;
                } else if c == q {
                    quote = None;
                }
            }
            None if c == '"' || c == '\'' => {
                quote = Some(c);
                cur.push(c);
            }
            None if c.is_whitespace() || c == ',' => {
                if !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                }
            }
            None => cur.push(c),
        }
    }
    if quote.is_some() {
        return Err("unterminated string".into());
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    Ok(out)
}

struct DrawTail {
    label: Option<String>,
    id: Option<String>,
    keep: bool,
    color: Option<String>,
    width: Option<u32>,
}

/// The options after draw geometry: ["label"] [@id] [keep] [color=NAME].
fn draw_tail(toks: &[String]) -> Result<DrawTail, String> {
    let mut tail = DrawTail { label: None, id: None, keep: false, color: None, width: None };
    for t in toks {
        let low = t.to_ascii_lowercase();
        if is_quoted(t) {
            let label = unquote(t)?;
            if label.chars().count() > MAX_DRAW_LABEL_CHARS
                || label.chars().any(char::is_control)
            {
                return Err("draw label must be 1-120 printable chars".into());
            }
            if tail.label.replace(label).is_some() {
                return Err("draw line takes one label".into());
            }
        } else if let Some(id) = t.strip_prefix('@') {
            if id.is_empty()
                || id.len() > 24
                || !id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
            {
                return Err("bad draw @id".into());
            }
            tail.id = Some(id.to_string());
        } else if let Some(w) = low.strip_prefix("width=") {
            tail.width = Some(
                w.parse::<u32>()
                    .ok()
                    .filter(|w| (1..=24).contains(w))
                    .ok_or("draw width is 1 to 24")?,
            );
        } else if low == "straight" || low.starts_with("icon=") || low.starts_with("speed=") {
            // Accepted per x-draw; this renderer draws straight arrows and
            // no SF Symbols, and has no ink pacing yet.
        } else if let Some(id) = low.strip_prefix("id=") {
            if id.is_empty()
                || id.len() > 24
                || !id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
            {
                return Err("bad draw id".into());
            }
            tail.id = Some(id.to_string());
        } else if low == "keep" {
            tail.keep = true;
        } else if let Some(c) = low.strip_prefix("color=") {
            tail.color = Some(draw_color(c)?);
        } else if DRAW_COLORS.contains(&low.as_str()) {
            tail.color = Some(low);
        } else {
            return Err(format!("unknown draw option {t}"));
        }
    }
    Ok(tail)
}

fn draw_color(c: &str) -> Result<String, String> {
    if DRAW_COLORS.contains(&c) {
        return Ok(c.to_string());
    }
    let hex = c.strip_prefix('#').unwrap_or("");
    if (hex.len() == 6 || hex.len() == 8) && hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Ok(format!("#{hex}"));
    }
    Err(format!("unknown draw color {c}"))
}

fn draw_coord(tok: Option<&String>) -> Result<i64, String> {
    match int(tok.map(String::as_str))? {
        v if v >= 0 => Ok(v),
        _ => Err("draw coordinates are frame pixels, never negative".into()),
    }
}

/// The draw verbs this client parses, per protocol `x-draw`: the v1 lines
/// plus point/ellipse/line/label/step/erase and the element and label
/// forms. stroke/card/text/pen/marker/answer are not parsed yet; the brain
/// only sends them to clients advertising `draw`, and a refusal here is
/// feedback it replans from, never input.
fn draw(verb: &str, rest: &str) -> Result<DrawLine, String> {
    let toks = draw_tokens(rest)?;
    let finish = |shape, tail: DrawTail| DrawLine {
        shape,
        id: tail.id,
        keep: tail.keep,
        color: tail.color,
        width: tail.width,
    };
    if verb == "clear" {
        if !toks.is_empty() {
            return Err("clear takes no options".into());
        }
        return Ok(finish(DrawShape::Clear, draw_tail(&[])?));
    }
    if verb == "erase" {
        // erase @id, or erase X Y W H.
        if let Some(id) = toks.first().and_then(|t| t.strip_prefix('@')) {
            if toks.len() != 1 || id.is_empty() {
                return Err("erase needs @id or X Y W H".into());
            }
            let tail = draw_tail(&toks)?;
            return Ok(finish(DrawShape::Erase { rect: None }, tail));
        }
        let v: Vec<i64> = (0..4).map(|i| draw_coord(toks.get(i))).collect::<Result<_, _>>()?;
        if toks.len() != 4 || v[2] == 0 || v[3] == 0 {
            return Err("erase needs @id or X Y W H".into());
        }
        return Ok(finish(
            DrawShape::Erase { rect: Some((v[0], v[1], v[2], v[3])) },
            draw_tail(&[])?,
        ));
    }
    // step K ...: the badge number comes before the place.
    let (step_k, toks) = if verb == "step" {
        let k = draw_coord(toks.first())?;
        if !(1..=99).contains(&k) {
            return Err("step needs K from 1 to 99".into());
        }
        (Some(k as u32), toks[1..].to_vec())
    } else {
        (None, toks)
    };
    // Element form: verb #N [label] [options]. Arrow to an element is
    // placed by the renderer from the element frame, like macOS.
    if let Some(first) = toks.first().filter(|t| t.starts_with('#')) {
        if matches!(verb, "line") {
            return Err("line #N is not a draw line; use coordinates".into());
        }
        let (n, tail) = element_id(first)?;
        if !tail.is_empty() {
            return Err("bad element id".into());
        }
        let tail = draw_tail(&toks[1..])?;
        let target = DrawTarget::Element { n };
        let shape = match verb {
            "point" => DrawShape::Point { target, label: tail.label.clone() },
            "circle" => DrawShape::Circle { target, r: None, label: tail.label.clone() },
            "ellipse" => DrawShape::Ellipse { target, size: None, label: tail.label.clone() },
            "arrow" => DrawShape::ArrowTo { target, label: tail.label.clone() },
            "label" => DrawShape::Label {
                target,
                text: tail.label.clone().ok_or("label needs \"text\"")?,
            },
            "step" => DrawShape::Step { k: step_k.unwrap(), target, label: tail.label.clone() },
            _ => DrawShape::Highlight { target, size: None, label: tail.label.clone() },
        };
        return Ok(finish(shape, tail));
    }
    let nums = |k: usize| -> Result<Vec<i64>, String> {
        (0..k).map(|i| draw_coord(toks.get(i))).collect()
    };
    let (shape, used) = match verb {
        "point" | "label" | "step" => {
            let v = nums(2)?;
            let target = DrawTarget::Point { x: v[0], y: v[1] };
            let shape = match verb {
                "point" => DrawShape::Point { target, label: None },
                "label" => DrawShape::Label { target, text: String::new() },
                _ => DrawShape::Step { k: step_k.unwrap(), target, label: None },
            };
            (shape, 2)
        }
        "circle" => {
            let v = nums(3)?;
            if v[2] == 0 {
                return Err("circle needs a radius above 0".into());
            }
            (DrawShape::Circle {
                target: DrawTarget::Point { x: v[0], y: v[1] },
                r: Some(v[2]),
                label: None,
            }, 3)
        }
        "arrow" => {
            let v = nums(4)?;
            (DrawShape::Arrow { x1: v[0], y1: v[1], x2: v[2], y2: v[3], label: None }, 4)
        }
        "line" => {
            let v = nums(4)?;
            (DrawShape::Segment { x1: v[0], y1: v[1], x2: v[2], y2: v[3] }, 4)
        }
        _ => {
            // highlight / box / ellipse
            let v = nums(4)?;
            if v[2] == 0 || v[3] == 0 {
                return Err("highlight needs width and height above 0".into());
            }
            let target = DrawTarget::Point { x: v[0], y: v[1] };
            let shape = if verb == "ellipse" {
                DrawShape::Ellipse { target, size: Some((v[2], v[3])), label: None }
            } else {
                DrawShape::Highlight { target, size: Some((v[2], v[3])), label: None }
            };
            (shape, 4)
        }
    };
    let tail = draw_tail(toks.get(used..).unwrap_or(&[]))?;
    let shape = match shape {
        DrawShape::Point { target, .. } => DrawShape::Point { target, label: tail.label.clone() },
        DrawShape::Circle { target, r, .. } => {
            DrawShape::Circle { target, r, label: tail.label.clone() }
        }
        DrawShape::Arrow { x1, y1, x2, y2, .. } => {
            DrawShape::Arrow { x1, y1, x2, y2, label: tail.label.clone() }
        }
        DrawShape::Highlight { target, size, .. } => {
            DrawShape::Highlight { target, size, label: tail.label.clone() }
        }
        DrawShape::Ellipse { target, size, .. } => {
            DrawShape::Ellipse { target, size, label: tail.label.clone() }
        }
        DrawShape::Label { target, .. } => DrawShape::Label {
            target,
            text: tail.label.clone().ok_or("label needs \"text\"")?,
        },
        DrawShape::Step { k, target, .. } => {
            DrawShape::Step { k, target, label: tail.label.clone() }
        }
        other => other,
    };
    Ok(finish(shape, tail))
}

/// `press #N`, `click #N`, `type #N "text"`, `focus #N`.
fn element(verb: &str, right: bool, rest: &str) -> Result<Line, String> {
    let (n, tail) = element_id(rest)?;
    if verb == "type" {
        if !is_quoted(tail) {
            return Err("type #N needs quoted text".into());
        }
        return Ok(Line::TypeElement {
            n,
            text: typed(unquote(tail)?)?,
        });
    }
    if right || !tail.is_empty() {
        return Err(format!("{verb} #N takes no options"));
    }
    Ok(if verb == "focus" {
        Line::FocusElement { n }
    } else {
        Line::PressElement { n }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_the_demo_script_and_elements() {
        assert_eq!(parse("move 640 360").unwrap(), Line::Move { x: 640, y: 360 });
        assert_eq!(
            parse("click 640 360 right x2").unwrap(),
            Line::Click {
                x: 640,
                y: 360,
                button: Button::Right,
                count: 2
            }
        );
        assert_eq!(
            parse(r#"type "hello \"you\"\n""#).unwrap(),
            Line::Type {
                text: "hello \"you\"\n".into()
            }
        );
        assert_eq!(
            parse("press cmd+Space").unwrap(),
            Line::Press {
                keys: vec!["cmd".into(), "space".into()]
            }
        );
        assert_eq!(parse("press #3").unwrap(), Line::PressElement { n: 3 });
        assert_eq!(parse("click #3").unwrap(), Line::PressElement { n: 3 });
        assert_eq!(
            parse(r#"type #2 "Jev""#).unwrap(),
            Line::TypeElement {
                n: 2,
                text: "Jev".into()
            }
        );
        assert_eq!(parse("focus #9").unwrap(), Line::FocusElement { n: 9 });
        assert_eq!(
            parse(r#"say "This is a dry run.""#).unwrap(),
            Line::NoInput { verb: "say".into() }
        );
        assert_eq!(parse("drag 1 2 3 4").unwrap().point(), Some((1, 2)));
        assert_eq!(parse("hold Control").unwrap(), Line::Hold { key: "control".into() });
        assert_eq!(
            parse("hold mouse").unwrap(),
            Line::Hold {
                key: "mouse_left".into()
            }
        );
        assert_eq!(
            parse("hold mouse right").unwrap(),
            Line::Hold {
                key: "mouse_right".into()
            }
        );
        assert_eq!(
            parse("release mouse").unwrap(),
            Line::Release {
                key: "mouse_left".into()
            }
        );
        assert_eq!(parse("release all").unwrap(), Line::Release { key: "all".into() });
        assert!(parse("hold mouse sideways").is_err());
    }

    /// Lines the Python parser accepts and sends on unchanged.
    #[test]
    fn reads_lines_as_models_write_them() {
        let click = |x, y, button| Line::Click { x, y, button, count: 1 };
        assert_eq!(parse("CLICK 10, 20").unwrap(), click(10, 20, Button::Left));
        assert_eq!(parse("click 10.6 20.5").unwrap(), click(11, 20, Button::Left)); // half to even
        assert_eq!(parse("right_click 3 4").unwrap(), click(3, 4, Button::Right));
        assert_eq!(parse("double_click 3 4").unwrap(), Line::Double { x: 3, y: 4 });
        assert_eq!(parse("hover 3 4").unwrap(), Line::Move { x: 3, y: 4 });
        assert_eq!(parse("sleep 250 ms").unwrap(), Line::Wait { ms: 250 });
        for (line, keys) in [
            ("hotkey ctrl + t", ["ctrl", "t"]),
            ("press cmd++", ["cmd", "+"]),
            ("press cmd+,", ["cmd", ","]),
        ] {
            assert_eq!(
                parse(line).unwrap(),
                Line::Press {
                    keys: keys.map(String::from).into()
                },
                "{line}"
            );
        }
        for (line, text) in [
            ("type hello", "hello"),
            ("write 'hi'", "hi"),
            (r#"type: "a""#, "a"),
            (r#"type "it\'s""#, "it's"),
            (r#"type "C:\dir""#, r"C:\dir"),
            (r#"type "a" b"#, r#""a" b"#),
        ] {
            assert_eq!(parse(line).unwrap(), Line::Type { text: text.into() }, "{line}");
        }
    }

    #[test]
    fn parses_open() {
        let open = parse(r#"open "Notepad""#).unwrap();
        assert_eq!(
            open,
            Line::Open {
                target: "Notepad".into()
            }
        );
        assert!(open.posts_input(), "open acts, so the mode gate applies");
    }

    #[test]
    fn parses_draw_lines() {
        let draw = |line: &str| match parse(line).unwrap() {
            Line::Draw(d) => d,
            other => panic!("{line}: {other:?}"),
        };
        assert_eq!(
            draw(r#"point 640 360 "Search""#).shape,
            DrawShape::Point {
                target: DrawTarget::Point { x: 640, y: 360 },
                label: Some("Search".into())
            }
        );
        assert_eq!(
            draw("point #3").shape,
            DrawShape::Point { target: DrawTarget::Element { n: 3 }, label: None }
        );
        assert_eq!(
            draw("circle 100 100 40").shape,
            DrawShape::Circle {
                target: DrawTarget::Point { x: 100, y: 100 },
                r: Some(40),
                label: None
            }
        );
        let arrow = draw(r#"arrow 1 2 3 4 "here" @a1 keep color=#ff0000"#);
        assert_eq!(
            arrow.shape,
            DrawShape::Arrow { x1: 1, y1: 2, x2: 3, y2: 4, label: Some("here".into()) }
        );
        assert_eq!(
            (arrow.id.as_deref(), arrow.keep, arrow.color.as_deref()),
            (Some("a1"), true, Some("#ff0000"))
        );
        assert_eq!(
            draw("highlight 10 20 300 40 red").shape,
            DrawShape::Highlight {
                target: DrawTarget::Point { x: 10, y: 20 },
                size: Some((300, 40)),
                label: None
            }
        );
        assert_eq!(draw("box #2").shape, DrawShape::Highlight {
            target: DrawTarget::Element { n: 2 },
            size: None,
            label: None
        });
        assert_eq!(draw("clear").shape, DrawShape::Clear);
        assert_eq!(
            draw("ellipse #2").shape,
            DrawShape::Ellipse { target: DrawTarget::Element { n: 2 }, size: None, label: None }
        );
        assert_eq!(
            draw("line 1 2 3 4 width=6").shape,
            DrawShape::Segment { x1: 1, y1: 2, x2: 3, y2: 4 }
        );
        assert_eq!(draw("line 1 2 3 4 width=6").width, Some(6));
        assert_eq!(
            draw(r#"label #4 "Save""#).shape,
            DrawShape::Label { target: DrawTarget::Element { n: 4 }, text: "Save".into() }
        );
        assert_eq!(
            draw(r#"step 2 10 20 "then""#).shape,
            DrawShape::Step {
                k: 2,
                target: DrawTarget::Point { x: 10, y: 20 },
                label: Some("then".into())
            }
        );
        assert_eq!(
            draw("arrow #5").shape,
            DrawShape::ArrowTo { target: DrawTarget::Element { n: 5 }, label: None }
        );
        let erased = draw("erase @a1");
        assert_eq!(erased.shape, DrawShape::Erase { rect: None });
        assert_eq!(erased.id.as_deref(), Some("a1"));
        assert_eq!(
            draw("erase 0 0 10 10").shape,
            DrawShape::Erase { rect: Some((0, 0, 10, 10)) }
        );
        for bad in ["step 0 1 2", "step 100 1 2", "label 1 2", "erase", "line 1 2 3"] {
            assert!(parse(bad).is_err(), "{bad}");
        }
        assert!(!parse("circle 1 1 5").unwrap().posts_input(), "guide drawing never acts");
        // point "text" is the pointer-lane instruction, still no-input.
        assert_eq!(
            parse(r#"point "the Search button""#).unwrap(),
            Line::NoInput { verb: "point".into() }
        );
        for bad in [
            "circle 1 2 0",
            "circle -1 2 3",
            "arrow 1 2 3",
            "highlight 1 2 0 4",
            "point 1",
            "clear now",
            "circle 1 2 3 sideways",
            "circle 1 2 3 color=plaid",
            "point #0",
        ] {
            assert!(parse(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn rejects_malformed_lines() {
        for bad in [
            "",
            "click",
            "click 1",
            "click 1 2 sideways",
            "click 1 2 x9",
            "click 1e3 2",
            "click1 2",
            r#"type "cut off"#,
            r#"type """#,
            "press",
            "press a++b",
            "press +",
            "focus 3",
            "press #0",
            "press #3 x2",
            "right_click #3",
            "type #2 hello",
            "hold mouse sideways",
            "wait 99999",
            "scroll 0 0 0 2147483648",
            r#"open """#,
            "open \"a\nb\"",
            "rm -rf /",
        ] {
            assert!(parse(bad).is_err(), "{bad}");
        }
        let long = format!("type \"{}\"", "a".repeat(MAX_TYPE_CHARS + 1));
        assert!(parse(&long).is_err());
    }
}
