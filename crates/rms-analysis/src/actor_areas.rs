use std::collections::{BTreeMap, BTreeSet};

use rms_source::{ByteOffset, ByteRange, SourceText};
use rms_syntax::{CstKind, TokenKind};

use crate::DocumentAnalysis;
use crate::lint::{
    ACTOR_AREA_BELOW_ONE, ACTOR_AREA_NOT_PAINTED, ACTOR_AREA_PAINTED_LATER,
    ACTOR_AREA_RADIUS_IGNORED, Document, LintEnvironment, LintFinding, LintRelated, LintSeverity,
};

pub type BranchStep = (u32, u32);

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AreaOperand {
    pub written: String,
    pub range: ByteRange,
    pub statement: ByteRange,
    pub path: Vec<BranchStep>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AreaStatement {
    pub range: ByteRange,
    pub path: Vec<BranchStep>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Placement {
    PerPlayer,
    Land,
    Neutral,
}

impl Placement {
    pub fn word(self) -> &'static str {
        match self {
            Placement::PerPlayer => "Player",
            Placement::Land => "Land",
            Placement::Neutral => "Neutral",
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ObjectBlock {
    pub object: String,
    pub head: ByteRange,
    pub braces: ByteRange,
    pub path: Vec<BranchStep>,
    pub placement: Placement,
    pub actor_area: Vec<AreaOperand>,
    pub radius: Vec<AreaOperand>,
    pub avoid: Vec<AreaOperand>,
    pub place_in: Vec<AreaOperand>,
    pub avoid_all: Vec<AreaStatement>,
    pub min_distance: Option<String>,
    pub max_distance: Option<String>,
    pub insertion: Insertion,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Insertion {
    pub offset: ByteOffset,
    pub prefix: String,
    pub suffix: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FixedArea {
    pub x: String,
    pub y: String,
    pub number: AreaOperand,
    pub radius: Option<AreaOperand>,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct ActorAreaFacts {
    pub blocks: Vec<ObjectBlock>,
    pub fixed: Vec<FixedArea>,
}

impl ActorAreaFacts {
    pub fn is_empty(&self) -> bool {
        self.fixed.is_empty()
            && self.blocks.iter().all(|block| {
                block.actor_area.is_empty()
                    && block.avoid.is_empty()
                    && block.place_in.is_empty()
                    && block.avoid_all.is_empty()
            })
    }

    pub fn block_at(&self, offset: ByteOffset) -> Option<&ObjectBlock> {
        self.blocks
            .iter()
            .find(|block| block.head.start <= offset && offset < block.braces.end)
    }

    pub fn mention_at(&self, offset: ByteOffset) -> Option<(AreaRole, &AreaOperand)> {
        self.mentions()
            .find(|(_, operand)| operand.range.start <= offset && offset <= operand.range.end)
    }

    pub fn mentions(&self) -> impl Iterator<Item = (AreaRole, &AreaOperand)> {
        let mut mentions = Vec::new();
        for block in &self.blocks {
            mentions.extend(
                block
                    .actor_area
                    .iter()
                    .map(|operand| (AreaRole::Paint, operand)),
            );
            mentions.extend(block.avoid.iter().map(|operand| (AreaRole::Avoid, operand)));
            mentions.extend(
                block
                    .place_in
                    .iter()
                    .map(|operand| (AreaRole::PlaceIn, operand)),
            );
        }
        mentions.extend(
            self.fixed
                .iter()
                .map(|area| (AreaRole::Fixed, &area.number)),
        );
        mentions.sort_by_key(|(_, operand)| operand.range.start);
        mentions.into_iter()
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AreaRole {
    Paint,
    Fixed,
    Avoid,
    PlaceIn,
}

impl AreaRole {
    pub fn paints(self) -> bool {
        matches!(self, AreaRole::Paint | AreaRole::Fixed)
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum AreaNumbers {
    Known(BTreeSet<i32>),
    Unknown,
}

impl AreaNumbers {
    pub fn single(&self) -> Option<i32> {
        match self {
            AreaNumbers::Known(numbers) if numbers.len() == 1 => numbers.first().copied(),
            _ => None,
        }
    }

    pub fn may_be(&self, number: i32) -> bool {
        match self {
            AreaNumbers::Known(numbers) => numbers.contains(&number),
            AreaNumbers::Unknown => true,
        }
    }
}

pub type AreaDefinitions = BTreeMap<String, Vec<Option<String>>>;

pub fn area_numbers(written: &str, definitions: &AreaDefinitions) -> AreaNumbers {
    let mut numbers = BTreeSet::new();
    if collect_numbers(written, definitions, 0, &mut numbers) {
        AreaNumbers::Known(numbers)
    } else {
        AreaNumbers::Unknown
    }
}

fn collect_numbers(
    written: &str,
    definitions: &AreaDefinitions,
    depth: u32,
    numbers: &mut BTreeSet<i32>,
) -> bool {
    if let Some(number) = rounded_number(written) {
        numbers.insert(number);
        return true;
    }
    let plain_name = written
        .chars()
        .next()
        .is_some_and(|first| first.is_ascii_alphabetic() || first == '_')
        && written
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || character == '_');
    if !plain_name || depth >= 8 {
        return false;
    }
    let Some(values) = definitions.get(written) else {
        return false;
    };
    values.iter().all(|value| {
        value
            .as_deref()
            .is_some_and(|value| collect_numbers(value, definitions, depth + 1, numbers))
    })
}

fn rounded_number(written: &str) -> Option<i32> {
    if !written
        .bytes()
        .next()
        .is_some_and(|first| first.is_ascii_digit() || first == b'-' || first == b'.')
    {
        return None;
    }
    let value = written
        .parse::<f64>()
        .ok()
        .filter(|value| value.is_finite())?;
    let rounded = value.round();
    (rounded >= f64::from(i32::MIN) && rounded <= f64::from(i32::MAX)).then_some(rounded as i32)
}

pub fn area_definitions(definitions: &[(String, Option<String>)], into: &mut AreaDefinitions) {
    for (name, value) in definitions {
        into.entry(name.clone()).or_default().push(value.clone());
    }
}

pub fn mentions_actor_areas(text: &str) -> bool {
    text.contains("actor_area")
}

pub fn branch_path(analysis: &DocumentAnalysis, offset: ByteOffset) -> Vec<BranchStep> {
    let mut path = analysis
        .cst
        .blocks
        .iter()
        .enumerate()
        .filter(|(_, block)| block.range.start <= offset && offset < block.range.end)
        .filter_map(|(index, block)| {
            let branch = block
                .branches
                .iter()
                .position(|branch| branch.start <= offset && offset < branch.end)?;
            Some((block.range.start, (index as u32, branch as u32)))
        })
        .collect::<Vec<_>>();
    path.sort_by_key(|(start, _)| *start);
    path.into_iter().map(|(_, step)| step).collect()
}

pub fn actor_area_facts(source: &SourceText, analysis: &DocumentAnalysis) -> ActorAreaFacts {
    let document = Document::new(source, analysis);
    let cst = &analysis.cst;
    let tokens = &cst.tokens;
    let text = |index: usize| std::str::from_utf8(tokens[index].bytes(source)).unwrap_or("");
    let words = |node: &rms_syntax::CstNode| {
        (node.token_start as usize..node.token_end as usize)
            .filter(|&index| !tokens[index].kind.is_trivia())
            .collect::<Vec<_>>()
    };
    let uncertain = |range: ByteRange| {
        let index = document
            .lines
            .partition_point(|line| line.full.end <= range.start);
        document
            .lines
            .get(index)
            .is_none_or(|line| line.uncertain || line.full.start > range.start)
    };
    let path_of = |offset: ByteOffset| branch_path(analysis, offset);
    let operand = |node: &rms_syntax::CstNode, words: &[usize]| -> Option<AreaOperand> {
        let (first, last) = (*words.get(1)?, *words.last()?);
        let range = ByteRange {
            start: tokens[first].range.start,
            end: tokens[last].range.end,
        };
        let written = words[1..]
            .iter()
            .map(|&index| text(index))
            .collect::<Vec<_>>()
            .join(" ");
        Some(AreaOperand {
            written,
            range,
            statement: node.range,
            path: path_of(node.range.start),
        })
    };

    let mut closing = BTreeMap::<ByteOffset, usize>::new();
    for pair in &cst.brace_pairs {
        *closing.entry(pair.end).or_default() += 1;
    }
    let pair_starting = cst
        .brace_pairs
        .iter()
        .filter(|pair| closing.get(&pair.end) == Some(&1))
        .map(|pair| (pair.start, *pair))
        .collect::<BTreeMap<_, _>>();

    let mut facts = ActorAreaFacts::default();
    let mut open_blocks = BTreeMap::<ByteOffset, usize>::new();
    let mut objects_section = true;
    for (index, node) in cst.nodes.iter().enumerate() {
        let node_words = words(node);
        let Some(&head_index) = node_words.first() else {
            continue;
        };
        let head = text(head_index);
        if node.kind == CstKind::Section {
            objects_section = head == "<OBJECTS_GENERATION>";
            continue;
        }
        if !objects_section || crate::lint::overlaps_any(&document.suspicious_comments, node.range)
        {
            continue;
        }
        match (node.depth, head) {
            (0, "create_object") => {
                let Some(brace) = cst.nodes.get(index + 1).filter(|next| {
                    next.kind == CstKind::Brace
                        && tokens[next.token_start as usize].kind == TokenKind::LBrace
                }) else {
                    continue;
                };
                let Some(&braces) = pair_starting.get(&brace.range.start) else {
                    continue;
                };
                if uncertain(node.range) || node_words.len() != 2 {
                    continue;
                }
                open_blocks.insert(braces.start, facts.blocks.len());
                facts.blocks.push(ObjectBlock {
                    object: text(node_words[1]).to_owned(),
                    head: node.range,
                    braces,
                    path: path_of(node.range.start),
                    placement: Placement::Neutral,
                    actor_area: Vec::new(),
                    radius: Vec::new(),
                    avoid: Vec::new(),
                    place_in: Vec::new(),
                    avoid_all: Vec::new(),
                    min_distance: None,
                    max_distance: None,
                    insertion: insertion(source, &cst.nodes, index + 1, braces),
                });
            }
            (0, "create_actor_area") => {
                if uncertain(node.range) || node_words.len() != 5 {
                    continue;
                }
                let operand_at = |position: usize| AreaOperand {
                    written: text(node_words[position]).to_owned(),
                    range: tokens[node_words[position]].range,
                    statement: node.range,
                    path: path_of(node.range.start),
                };
                facts.fixed.push(FixedArea {
                    x: text(node_words[1]).to_owned(),
                    y: text(node_words[2]).to_owned(),
                    number: operand_at(3),
                    radius: Some(operand_at(4)),
                });
            }
            (1, _) if node.kind == CstKind::Attribute => {
                let Some(block_index) = cst
                    .brace_pairs
                    .iter()
                    .filter(|pair| pair.start < node.range.start && node.range.end <= pair.end)
                    .max_by_key(|pair| pair.start)
                    .and_then(|pair| open_blocks.get(&pair.start))
                    .copied()
                else {
                    continue;
                };
                if uncertain(node.range) {
                    continue;
                }
                let block = &mut facts.blocks[block_index];
                match head {
                    "actor_area" => block.actor_area.extend(operand(node, &node_words)),
                    "actor_area_radius" => block.radius.extend(operand(node, &node_words)),
                    "avoid_actor_area" => block.avoid.extend(operand(node, &node_words)),
                    "actor_area_to_place_in" => block.place_in.extend(operand(node, &node_words)),
                    "avoid_all_actor_areas" => block.avoid_all.push(AreaStatement {
                        range: node.range,
                        path: path_of(node.range.start),
                    }),
                    "set_place_for_every_player" => block.placement = Placement::PerPlayer,
                    "place_on_specific_land_id" if block.placement != Placement::PerPlayer => {
                        block.placement = Placement::Land;
                    }
                    "min_distance_to_players" => {
                        block.min_distance = operand(node, &node_words).map(|found| found.written);
                    }
                    "max_distance_to_players" => {
                        block.max_distance = operand(node, &node_words).map(|found| found.written);
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }
    facts
}

fn insertion(
    source: &SourceText,
    nodes: &[rms_syntax::CstNode],
    brace: usize,
    braces: ByteRange,
) -> Insertion {
    let bytes = source.bytes();
    let close = braces.end.0.saturating_sub(1) as usize;
    let line_start = |offset: usize| {
        bytes[..offset]
            .iter()
            .rposition(|byte| *byte == b'\n')
            .map_or(0, |position| position + 1)
    };
    let indentation_at = |offset: usize| {
        let start = line_start(offset);
        let width = bytes[start..]
            .iter()
            .take_while(|byte| matches!(byte, b' ' | b'\t'))
            .count();
        String::from_utf8_lossy(&bytes[start..start + width]).into_owned()
    };
    let close_start = line_start(close);
    let alone = bytes[close_start..close]
        .iter()
        .all(|byte| matches!(byte, b' ' | b'\t'));
    let opening_line = line_start(braces.start.0 as usize);
    if alone && close_start > opening_line {
        let last_attribute = nodes[brace + 1..]
            .iter()
            .take_while(|node| node.range.end <= braces.end)
            .filter(|node| node.kind == CstKind::Attribute && node.depth == 1)
            .last();
        let indentation = match last_attribute {
            Some(node) if line_start(node.range.start.0 as usize) > opening_line => {
                indentation_at(node.range.start.0 as usize)
            }
            _ => format!("{}  ", indentation_at(close)),
        };
        Insertion {
            offset: ByteOffset(close_start as u32),
            prefix: indentation,
            suffix: crate::lint::line_break(bytes).to_owned(),
        }
    } else {
        Insertion {
            offset: ByteOffset(close as u32),
            prefix: String::new(),
            suffix: " ".to_owned(),
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub enum Painter<'a> {
    Object {
        block: &'a ObjectBlock,
        operand: &'a AreaOperand,
    },
    Fixed(&'a FixedArea),
}

impl<'a> Painter<'a> {
    pub fn operand(&self) -> &'a AreaOperand {
        match self {
            Painter::Object { operand, .. } => operand,
            Painter::Fixed(area) => &area.number,
        }
    }

    pub fn radius_operand(&self) -> Option<&'a AreaOperand> {
        match self {
            Painter::Object { block, .. } => block.radius.last(),
            Painter::Fixed(area) => area.radius.as_ref(),
        }
    }
}

pub struct ActorAreaIndex<'a> {
    pub sources: Vec<&'a ActorAreaFacts>,
    pub definitions: &'a AreaDefinitions,
}

#[derive(Clone, Copy, Debug)]
pub struct SourcedPainter<'a> {
    pub source: usize,
    pub painter: Painter<'a>,
}

impl<'a> ActorAreaIndex<'a> {
    pub fn numbers(&self, written: &str) -> AreaNumbers {
        area_numbers(written, self.definitions)
    }

    pub fn painters(&self) -> Vec<SourcedPainter<'a>> {
        let mut painters = Vec::new();
        for (source, facts) in self.sources.iter().enumerate() {
            let mut found = Vec::new();
            for block in &facts.blocks {
                found.extend(
                    block
                        .actor_area
                        .iter()
                        .map(|operand| Painter::Object { block, operand }),
                );
            }
            found.extend(facts.fixed.iter().map(Painter::Fixed));
            found.sort_by_key(|painter| painter.operand().range.start);
            painters.extend(
                found
                    .into_iter()
                    .map(|painter| SourcedPainter { source, painter }),
            );
        }
        painters
    }

    pub fn painters_of(&self, numbers: &AreaNumbers) -> Vec<SourcedPainter<'a>> {
        let AreaNumbers::Known(wanted) = numbers else {
            return Vec::new();
        };
        self.painters()
            .into_iter()
            .filter(|found| {
                let painted = self.numbers(&found.painter.operand().written);
                wanted.iter().any(|number| {
                    painted.may_be(*number)
                        && (matches!(found.painter, Painter::Fixed(_)) || *number > 0)
                })
            })
            .collect()
    }

    pub fn has_unknown_painter(&self) -> bool {
        self.painters()
            .iter()
            .any(|found| self.numbers(&found.painter.operand().written) == AreaNumbers::Unknown)
    }

    pub fn radius_text(&self, painter: &Painter<'_>) -> String {
        match painter.radius_operand() {
            None => "1".to_owned(),
            Some(operand) => self
                .numbers(&operand.written)
                .single()
                .map_or_else(|| operand.written.clone(), |value| value.to_string()),
        }
    }

    pub fn painter_label(&self, painter: &Painter<'_>) -> String {
        let radius = self.radius_text(painter);
        match painter {
            Painter::Object { block, .. } => {
                format!("{} {} ({radius})", block.placement.word(), block.object)
            }
            Painter::Fixed(area) => format!("Area at {}, {} ({radius})", area.x, area.y),
        }
    }

    pub fn label(&self, numbers: &AreaNumbers) -> Option<String> {
        let painters = self.painters_of(numbers);
        let first = painters.first()?;
        let label = self.painter_label(&first.painter);
        Some(match painters.len() {
            1 => label,
            count => format!("{label} +{}", count - 1),
        })
    }

    pub fn used_numbers(&self) -> BTreeSet<i32> {
        let mut used = BTreeSet::new();
        for facts in &self.sources {
            for (_, operand) in facts.mentions() {
                if let AreaNumbers::Known(numbers) = self.numbers(&operand.written) {
                    used.extend(numbers);
                }
            }
        }
        used
    }

    pub fn free_number(&self) -> i32 {
        let used = self.used_numbers();
        (1..).find(|number| !used.contains(number)).unwrap_or(1)
    }
}

fn runs_whenever(earlier: &[BranchStep], later: &[BranchStep]) -> bool {
    later.starts_with(earlier)
}

pub struct IncludedAreas<'a> {
    pub facts: Vec<&'a ActorAreaFacts>,
    pub definitions: &'a AreaDefinitions,
}

pub(crate) fn actor_area_findings(
    document: &Document<'_>,
    environment: &LintEnvironment<'_>,
    findings: &mut Vec<LintFinding>,
) {
    if !mentions_actor_areas(document.source.text()) {
        return;
    }
    let facts = actor_area_facts(document.source, document.analysis);
    if facts.is_empty() {
        return;
    }
    let mut own_definitions = AreaDefinitions::new();
    area_definitions(
        &crate::lint::document_definitions(document.source, document.analysis),
        &mut own_definitions,
    );
    let line_of = |offset: ByteOffset| {
        document
            .source
            .byte_to_utf16(offset)
            .map_or(0, |position| position.line + 1)
    };
    let local = ActorAreaIndex {
        sources: vec![&facts],
        definitions: &own_definitions,
    };

    if environment.enabled(ACTOR_AREA_BELOW_ONE) {
        for block in &facts.blocks {
            for operand in &block.actor_area {
                let AreaNumbers::Known(numbers) = local.numbers(&operand.written) else {
                    continue;
                };
                if numbers.iter().all(|number| *number <= 0) {
                    findings.push(LintFinding {
                        code: ACTOR_AREA_BELOW_ONE,
                        severity: LintSeverity::Warning,
                        message: format!(
                            "The game paints no actor area for {}: an object's actor_area of 0 or below paints nothing.",
                            operand.written
                        ),
                        range: operand.range,
                        unnecessary: false,
                        fix: None,
                        related: Vec::new(),
                        known_crash: None,
                    });
                }
            }
        }
    }

    if environment.enabled(ACTOR_AREA_RADIUS_IGNORED) {
        let painters = local.painters();
        for (later_index, later) in painters.iter().enumerate() {
            let Some(number) = local.numbers(&later.painter.operand().written).single() else {
                continue;
            };
            let earlier = painters[..later_index].iter().find(|earlier| {
                same_record(&earlier.painter, &later.painter)
                    && local.numbers(&earlier.painter.operand().written).single() == Some(number)
            });
            let Some(earlier) = earlier else {
                continue;
            };
            let (Some(first), Some(second)) = (
                certain_radius(&local, &earlier.painter),
                certain_radius(&local, &later.painter),
            ) else {
                continue;
            };
            if first == second {
                continue;
            }
            let first_line = line_of(earlier.painter.operand().statement.start);
            let (range, message) = match later.painter.radius_operand() {
                Some(radius) => (
                    radius.range,
                    format!(
                        "Actor area {number} keeps the radius {first} it was first painted with on line {first_line}, so this radius has no effect."
                    ),
                ),
                None => (
                    later.painter.operand().range,
                    format!(
                        "Actor area {number} keeps the radius {first} it was first painted with on line {first_line}, not the radius 1 this block would give it."
                    ),
                ),
            };
            findings.push(LintFinding {
                code: ACTOR_AREA_RADIUS_IGNORED,
                severity: LintSeverity::Hint,
                message,
                range,
                unnecessary: later.painter.radius_operand().is_some(),
                fix: None,
                related: vec![LintRelated {
                    source_id: None,
                    range: earlier.painter.operand().statement,
                    message: format!("Actor area {number} is first painted here"),
                }],
                known_crash: None,
            });
        }
    }

    let Some(included) = environment.actor_areas.as_ref() else {
        return;
    };
    if !environment.is_entry_script {
        return;
    }
    let mut sources = vec![&facts];
    sources.extend(included.facts.iter().copied());
    let index = ActorAreaIndex {
        sources,
        definitions: included.definitions,
    };
    if index.has_unknown_painter() {
        return;
    }
    for block in &facts.blocks {
        let uses = block
            .avoid
            .iter()
            .map(|operand| (AreaRole::Avoid, operand))
            .chain(
                block
                    .place_in
                    .iter()
                    .map(|operand| (AreaRole::PlaceIn, operand)),
            );
        for (role, operand) in uses {
            let numbers = index.numbers(&operand.written);
            let AreaNumbers::Known(wanted) = &numbers else {
                continue;
            };
            if role == AreaRole::PlaceIn && wanted.contains(&0) {
                continue;
            }
            let painters = index.painters_of(&numbers);
            let shown = operand.written.as_str();
            let effect = match role {
                AreaRole::PlaceIn => "so the game places none of these objects",
                _ => "so this avoid_actor_area has no effect",
            };
            if painters.is_empty() {
                if environment.enabled(ACTOR_AREA_NOT_PAINTED) {
                    findings.push(LintFinding {
                        code: ACTOR_AREA_NOT_PAINTED,
                        severity: LintSeverity::Warning,
                        message: format!(
                            "Nothing in the script or its includes paints actor area {shown}, {effect}."
                        ),
                        range: operand.range,
                        unnecessary: false,
                        fix: None,
                        related: Vec::new(),
                        known_crash: None,
                    });
                }
                continue;
            }
            let painted_before = painters.iter().any(|found| {
                found.source != 0
                    || match found.painter {
                        Painter::Fixed(_) => true,
                        Painter::Object { block: painter, .. } => {
                            painter.head.start < block.head.start
                        }
                    }
            });
            if !painted_before && environment.enabled(ACTOR_AREA_PAINTED_LATER) {
                let first = painters[0].painter.operand();
                let same_block = std::ptr::eq(
                    match painters[0].painter {
                        Painter::Object { block: painter, .. } => painter,
                        Painter::Fixed(_) => block,
                    },
                    block,
                ) && painters.len() == 1;
                let place = if same_block {
                    "only by this block's own objects".to_owned()
                } else {
                    format!(
                        "only below, first on line {}",
                        line_of(first.statement.start)
                    )
                };
                findings.push(LintFinding {
                    code: ACTOR_AREA_PAINTED_LATER,
                    severity: LintSeverity::Hint,
                    message: format!(
                        "Actor area {shown} is painted {place}, and an object sees only the areas painted before its own placement starts, {effect}."
                    ),
                    range: operand.range,
                    unnecessary: true,
                    fix: None,
                    related: vec![LintRelated {
                        source_id: None,
                        range: first.statement,
                        message: format!("Actor area {shown} is painted here"),
                    }],
                    known_crash: None,
                });
            }
        }
    }
}

fn same_record(earlier: &Painter<'_>, later: &Painter<'_>) -> bool {
    match (earlier, later) {
        (Painter::Fixed(first), Painter::Fixed(second)) => {
            runs_whenever(&first.number.path, &second.number.path)
        }
        (
            Painter::Object {
                block: first,
                operand: first_operand,
            },
            Painter::Object {
                block: second,
                operand: second_operand,
            },
        ) => {
            first.placement == Placement::PerPlayer
                && second.placement == Placement::PerPlayer
                && first_operand.path == first.path
                && second_operand.path == second.path
                && runs_whenever(&first.path, &second.path)
        }
        _ => false,
    }
}

fn certain_radius(index: &ActorAreaIndex<'_>, painter: &Painter<'_>) -> Option<i32> {
    match painter {
        Painter::Fixed(area) => index.numbers(&area.radius.as_ref()?.written).single(),
        Painter::Object { block, .. } => match block.radius.as_slice() {
            [] => Some(1),
            [radius] if radius.path == block.path => index.numbers(&radius.written).single(),
            _ => None,
        },
    }
}
