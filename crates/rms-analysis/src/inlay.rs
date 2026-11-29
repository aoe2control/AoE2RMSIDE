use rms_semantics::{StrictArgumentKind, strict_command};
use rms_source::{ByteOffset, ByteRange, SourceText};
use rms_syntax::{Token, TokenKind};

use crate::DocumentAnalysis;
use crate::lint::{Document, known_head};

pub const MAXIMUM_INLAY_HINTS: usize = 2_000;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum InlayHintKind {
    Value,
    Parameter,
    Content(ContentKind),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ContentKind {
    Object,
    Terrain,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct InlayHint {
    pub position: ByteOffset,
    pub label: String,
    pub kind: InlayHintKind,
    pub content_id: Option<u32>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ConstantValue {
    pub value: String,
    pub varies: bool,
}

const MAXIMUM_TERM_PIECES: usize = 255;

const PARAMETER_NAMES: &[(&str, &[&str])] = &[
    ("land_position", &["x", "y"]),
    ("circle_radius", &["radius", "variance"]),
    ("height_limits", &["min", "max"]),
    ("replace_terrain", &["terrain", "replacement"]),
    ("terrain_cost", &["terrain", "cost"]),
    ("terrain_size", &["terrain", "size", "variance"]),
    ("spacing_to_specific_terrain", &["terrain", "distance"]),
    ("create_connect_land_zones", &["zone", "zone"]),
    ("add_object", &["object", "weight"]),
    ("create_actor_area", &["x", "y", "id", "radius"]),
    ("effect_amount", &["effect", "object", "attribute", "value"]),
    (
        "effect_percent",
        &["effect", "object", "attribute", "percent"],
    ),
];

const CONTENT_SLOTS: &[(&str, usize, ContentKind)] = &[
    ("terrain_type", 0, ContentKind::Terrain),
    ("base_terrain", 0, ContentKind::Terrain),
    ("create_terrain", 0, ContentKind::Terrain),
    ("terrain_to_place_on", 0, ContentKind::Terrain),
    ("layer_to_place_on", 0, ContentKind::Terrain),
    ("base_layer", 0, ContentKind::Terrain),
    ("beach_terrain", 0, ContentKind::Terrain),
    ("default_terrain_replacement", 0, ContentKind::Terrain),
    ("replace_terrain", 0, ContentKind::Terrain),
    ("replace_terrain", 1, ContentKind::Terrain),
    ("terrain_cost", 0, ContentKind::Terrain),
    ("terrain_size", 0, ContentKind::Terrain),
    ("spacing_to_specific_terrain", 0, ContentKind::Terrain),
    ("create_object", 0, ContentKind::Object),
    ("second_object", 0, ContentKind::Object),
    ("add_object", 0, ContentKind::Object),
];

pub fn content_slot(command: &str, index: usize) -> Option<ContentKind> {
    CONTENT_SLOTS
        .iter()
        .find(|(name, slot, _)| *name == command && *slot == index)
        .map(|(_, _, kind)| *kind)
}

pub fn operand_names(command: &str) -> Option<&'static [&'static str]> {
    PARAMETER_NAMES
        .iter()
        .find(|(name, _)| *name == command)
        .map(|(_, names)| *names)
}

fn statements<'t>(document: &Document<'_>, tokens: &[&'t Token]) -> Vec<Statement<'t>> {
    fn finish<'t>(statements: &mut Vec<Statement<'t>>, current: &mut Option<Statement<'t>>) {
        if let Some(statement) = current.take() {
            statements.push(statement);
        }
    }
    let mut statements = Vec::new();
    let mut current: Option<Statement<'t>> = None;
    let mut remaining: &[StrictArgumentKind] = &[];
    let mut index = 0;
    while let Some(&token) = tokens.get(index) {
        index += 1;
        if matches!(token.kind, TokenKind::LBrace | TokenKind::RBrace) {
            finish(&mut statements, &mut current);
            remaining = &[];
            continue;
        }
        let command = strict_command(document.text(token));
        if let Some((kind, rest)) = remaining.split_first()
            && !(*kind == StrictArgumentKind::TolerantNumber && command.is_some())
            && let Some(statement) = current.as_mut()
        {
            let mut operand = vec![token];
            let text = document.text(token);
            let numeric = matches!(
                kind,
                StrictArgumentKind::Number | StrictArgumentKind::TolerantNumber
            );
            if numeric && text.starts_with('(') && !text.ends_with(')') {
                while let Some(&next) = tokens.get(index) {
                    if matches!(next.kind, TokenKind::LBrace | TokenKind::RBrace) {
                        break;
                    }
                    index += 1;
                    operand.push(next);
                    if document.text(next).ends_with(')') {
                        break;
                    }
                }
            }
            statement.operands.push(operand);
            statement.numeric.push(numeric);
            remaining = rest;
            if remaining.is_empty() {
                finish(&mut statements, &mut current);
            }
            continue;
        }
        finish(&mut statements, &mut current);
        remaining = &[];
        let Some(command) = command else {
            continue;
        };
        current = Some(Statement {
            head: token,
            operands: Vec::new(),
            numeric: Vec::new(),
        });
        remaining = command.arguments;
        if remaining.is_empty() {
            finish(&mut statements, &mut current);
        }
    }
    finish(&mut statements, &mut current);
    statements
}

struct Statement<'t> {
    head: &'t Token,
    operands: Vec<Vec<&'t Token>>,
    numeric: Vec<bool>,
}

impl Statement<'_> {
    fn word(&self, index: usize) -> Option<&Token> {
        match self.operands.get(index)?.as_slice() {
            [word] => Some(*word),
            _ => None,
        }
    }
}

pub fn inlay_hints(
    source: &SourceText,
    analysis: &DocumentAnalysis,
    range: ByteRange,
    constant_value: &dyn Fn(&str) -> Option<ConstantValue>,
) -> Vec<InlayHint> {
    let document = Document::new(source, analysis);
    let local_values = local_constant_values(&document, constant_value);
    let value_of = |name: &str| {
        constant_value(name).or_else(|| {
            local_values
                .iter()
                .find(|(candidate, _)| candidate == name)
                .and_then(|(_, value)| value.clone())
                .map(|value| ConstantValue {
                    value,
                    varies: false,
                })
        })
    };
    let mut hints = Vec::new();
    for line in &document.lines {
        let start = line
            .tokens
            .first()
            .map_or(line.full.start, |token| token.range.start);
        if start < range.start || start > range.end || line.uncertain {
            continue;
        }
        for statement in statements(&document, &line.tokens) {
            statement_hints(&document, &statement, &value_of, &mut hints);
        }
        if hints.len() >= MAXIMUM_INLAY_HINTS {
            break;
        }
    }
    hints.sort_by_key(|hint| hint.position);
    hints.dedup_by(|later, earlier| {
        later.position == earlier.position && later.label == earlier.label
    });
    hints.truncate(MAXIMUM_INLAY_HINTS);
    hints
}

fn statement_hints(
    document: &Document<'_>,
    statement: &Statement<'_>,
    value_of: &dyn Fn(&str) -> Option<ConstantValue>,
    hints: &mut Vec<InlayHint>,
) {
    let name = document.text(statement.head);
    if !known_head(name) {
        return;
    }
    if let Some(names) = operand_names(name) {
        for (index, (words, label)) in statement.operands.iter().zip(names.iter()).enumerate() {
            let Some(operand) = words.first() else {
                continue;
            };
            if !names_operand(name, index, label, operand.kind, document.text(operand)) {
                continue;
            }
            hints.push(InlayHint {
                position: operand.range.start,
                label: format!("{label}:"),
                kind: InlayHintKind::Parameter,
                content_id: None,
            });
        }
    }
    let definition = matches!(name, "#const" | "#define");
    let condition = matches!(name, "if" | "elseif");
    for (index, words) in statement.operands.iter().enumerate() {
        let (Some(operand), Some(last)) = (words.first(), words.last()) else {
            continue;
        };
        let numeric = statement.numeric.get(index).copied().unwrap_or(false);
        if numeric && document.text(operand).starts_with('(') {
            let pieces = words
                .iter()
                .map(|word| document.text(word))
                .collect::<Vec<_>>();
            if let Some(value) = term_result(&pieces, value_of) {
                hints.push(InlayHint {
                    position: last.range.end,
                    label: format!("= {value}"),
                    kind: InlayHintKind::Value,
                    content_id: None,
                });
            }
            continue;
        }
        if words.len() != 1 {
            continue;
        }
        match operand.kind {
            TokenKind::Number => {
                let Some(kind) = content_slot(name, index) else {
                    continue;
                };
                let text = document.text(operand);
                let Ok(id) = text.parse::<u32>() else {
                    continue;
                };
                hints.push(InlayHint {
                    position: operand.range.end,
                    label: text.to_owned(),
                    kind: InlayHintKind::Content(kind),
                    content_id: Some(id),
                });
            }
            TokenKind::Identifier if !condition && !(definition && index == 0) => {
                let text = document.text(operand);
                if let Some(ConstantValue { value, .. }) = value_of(text) {
                    hints.push(InlayHint {
                        position: operand.range.end,
                        label: format!("= {}", shown_value(&value)),
                        kind: InlayHintKind::Value,
                        content_id: None,
                    });
                }
            }
            _ => {}
        }
    }
}

const SELF_DESCRIBING_NAMES: &[&str] = &["terrain", "object", "effect", "attribute"];

fn names_operand(command: &str, index: usize, label: &str, kind: TokenKind, text: &str) -> bool {
    match kind {
        TokenKind::Number => {
            content_slot(command, index).is_none_or(|content| label != content_label(content))
        }
        TokenKind::Identifier if !text.contains('(') => !SELF_DESCRIBING_NAMES.contains(&label),
        _ => true,
    }
}

fn content_label(kind: ContentKind) -> &'static str {
    match kind {
        ContentKind::Object => "object",
        ContentKind::Terrain => "terrain",
    }
}

fn local_constant_values(
    document: &Document<'_>,
    constant_value: &dyn Fn(&str) -> Option<ConstantValue>,
) -> Vec<(String, Option<String>)> {
    let mut values = Vec::<(String, Option<String>)>::new();
    for line in &document.lines {
        if line.uncertain {
            continue;
        }
        for statement in statements(document, &line.tokens) {
            let head = document.text(statement.head);
            if !matches!(head, "#const" | "#define") {
                continue;
            }
            let Some(name) = statement
                .word(0)
                .filter(|token| token.kind == TokenKind::Identifier)
            else {
                continue;
            };
            let name = document.text(name).to_owned();
            let value = (head == "#const")
                .then(|| statement.operands.get(1))
                .flatten()
                .and_then(|words| match words.as_slice() {
                    [word] if word.kind == TokenKind::Number => {
                        Some(document.text(word).to_owned())
                    }
                    [first, ..] if document.text(first).starts_with('(') => {
                        let pieces = words
                            .iter()
                            .map(|word| document.text(word))
                            .collect::<Vec<_>>();
                        let known = |name: &str| {
                            constant_value(name).or_else(|| {
                                values
                                    .iter()
                                    .find(|(candidate, _)| candidate == name)
                                    .and_then(|(_, value)| value.clone())
                                    .map(|value| ConstantValue {
                                        value,
                                        varies: false,
                                    })
                            })
                        };
                        term_value(&pieces, &known).map(canonical_number)
                    }
                    _ => None,
                });
            match values.iter_mut().find(|(candidate, _)| *candidate == name) {
                Some((_, existing)) => {
                    if *existing != value {
                        *existing = None;
                    }
                }
                None => values.push((name, value)),
            }
        }
    }
    values
}

fn term_result(
    pieces: &[&str],
    value_of: &dyn Fn(&str) -> Option<ConstantValue>,
) -> Option<String> {
    let inner = pieces
        .iter()
        .map(|piece| piece.trim_matches(['(', ')']))
        .filter(|piece| !piece.is_empty())
        .collect::<Vec<_>>();
    if let [single] = inner.as_slice()
        && plain_number(strip_signs(single).0).is_some()
    {
        return None;
    }
    term_value(pieces, value_of).map(shown_number)
}

fn term_value(pieces: &[&str], value_of: &dyn Fn(&str) -> Option<ConstantValue>) -> Option<f32> {
    if pieces.is_empty() || pieces.len() > MAXIMUM_TERM_PIECES {
        return None;
    }
    let mut parts = pieces.to_vec();
    parts[0] = parts[0].strip_prefix('(')?.trim_start_matches('(');
    let last = parts.len() - 1;
    parts[last] = parts[last].strip_suffix(')')?.trim_end_matches(')');
    let mut kept = vec![parts[0]];
    kept.extend(parts[1..].iter().copied().filter(|piece| !piece.is_empty()));
    if kept.len().is_multiple_of(2) {
        return None;
    }
    let mut value = term_atom(kept[0], value_of)?;
    for pair in kept[1..].chunks_exact(2) {
        let right = term_atom(pair[1], value_of)?;
        value = match pair[0] {
            "+" => value + right,
            "-" => value - right,
            "/" if value == 0.0 || right == 0.0 => 0.0,
            "/" => value / right,
            "*" => value * right,
            "%" => {
                let left = value as i32;
                let right = right as i32;
                if left == 0 || right == 0 {
                    left as f32
                } else {
                    left.checked_rem(right).unwrap_or(0) as f32
                }
            }
            _ => return None,
        };
    }
    value.is_finite().then_some(value)
}

fn term_atom(piece: &str, value_of: &dyn Fn(&str) -> Option<ConstantValue>) -> Option<f32> {
    if piece.contains("rnd(") {
        return None;
    }
    let (unsigned, negative) = strip_signs(piece);
    if let Some(number) = plain_number(unsigned) {
        return Some(if negative { -number } else { number });
    }
    let known = value_of(unsigned).filter(|known| !known.varies)?;
    if unsigned.len() != piece.len() {
        return Some(0.0);
    }
    let value = known.value.parse::<f32>().ok()?;
    format!("{value:.6}").parse::<f32>().ok()
}

fn strip_signs(piece: &str) -> (&str, bool) {
    let mut unsigned = piece;
    let mut negative = false;
    while let Some(rest) = unsigned
        .strip_prefix(['-', '+'])
        .filter(|rest| !rest.is_empty())
    {
        negative ^= unsigned.starts_with('-');
        unsigned = rest;
    }
    (unsigned, negative)
}

fn plain_number(text: &str) -> Option<f32> {
    let digits = text.bytes().filter(u8::is_ascii_digit).count();
    let points = text.bytes().filter(|byte| *byte == b'.').count();
    (digits > 0 && digits + points == text.len() && points <= 1)
        .then(|| text.parse::<f32>().ok())
        .flatten()
}

fn shown_number(value: f32) -> String {
    let text = format!("{value:.6}");
    let text = text.trim_end_matches('0').trim_end_matches('.');
    match text {
        "" | "-0" => "0".to_owned(),
        _ => text.to_owned(),
    }
}

fn shown_value(value: &str) -> String {
    value
        .parse::<f32>()
        .ok()
        .filter(|number| {
            number.is_finite() && plain_number(value.trim_start_matches('-')).is_some()
        })
        .map_or_else(|| value.to_owned(), shown_number)
}

fn canonical_number(value: f32) -> String {
    if value == 0.0 {
        "0".to_owned()
    } else {
        value.to_string()
    }
}
