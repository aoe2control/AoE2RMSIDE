use std::collections::{BTreeSet, VecDeque};

use rms_source::{ByteOffset, ByteRange, SourceText};
use serde_json::{Value, json};

use crate::{
    RequestResult, Server, include_file_name, include_syntax, lsp_range, text_document_uri,
};

const MAXIMUM_TODO_FILES: usize = 64;
const MAXIMUM_TODOS_PER_FILE: usize = 500;
const MAXIMUM_TODO_TEXT: usize = 500;

const MARKER: &[u8] = b"TODO:";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum CommentKind {
    Block,
    Line,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Todo {
    pub marker: ByteRange,
    pub text: String,
    pub removal: ByteRange,
}

pub(crate) fn comment_todos(
    source: &SourceText,
    comments: impl IntoIterator<Item = (ByteRange, CommentKind)>,
) -> Vec<Todo> {
    let bytes = source.bytes();
    let mut todos = Vec::new();
    for (comment, kind) in comments {
        let start = comment.start.0 as usize;
        let end = (comment.end.0 as usize).min(bytes.len());
        let Some(text) = bytes.get(start..end) else {
            continue;
        };
        let (open, close) = match kind {
            CommentKind::Block => {
                if !text.starts_with(b"/*") {
                    continue;
                }
                let close = if text.len() >= 4 && text.ends_with(b"*/") {
                    2
                } else {
                    0
                };
                (2, close)
            }
            CommentKind::Line => (if text.starts_with(b"//") { 2 } else { 1 }, 0),
        };
        let content = (start + open)..(end - close).max(start + open);
        let mut search = content.start;
        while let Some(found) = find(&bytes[search..content.end], MARKER) {
            let marker_start = search + found;
            let marker_end = marker_start + MARKER.len();
            search = marker_end;
            if marker_start > content.start && is_word_byte(bytes[marker_start - 1]) {
                continue;
            }
            let line_end = bytes[marker_end..content.end]
                .iter()
                .position(|byte| matches!(byte, b'\r' | b'\n'))
                .map_or(content.end, |offset| marker_end + offset);
            let raw = String::from_utf8_lossy(&bytes[marker_end..line_end]);
            let text = raw.trim();
            let text_end = marker_end + raw.trim_end().len();
            let removal = removal(bytes, marker_start, text_end, content.clone(), start..end);
            todos.push(Todo {
                marker: byte_range(marker_start, marker_end),
                text: text.chars().take(MAXIMUM_TODO_TEXT).collect(),
                removal: byte_range(removal.start, removal.end),
            });
            if todos.len() >= MAXIMUM_TODOS_PER_FILE {
                return todos;
            }
        }
    }
    todos
}

fn removal(
    bytes: &[u8],
    marker_start: usize,
    text_end: usize,
    content: std::ops::Range<usize>,
    comment: std::ops::Range<usize>,
) -> std::ops::Range<usize> {
    let blank = |range: std::ops::Range<usize>| {
        bytes[range]
            .iter()
            .all(|byte| matches!(byte, b' ' | b'\t' | b'\r' | b'\n'))
    };
    let mut start = blanks_before(bytes, marker_start, content.start);
    let mut end = text_end;
    if blank(content.start..start) && blank(end..content.end) {
        start = blanks_before(bytes, comment.start, 0);
        end = comment.end;
    }
    let line_start = bytes[..start]
        .iter()
        .rposition(|byte| *byte == b'\n')
        .map_or(0, |index| index + 1);
    let line_end = bytes[end..]
        .iter()
        .position(|byte| matches!(byte, b'\r' | b'\n'))
        .map_or(bytes.len(), |offset| end + offset);
    let only_blanks = |range: std::ops::Range<usize>| {
        bytes[range].iter().all(|byte| matches!(byte, b' ' | b'\t'))
    };
    if only_blanks(line_start..start) && only_blanks(end..line_end) {
        let newline = match bytes.get(line_end) {
            Some(b'\r') if bytes.get(line_end + 1) == Some(&b'\n') => 2,
            Some(b'\r' | b'\n') => 1,
            _ => 0,
        };
        if newline > 0 {
            return line_start..line_end + newline;
        }
        let before = if line_start >= 2 && bytes[line_start - 2] == b'\r' {
            2
        } else {
            usize::from(line_start >= 1)
        };
        return line_start - before..line_end;
    }
    start..end
}

fn blanks_before(bytes: &[u8], offset: usize, floor: usize) -> usize {
    let mut start = offset;
    while start > floor && matches!(bytes[start - 1], b' ' | b'\t') {
        start -= 1;
    }
    start
}

fn is_word_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_'
}

fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

fn byte_range(start: usize, end: usize) -> ByteRange {
    ByteRange {
        start: ByteOffset(start as u32),
        end: ByteOffset(end as u32),
    }
}

fn file_json(uri: &str, name: &str, read_only: bool, source: &SourceText, todos: &[Todo]) -> Value {
    json!({
        "uri": uri,
        "name": name,
        "readOnly": read_only,
        "todos": todos
            .iter()
            .filter_map(|todo| {
                Some(json!({
                    "text": todo.text,
                    "marker": lsp_range(source, todo.marker)?,
                    "removal": lsp_range(source, todo.removal)?,
                }))
            })
            .collect::<Vec<_>>(),
    })
}

fn rms_comments(tokens: &[rms_syntax::Token]) -> impl Iterator<Item = (ByteRange, CommentKind)> {
    tokens.iter().filter_map(|token| match token.kind {
        rms_syntax::TokenKind::BlockComment => Some((token.range, CommentKind::Block)),
        rms_syntax::TokenKind::LineComment => Some((token.range, CommentKind::Line)),
        _ => None,
    })
}

fn xs_comments(tokens: &[xs_syntax::Token]) -> impl Iterator<Item = (ByteRange, CommentKind)> {
    tokens.iter().filter_map(|token| match token.kind {
        xs_syntax::TokenKind::BlockComment => Some((token.range, CommentKind::Block)),
        xs_syntax::TokenKind::LineComment => Some((token.range, CommentKind::Line)),
        _ => None,
    })
}

impl Server {
    pub(crate) fn todos(&self, params: &Value) -> RequestResult<Value> {
        let uri = text_document_uri(params)?.to_owned();
        let mut files = Vec::new();
        if self.xs.documents.contains_key(&uri) {
            self.xs_todos(&uri, &mut files);
        } else {
            let document = self.document(&uri)?;
            let todos = comment_todos(
                &document.source,
                rms_comments(&document.analysis.cst.tokens),
            );
            files.push(file_json(
                &uri,
                include_file_name(&uri),
                false,
                &document.source,
                &todos,
            ));
            self.rms_include_todos(&uri, &mut files);
        }
        Ok(json!({ "files": files }))
    }

    fn rms_include_todos(&self, uri: &str, files: &mut Vec<Value>) {
        let documents = self.analysis_documents();
        let mut visited = BTreeSet::from([uri.to_owned()]);
        let mut queue = VecDeque::from([uri.to_owned()]);
        let mut xs_targets = Vec::new();
        while let Some(current) = queue.pop_front() {
            let Some(document) = documents
                .iter()
                .find(|(candidate, _)| *candidate == current)
                .map(|(_, document)| *document)
            else {
                continue;
            };
            for link in self.resolve_includes(&current, include_syntax(document)) {
                let Ok(target) = link.target else { continue };
                if visited.len() >= MAXIMUM_TODO_FILES || !visited.insert(target.clone()) {
                    continue;
                }
                if self.xs.file(&target).is_some() {
                    xs_targets.push((target, link.path));
                    continue;
                }
                if let Some((_, included)) = documents.iter().find(|(id, _)| *id == target) {
                    let todos = comment_todos(
                        &included.source,
                        rms_comments(&included.analysis.cst.tokens),
                    );
                    files.push(file_json(
                        &target,
                        include_file_name(&link.path),
                        self.is_game_source(&target),
                        &included.source,
                        &todos,
                    ));
                }
                queue.push_back(target);
            }
        }
        for (target, path) in xs_targets {
            if let Some(file) = self.xs.file(&target) {
                let todos = comment_todos(&file.source, xs_comments(&file.tree.tokens));
                files.push(file_json(
                    &target,
                    include_file_name(&path),
                    self.is_game_source(&target),
                    &file.source,
                    &todos,
                ));
            }
        }
    }

    fn xs_todos(&self, uri: &str, files: &mut Vec<Value>) {
        let Some(file) = self.xs.file(uri) else {
            return;
        };
        let todos = comment_todos(&file.source, xs_comments(&file.tree.tokens));
        files.push(file_json(
            uri,
            include_file_name(uri),
            false,
            &file.source,
            &todos,
        ));
        let context = self.xs_context();
        let Some((_, analysis)) = self.xs.analyze(uri, &context) else {
            return;
        };
        let mut visited = BTreeSet::from([uri.to_owned()]);
        let mut queue = VecDeque::from([uri.to_owned()]);
        while let Some(current) = queue.pop_front() {
            for link in analysis
                .includes
                .iter()
                .filter(|link| link.source_id.as_str() == current)
            {
                let Some(target) = link.target.as_ref().map(|id| id.as_str().to_owned()) else {
                    continue;
                };
                if visited.len() >= MAXIMUM_TODO_FILES || !visited.insert(target.clone()) {
                    continue;
                }
                if let Some(included) = self.xs.file(&target) {
                    let todos = comment_todos(&included.source, xs_comments(&included.tree.tokens));
                    files.push(file_json(
                        &target,
                        include_file_name(&target),
                        self.is_game_source(&target),
                        &included.source,
                        &todos,
                    ));
                }
                queue.push_back(target);
            }
        }
    }
}
