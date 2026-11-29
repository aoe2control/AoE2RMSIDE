use std::collections::{BTreeMap, BTreeSet};

use rms_analysis::actor_areas::{
    ActorAreaIndex, AreaDefinitions, AreaNumbers, AreaRole, ObjectBlock, Painter, area_definitions,
};
use rms_source::{ByteOffset, ByteRange};
use rms_syntax::TokenKind;
use serde_json::{Map, Value, json};

use crate::{
    OpenDocument, RequestError, RequestResult, Server, include_file_name, lsp_range,
    text_document_uri,
};

const MAXIMUM_HOVER_LINES: usize = 12;

pub(crate) struct AreaScope<'a> {
    pub documents: Vec<(String, &'a OpenDocument)>,
    pub definitions: AreaDefinitions,
}

impl AreaScope<'_> {
    pub(crate) fn index(&self) -> ActorAreaIndex<'_> {
        ActorAreaIndex {
            sources: self
                .documents
                .iter()
                .map(|(_, document)| &document.facts().actor_areas)
                .collect(),
            definitions: &self.definitions,
        }
    }
}

fn mention_at(
    document: &OpenDocument,
    offset: ByteOffset,
) -> Option<(AreaRole, String, ByteRange)> {
    let bytes = document.source.bytes();
    let at = (offset.0 as usize).min(bytes.len());
    let start = bytes[..at]
        .iter()
        .rposition(|&byte| byte == b'\n')
        .map_or(0, |index| index + 1);
    let end = bytes[at..]
        .iter()
        .position(|&byte| byte == b'\n')
        .map_or(bytes.len(), |index| at + index);
    let line = String::from_utf8_lossy(&bytes[start..end]);
    if !rms_analysis::actor_areas::mentions_actor_areas(&line) {
        return None;
    }
    let (role, operand) = document.facts().actor_areas.mention_at(offset)?;
    Some((role, operand.written.clone(), operand.range))
}

fn number_token_at(document: &OpenDocument, range: ByteRange) -> bool {
    document
        .analysis
        .cst
        .tokens
        .iter()
        .filter(|token| token.range.start >= range.start && token.range.end <= range.end)
        .filter(|token| !token.kind.is_trivia())
        .all(|token| token.kind == TokenKind::Number)
}

impl Server {
    pub(crate) fn area_scope<'a>(&'a self, uri: &str, document: &'a OpenDocument) -> AreaScope<'a> {
        let documents = self.related_documents(uri, document);
        let mut definitions = AreaDefinitions::new();
        for (_, found) in &documents {
            area_definitions(&found.facts().values, &mut definitions);
        }
        AreaScope {
            documents,
            definitions,
        }
    }

    pub(crate) fn actor_area_hints(
        &self,
        uri: &str,
        document: &OpenDocument,
        requested: ByteRange,
    ) -> Vec<Value> {
        if !rms_analysis::actor_areas::mentions_actor_areas(document.source.text()) {
            return Vec::new();
        }
        let facts = &document.facts().actor_areas;
        let uses = facts
            .mentions()
            .filter(|(role, operand)| {
                matches!(role, AreaRole::Avoid | AreaRole::PlaceIn)
                    && operand.range.start >= requested.start
                    && operand.range.start <= requested.end
            })
            .collect::<Vec<_>>();
        if uses.is_empty() {
            return Vec::new();
        }
        let scope = self.area_scope(uri, document);
        let index = scope.index();
        uses.into_iter()
            .filter_map(|(_, operand)| {
                let label = index.label(&index.numbers(&operand.written))?;
                let position = document.source.byte_to_utf16(operand.range.end).ok()?;
                Some(json!({
                    "position": { "line": position.line, "character": position.character },
                    "label": label,
                    "kind": 1,
                    "paddingLeft": true,
                }))
            })
            .collect()
    }

    pub(crate) fn actor_area_hover(
        &self,
        uri: &str,
        document: &OpenDocument,
        offset: ByteOffset,
    ) -> Option<Value> {
        let (_, written, range) = mention_at(document, offset)?;
        let scope = self.area_scope(uri, document);
        let index = scope.index();
        let numbers = index.numbers(&written);
        let AreaNumbers::Known(known) = &numbers else {
            return None;
        };
        let place = |source: usize, statement: ByteRange| {
            let (candidate_uri, candidate) = &scope.documents[source];
            let line = candidate
                .source
                .byte_to_utf16(statement.start)
                .map_or(0, |position| position.line + 1);
            if source == 0 {
                format!("line {line}")
            } else {
                format!("line {line} of {}", include_file_name(candidate_uri))
            }
        };
        let shown = known
            .iter()
            .map(i32::to_string)
            .collect::<Vec<_>>()
            .join(" or ");
        let title = if written == shown {
            format!("**Actor area {shown}**")
        } else {
            format!("**Actor area {written}** ({shown})")
        };
        let mut lines = vec![title];
        let painters = index.painters_of(&numbers);
        if painters.is_empty() {
            lines.push("Nothing in the script or its includes paints it.".to_owned());
        } else {
            lines.push("Painted by:".to_owned());
            for found in painters.iter().take(MAXIMUM_HOVER_LINES) {
                let mut item = format!(
                    "- {}, radius {}",
                    match found.painter {
                        Painter::Object { block, .. } =>
                            format!("{} {}", block.placement.word(), block.object),
                        Painter::Fixed(area) => format!("Area at {}, {}", area.x, area.y),
                    },
                    index.radius_text(&found.painter)
                );
                if let Painter::Object { block, .. } = found.painter {
                    if let Some(minimum) = &block.min_distance {
                        item.push_str(&format!(", min distance {minimum}"));
                    }
                    if let Some(maximum) = &block.max_distance {
                        item.push_str(&format!(", max distance {maximum}"));
                    }
                }
                item.push_str(&format!(
                    " ({})",
                    place(found.source, found.painter.operand().statement)
                ));
                lines.push(item);
            }
            if painters.len() > MAXIMUM_HOVER_LINES {
                lines.push(format!(
                    "- and {} more",
                    painters.len() - MAXIMUM_HOVER_LINES
                ));
            }
            let radii = painters
                .iter()
                .map(|found| index.radius_text(&found.painter))
                .collect::<BTreeSet<_>>();
            if radii.len() > 1 {
                lines.push(
                    "The first painting of the number (for each player) sets its radius."
                        .to_owned(),
                );
            }
        }
        for (role, heading) in [
            (AreaRole::Avoid, "Avoided by:"),
            (AreaRole::PlaceIn, "Placed inside by:"),
        ] {
            let mut users = Vec::new();
            for (source, (_, candidate)) in scope.documents.iter().enumerate() {
                for block in &candidate.facts().actor_areas.blocks {
                    let operands = match role {
                        AreaRole::Avoid => &block.avoid,
                        _ => &block.place_in,
                    };
                    for operand in operands {
                        if let AreaNumbers::Known(used) = index.numbers(&operand.written)
                            && used.iter().any(|number| known.contains(number))
                        {
                            users.push(format!(
                                "- {} ({})",
                                block.object,
                                place(source, operand.statement)
                            ));
                        }
                    }
                }
            }
            if users.is_empty() {
                continue;
            }
            lines.push(heading.to_owned());
            let more = users.len().saturating_sub(MAXIMUM_HOVER_LINES);
            users.truncate(MAXIMUM_HOVER_LINES);
            lines.extend(users);
            if more > 0 {
                lines.push(format!("- and {more} more"));
            }
        }
        Some(json!({
            "contents": { "kind": "markdown", "value": lines.join("\n\n") },
            "range": lsp_range(&document.source, range),
        }))
    }

    fn area_number_at(
        &self,
        document: &OpenDocument,
        offset: ByteOffset,
    ) -> Option<(i32, ByteRange)> {
        let (_, written, range) = mention_at(document, offset)?;
        if !number_token_at(document, range) {
            return None;
        }
        let number =
            rms_analysis::actor_areas::area_numbers(&written, &AreaDefinitions::new()).single()?;
        Some((number, range))
    }

    fn area_occurrences<'s>(
        &self,
        scope: &'s AreaScope<'_>,
        number: i32,
    ) -> Vec<(usize, AreaRole, ByteRange, &'s str)> {
        let index = scope.index();
        let mut found = Vec::new();
        for (source, (_, candidate)) in scope.documents.iter().enumerate() {
            for (role, operand) in candidate.facts().actor_areas.mentions() {
                if let AreaNumbers::Known(numbers) = index.numbers(&operand.written)
                    && numbers.contains(&number)
                {
                    found.push((source, role, operand.range, operand.written.as_str()));
                }
            }
        }
        found
    }

    pub(crate) fn actor_area_definition(
        &self,
        uri: &str,
        document: &OpenDocument,
        offset: ByteOffset,
    ) -> Option<Value> {
        let (number, _) = self.area_number_at(document, offset)?;
        let scope = self.area_scope(uri, document);
        let locations = self
            .area_occurrences(&scope, number)
            .into_iter()
            .filter(|(_, role, _, _)| role.paints())
            .filter_map(|(source, _, range, _)| {
                let (candidate_uri, candidate) = &scope.documents[source];
                Some(json!({ "uri": candidate_uri, "range": lsp_range(&candidate.source, range)? }))
            })
            .collect::<Vec<_>>();
        Some(if locations.is_empty() {
            Value::Null
        } else {
            Value::Array(locations)
        })
    }

    pub(crate) fn actor_area_references(
        &self,
        uri: &str,
        document: &OpenDocument,
        offset: ByteOffset,
        declarations: bool,
    ) -> Option<Value> {
        let (number, _) = self.area_number_at(document, offset)?;
        let scope = self.area_scope(uri, document);
        Some(Value::Array(
            self.area_occurrences(&scope, number)
                .into_iter()
                .filter(|(_, role, _, _)| declarations || !role.paints())
                .filter_map(|(source, _, range, _)| {
                    let (candidate_uri, candidate) = &scope.documents[source];
                    Some(json!({ "uri": candidate_uri, "range": lsp_range(&candidate.source, range)? }))
                })
                .collect(),
        ))
    }

    pub(crate) fn actor_area_highlights(
        &self,
        uri: &str,
        document: &OpenDocument,
        offset: ByteOffset,
    ) -> Option<Value> {
        let (number, _) = self.area_number_at(document, offset)?;
        let scope = self.area_scope(uri, document);
        Some(Value::Array(
            self.area_occurrences(&scope, number)
                .into_iter()
                .filter(|(source, _, _, _)| *source == 0)
                .filter_map(|(_, role, range, _)| {
                    Some(json!({
                        "range": lsp_range(&document.source, range)?,
                        "kind": if role.paints() { 3 } else { 2 },
                    }))
                })
                .collect(),
        ))
    }

    pub(crate) fn actor_area_rename_plan<'a>(
        &'a self,
        uri: &str,
        document: &'a OpenDocument,
        offset: ByteOffset,
    ) -> Option<Result<AreaRename<'a>, String>> {
        let (number, range) = self.area_number_at(document, offset)?;
        Some(self.area_rename_plan(uri, document, number, range))
    }

    fn area_rename_plan<'a>(
        &'a self,
        uri: &str,
        document: &'a OpenDocument,
        number: i32,
        range: ByteRange,
    ) -> Result<AreaRename<'a>, String> {
        if self.include_closure_documents(uri).is_none() {
            return Err(format!(
                "Actor area {number} may also be used in a file this script includes that cannot be read."
            ));
        }
        let scope = self.area_scope(uri, document);
        let index = scope.index();
        for (_, candidate) in &scope.documents {
            for (_, operand) in candidate.facts().actor_areas.mentions() {
                if index.numbers(&operand.written) == AreaNumbers::Unknown {
                    return Err(format!(
                        "'{}' may stand for actor area {number}, so it cannot be renamed.",
                        operand.written
                    ));
                }
            }
        }
        let mut files = Vec::<(String, &'a OpenDocument, Vec<ByteRange>)>::new();
        for (source, _, found, written) in self.area_occurrences(&scope, number) {
            let (candidate_uri, candidate) = &scope.documents[source];
            if rms_analysis::actor_areas::area_numbers(written, &AreaDefinitions::new()).single()
                != Some(number)
            {
                return Err(format!(
                    "Actor area {number} is also written as '{written}'; rename that constant instead."
                ));
            }
            if source != 0 {
                if self.is_game_source(candidate_uri) {
                    return Err(format!(
                        "Actor area {number} is also used in {}, a game file, so it cannot be renamed.",
                        include_file_name(candidate_uri)
                    ));
                }
                if !self.documents.contains_key(candidate_uri.as_str()) {
                    return Err(format!(
                        "Actor area {number} is also used in {}, which is not open; open it to rename there too.",
                        include_file_name(candidate_uri)
                    ));
                }
            }
            match files.iter_mut().find(|(file, _, _)| file == candidate_uri) {
                Some((_, _, ranges)) => ranges.push(found),
                None => files.push((candidate_uri.clone(), *candidate, vec![found])),
            }
        }
        let used = index.used_numbers();
        Ok(AreaRename {
            number,
            range,
            files,
            used,
        })
    }

    pub(crate) fn actor_area_blocks(&self, params: &Value) -> RequestResult<Value> {
        let uri = text_document_uri(params)?;
        let document = self.document(uri)?;
        let blocks = &document.facts().actor_areas.blocks;
        let number = blocks
            .iter()
            .any(|block| block.actor_area.is_empty())
            .then(|| self.area_scope(uri, document).index().free_number());
        Ok(json!({
            "blocks": blocks
                .iter()
                .take(MAXIMUM_REPORTED_BLOCKS)
                .filter_map(|block| {
                    let range = lsp_range(
                        &document.source,
                        ByteRange {
                            start: block.head.start,
                            end: block.braces.end,
                        },
                    )?;
                    let assign = number
                        .filter(|_| block.actor_area.is_empty())
                        .and_then(|number| assign_json(document, block, number));
                    Some(json!({ "range": range, "assign": assign }))
                })
                .collect::<Vec<_>>(),
        }))
    }

    pub(crate) fn actor_area_avoid(&self, params: &Value) -> RequestResult<Value> {
        let (uri, position) = crate::request_position(params)?;
        let document = self.document(uri)?;
        let offset = crate::byte_offset(&document.source, position)?;
        let Some(block) = document.facts().actor_areas.block_at(offset) else {
            return Ok(json!({ "block": null }));
        };
        let path = rms_analysis::actor_areas::branch_path(&document.analysis, offset);
        let block_range = lsp_range(
            &document.source,
            ByteRange {
                start: block.head.start,
                end: block.braces.end,
            },
        )
        .ok_or_else(|| RequestError::invalid("block range is not representable in UTF-16"))?;
        let scope = self.area_scope(uri, document);
        let index = scope.index();
        let bytes = document.source.bytes();
        let removal = |statement: ByteRange| {
            lsp_range(&document.source, removal_range(bytes, statement))
                .map(|range| json!({ "range": range, "newText": "" }))
        };
        let mut avoided = BTreeMap::<i32, Vec<Value>>::new();
        let mut last_line = None::<ByteRange>;
        for operand in block.avoid.iter().filter(|operand| operand.path == path) {
            last_line = Some(operand.statement);
            if let Some(number) = index.numbers(&operand.written).single() {
                avoided
                    .entry(number)
                    .or_default()
                    .extend(removal(operand.statement));
            }
        }
        let all = block
            .avoid_all
            .iter()
            .filter(|line| line.path == path)
            .filter_map(|line| removal(line.range))
            .collect::<Vec<_>>();
        if let Some(line) = block
            .avoid_all
            .iter()
            .filter(|line| line.path == path)
            .map(|line| line.range)
            .max_by_key(|range| range.end)
            && last_line.is_none_or(|last| last.end < line.end)
        {
            last_line = Some(line);
        }
        let line_break = if bytes.windows(2).any(|pair| pair == b"\r\n") {
            "\r\n"
        } else {
            "\n"
        };
        let (at, prefix, suffix) = match last_line {
            Some(statement) => insertion_after(bytes, statement.end, statement.start, line_break),
            None if path == block.path => (
                block.insertion.offset,
                block.insertion.prefix.clone(),
                block.insertion.suffix.clone(),
            ),
            None => insertion_after(bytes, offset, offset, line_break),
        };
        let insert_range = lsp_range(&document.source, ByteRange { start: at, end: at })
            .ok_or_else(|| RequestError::invalid("insertion is not representable in UTF-16"))?;
        Ok(json!({
            "block": block_range,
            "avoided": avoided
                .into_iter()
                .take(MAXIMUM_REPORTED_BLOCKS)
                .map(|(number, remove)| json!({ "number": number, "remove": remove }))
                .collect::<Vec<_>>(),
            "all": { "remove": all },
            "insert": { "range": insert_range, "prefix": prefix, "suffix": suffix },
        }))
    }

    fn assign_edit(&self, uri: &str, document: &OpenDocument, offset: ByteOffset) -> Option<Value> {
        let block = document.facts().actor_areas.block_at(offset)?;
        if !block.actor_area.is_empty() {
            return None;
        }
        let number = self.area_scope(uri, document).index().free_number();
        assign_json(document, block, number)
    }

    pub(crate) fn assign_actor_area_action(
        &self,
        uri: &str,
        document: &OpenDocument,
        requested: ByteRange,
    ) -> Option<Value> {
        let assign = self.assign_edit(uri, document, requested.start)?;
        let mut changes = Map::new();
        changes.insert(uri.to_owned(), json!([assign["edit"].clone()]));
        Some(json!({
            "title": assign["title"],
            "kind": "quickfix",
            "isPreferred": false,
            "edit": { "changes": changes },
        }))
    }
}

const MAXIMUM_REPORTED_BLOCKS: usize = 4_096;

fn line_start(bytes: &[u8], offset: usize) -> usize {
    bytes[..offset]
        .iter()
        .rposition(|byte| *byte == b'\n')
        .map_or(0, |index| index + 1)
}

fn line_end(bytes: &[u8], offset: usize) -> usize {
    let end = bytes[offset..]
        .iter()
        .position(|byte| *byte == b'\n')
        .map_or(bytes.len(), |index| offset + index);
    if end > offset && bytes[end - 1] == b'\r' {
        end - 1
    } else {
        end
    }
}

fn blank(bytes: &[u8]) -> bool {
    bytes.iter().all(|byte| matches!(byte, b' ' | b'\t'))
}

fn removal_range(bytes: &[u8], statement: ByteRange) -> ByteRange {
    let start = statement.start.0 as usize;
    let end = (statement.end.0 as usize).min(bytes.len());
    let first = line_start(bytes, start);
    let last = line_end(bytes, end);
    if blank(&bytes[first..start]) && blank(&bytes[end..last]) {
        let mut next = last;
        if bytes.get(next) == Some(&b'\r') {
            next += 1;
        }
        if bytes.get(next) == Some(&b'\n') {
            return ByteRange {
                start: ByteOffset(first as u32),
                end: ByteOffset((next + 1) as u32),
            };
        }
        let before = if first >= 2 && &bytes[first - 2..first] == b"\r\n" {
            first - 2
        } else {
            first.saturating_sub(1)
        };
        return ByteRange {
            start: ByteOffset(before as u32),
            end: ByteOffset(last as u32),
        };
    }
    let trailing = bytes[end..last]
        .iter()
        .take_while(|byte| matches!(byte, b' ' | b'\t'))
        .count();
    if trailing > 0 && end + trailing < last {
        return ByteRange {
            start: statement.start,
            end: ByteOffset((end + trailing) as u32),
        };
    }
    let leading = bytes[first..start]
        .iter()
        .rev()
        .take_while(|byte| matches!(byte, b' ' | b'\t'))
        .count();
    ByteRange {
        start: ByteOffset((start - leading) as u32),
        end: ByteOffset((end + trailing) as u32),
    }
}

fn insertion_after(
    bytes: &[u8],
    end: ByteOffset,
    start: ByteOffset,
    line_break: &str,
) -> (ByteOffset, String, String) {
    let end = (end.0 as usize).min(bytes.len());
    let last = line_end(bytes, end);
    let first = line_start(bytes, (start.0 as usize).min(bytes.len()));
    let indentation = bytes[first..]
        .iter()
        .take_while(|byte| matches!(byte, b' ' | b'\t'))
        .count();
    let indentation = String::from_utf8_lossy(&bytes[first..first + indentation]).into_owned();
    if !blank(&bytes[end..last]) {
        return (ByteOffset(end as u32), " ".to_owned(), String::new());
    }
    let mut next = last;
    if bytes.get(next) == Some(&b'\r') {
        next += 1;
    }
    if bytes.get(next) == Some(&b'\n') {
        (
            ByteOffset((next + 1) as u32),
            indentation,
            line_break.to_owned(),
        )
    } else {
        (
            ByteOffset(last as u32),
            format!("{line_break}{indentation}"),
            String::new(),
        )
    }
}

fn assign_json(document: &OpenDocument, block: &ObjectBlock, number: i32) -> Option<Value> {
    let insertion = &block.insertion;
    let range = lsp_range(
        &document.source,
        ByteRange {
            start: insertion.offset,
            end: insertion.offset,
        },
    )?;
    Some(json!({
        "number": number,
        "title": format!("Assign actor area {number}"),
        "edit": {
            "range": range,
            "newText": format!("{}actor_area {number}{}", insertion.prefix, insertion.suffix),
        },
    }))
}

pub(crate) struct AreaRename<'a> {
    pub number: i32,
    pub range: ByteRange,
    pub files: Vec<(String, &'a OpenDocument, Vec<ByteRange>)>,
    pub used: BTreeSet<i32>,
}

impl AreaRename<'_> {
    pub(crate) fn edits(&self, new_name: &str) -> RequestResult<Value> {
        let new_number = new_name
            .parse::<i32>()
            .ok()
            .filter(|number| *number > 0 && number.to_string() == new_name)
            .ok_or_else(|| {
                RequestError::invalid("an actor area number is a whole number of 1 or more")
            })?;
        if new_number != self.number && self.used.contains(&new_number) {
            return Err(RequestError::unavailable(format!(
                "Actor area {new_number} is already used; choose another number."
            )));
        }
        let mut changes = Map::new();
        for (file_uri, file, ranges) in &self.files {
            let edits = ranges
                .iter()
                .map(|range| {
                    Ok(json!({
                        "range": lsp_range(&file.source, *range).ok_or_else(|| {
                            RequestError::invalid("rename range is not representable in UTF-16")
                        })?,
                        "newText": new_name,
                    }))
                })
                .collect::<RequestResult<Vec<_>>>()?;
            changes.insert(file_uri.clone(), Value::Array(edits));
        }
        Ok(json!({ "changes": changes }))
    }
}
