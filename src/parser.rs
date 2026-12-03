use std::collections::BTreeMap;

use crate::{Error, PlanNode, truncate_safe};

/// Maximum allowed input size in bytes (10 MiB).
pub const MAX_INPUT_BYTES: usize = 10 * 1024 * 1024;

/// Maximum recursion depth for `JSON` objects, arrays, and plan trees.
pub const MAX_PARSE_DEPTH: usize = 64;

/// Parsed representation of an `EXPLAIN` plan.
#[derive(Debug, Clone, PartialEq)]
pub struct ParsedPlan {
    /// Root operator node.
    pub root: PlanNode,
    /// Whether `ANALYZE` execution metrics were found.
    pub has_analyze: bool,
    /// Optional `SQL` query text embedded in the `JSON` plan.
    pub query_text: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
enum JsonVal {
    Null,
    Bool(bool),
    Number(f64),
    Str(String),
    Array(Vec<JsonVal>),
    Object(BTreeMap<String, JsonVal>),
}

impl JsonVal {
    fn as_object(&self) -> Option<&BTreeMap<String, Self>> {
        if let Self::Object(map) = self {
            Some(map)
        } else {
            None
        }
    }

    fn as_array(&self) -> Option<&[Self]> {
        if let Self::Array(arr) = self {
            Some(arr)
        } else {
            None
        }
    }

    fn as_str(&self) -> Option<&str> {
        if let Self::Str(s) = self {
            Some(s)
        } else {
            None
        }
    }

    fn as_f64(&self) -> Option<f64> {
        if let Self::Number(n) = self {
            Some(*n)
        } else {
            None
        }
    }
}

/// Parses a Postgres 14-17 `JSON` or text `EXPLAIN` plan.
///
/// # Errors
///
/// Returns [`Error`] if the input is blank, too large, exceeds [`MAX_PARSE_DEPTH`], or
/// cannot be parsed as a valid Postgres plan.
pub fn parse_plan(input: &str) -> Result<ParsedPlan, Error> {
    if input.len() > MAX_INPUT_BYTES {
        return Err(Error::InputTooLarge {
            size: input.len(),
            limit: MAX_INPUT_BYTES,
        });
    }
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Err(Error::Blank);
    }

    if trimmed.starts_with('[') || trimmed.starts_with('{') {
        parse_json_plan(trimmed)
    } else {
        parse_text_plan(input)
    }
}

fn parse_json_plan(trimmed: &str) -> Result<ParsedPlan, Error> {
    let mut parser = JsonParser::new(trimmed);
    let root_val = parser.parse_value(0)?;
    parser.skip_ws();
    if parser.pos < parser.bytes.len() {
        return Err(Error::InvalidPlan(
            "trailing characters after JSON document".to_string(),
        ));
    }

    let top_obj = match &root_val {
        JsonVal::Array(items) => items.first().and_then(JsonVal::as_object).ok_or_else(|| {
            Error::InvalidPlan("JSON array does not contain a plan object".to_string())
        })?,
        JsonVal::Object(obj) => obj,
        _ => {
            return Err(Error::InvalidPlan(
                "expected JSON array or object at root".to_string(),
            ));
        }
    };

    let plan_obj = top_obj
        .get("Plan")
        .and_then(JsonVal::as_object)
        .unwrap_or(top_obj);

    let query_text = top_obj
        .get("Query Text")
        .and_then(JsonVal::as_str)
        .map(ToString::to_string);

    let mut has_analyze = false;
    let mut root = build_json_node(plan_obj, 0, &mut has_analyze)?;
    compute_timings(&mut root);

    Ok(ParsedPlan {
        root,
        has_analyze,
        query_text,
    })
}

fn build_json_node(
    obj: &BTreeMap<String, JsonVal>,
    depth: usize,
    has_analyze: &mut bool,
) -> Result<PlanNode, Error> {
    if depth > MAX_PARSE_DEPTH {
        return Err(Error::DepthLimitExceeded {
            limit: MAX_PARSE_DEPTH,
        });
    }

    let node_type = obj
        .get("Node Type")
        .and_then(JsonVal::as_str)
        .ok_or_else(|| Error::InvalidPlan("missing 'Node Type' in plan object".to_string()))?
        .to_string();

    let relation_name = obj
        .get("Relation Name")
        .and_then(JsonVal::as_str)
        .map(ToString::to_string);
    let index_name = obj
        .get("Index Name")
        .and_then(JsonVal::as_str)
        .map(ToString::to_string);
    let startup_cost = obj
        .get("Startup Cost")
        .and_then(JsonVal::as_f64)
        .unwrap_or(0.0);
    let total_cost = obj
        .get("Total Cost")
        .and_then(JsonVal::as_f64)
        .unwrap_or(0.0);
    let plan_rows = obj
        .get("Plan Rows")
        .and_then(JsonVal::as_f64)
        .unwrap_or(0.0);

    let actual_rows = obj.get("Actual Rows").and_then(JsonVal::as_f64);
    let actual_loops = obj.get("Actual Loops").and_then(JsonVal::as_f64);
    let actual_total_time_ms = obj.get("Actual Total Time").and_then(JsonVal::as_f64);

    if actual_rows.is_some() || actual_total_time_ms.is_some() {
        *has_analyze = true;
    }

    let filter = obj
        .get("Filter")
        .and_then(JsonVal::as_str)
        .map(ToString::to_string);
    let rows_removed_by_filter = obj.get("Rows Removed by Filter").and_then(JsonVal::as_f64);
    let sort_method = obj
        .get("Sort Method")
        .and_then(JsonVal::as_str)
        .map(ToString::to_string);
    let sort_space_type = obj
        .get("Sort Space Type")
        .and_then(JsonVal::as_str)
        .map(ToString::to_string);

    let mut children = Vec::new();
    if let Some(plans) = obj.get("Plans").and_then(JsonVal::as_array) {
        for child_val in plans {
            let child_obj = child_val.as_object().ok_or_else(|| {
                Error::InvalidPlan("child entry in 'Plans' is not an object".to_string())
            })?;
            children.push(build_json_node(child_obj, depth + 1, has_analyze)?);
        }
    }

    Ok(PlanNode {
        node_type,
        relation_name,
        index_name,
        line: 1,
        startup_cost,
        total_cost,
        plan_rows,
        actual_rows,
        actual_loops,
        actual_total_time_ms,
        inclusive_time_ms: 0.0,
        self_time_ms: 0.0,
        filter,
        rows_removed_by_filter,
        sort_method,
        sort_space_type,
        children,
    })
}

fn compute_timings(node: &mut PlanNode) {
    let mut children_sum = 0.0;
    for child in &mut node.children {
        compute_timings(child);
        children_sum += child.inclusive_time_ms;
    }
    let loops = node.actual_loops.unwrap_or(1.0).max(1.0);
    let inclusive = node.actual_total_time_ms.unwrap_or(0.0) * loops;
    node.inclusive_time_ms = inclusive;
    node.self_time_ms = (inclusive - children_sum).max(0.0);
}

#[derive(Debug)]
struct FlatTextNode {
    indent: usize,
    node: PlanNode,
}

fn parse_text_plan(input: &str) -> Result<ParsedPlan, Error> {
    let mut stack: Vec<FlatTextNode> = Vec::new();
    let mut has_analyze = false;

    for (idx, raw_line) in input.lines().enumerate() {
        let line_no = idx + 1;
        let trimmed = raw_line.trim();
        if trimmed.is_empty()
            || trimmed.starts_with("QUERY PLAN")
            || trimmed.chars().all(|c| c == '-')
            || trimmed.starts_with("Planning Time:")
            || trimmed.starts_with("Execution Time:")
            || trimmed.starts_with("Trigger ")
            || trimmed.starts_with("JIT:")
            || trimmed.starts_with("Settings:")
        {
            continue;
        }

        let indent = raw_line.len() - raw_line.trim_start().len();
        let content = trimmed.strip_prefix("->").map_or(trimmed, str::trim);

        if content.contains("(cost=") {
            let parsed_node = parse_text_header_line(content, line_no, &mut has_analyze)?;
            fold_completed_nodes(&mut stack, indent)?;
            if stack.len() >= MAX_PARSE_DEPTH {
                return Err(Error::DepthLimitExceeded {
                    limit: MAX_PARSE_DEPTH,
                });
            }
            stack.push(FlatTextNode {
                indent,
                node: parsed_node,
            });
        } else if let Some(last) = stack.last_mut() {
            apply_text_property_line(&mut last.node, content);
        }
    }

    fold_completed_nodes(&mut stack, 0)?;
    if stack.len() != 1 {
        return Err(Error::InvalidPlan(
            "no recognizable Postgres EXPLAIN plan nodes found".to_string(),
        ));
    }
    let mut root = stack.pop().map(|f| f.node).ok_or_else(|| {
        Error::InvalidPlan("no recognizable Postgres EXPLAIN plan nodes found".to_string())
    })?;
    compute_timings(&mut root);

    Ok(ParsedPlan {
        root,
        has_analyze,
        query_text: None,
    })
}

fn fold_completed_nodes(stack: &mut Vec<FlatTextNode>, target_indent: usize) -> Result<(), Error> {
    while stack.len() > 1 {
        let last_indent = stack.last().map_or(0, |n| n.indent);
        if last_indent >= target_indent && target_indent > 0 {
            let child = stack
                .pop()
                .ok_or_else(|| Error::InvalidPlan("invalid plan tree".to_string()))?;
            if let Some(parent) = stack.last_mut() {
                parent.node.children.push(child.node);
            }
        } else if target_indent == 0 {
            let child = stack
                .pop()
                .ok_or_else(|| Error::InvalidPlan("invalid plan tree".to_string()))?;
            if let Some(parent) = stack.last_mut() {
                parent.node.children.push(child.node);
            }
        } else {
            break;
        }
    }
    Ok(())
}

fn parse_text_header_line(
    content: &str,
    line_no: usize,
    has_analyze: &mut bool,
) -> Result<PlanNode, Error> {
    let cost_pos = content
        .find("(cost=")
        .ok_or_else(|| Error::InvalidPlan(format!("missing cost block on line {line_no}")))?;
    let head = content[..cost_pos].trim();
    let (node_type, relation_name, index_name) = parse_operator_head(head);

    let rest = &content[cost_pos..];
    let (startup_cost, total_cost, plan_rows) = parse_cost_section(rest)?;

    let (actual_total_time_ms, actual_rows, actual_loops) =
        if let Some(act_pos) = rest.find("(actual time=") {
            *has_analyze = true;
            parse_actual_section(&rest[act_pos..])
        } else {
            (None, None, None)
        };

    Ok(PlanNode {
        node_type,
        relation_name,
        index_name,
        line: line_no,
        startup_cost,
        total_cost,
        plan_rows,
        actual_rows,
        actual_loops,
        actual_total_time_ms,
        inclusive_time_ms: 0.0,
        self_time_ms: 0.0,
        filter: None,
        rows_removed_by_filter: None,
        sort_method: None,
        sort_space_type: None,
        children: Vec::new(),
    })
}

fn parse_operator_head(head: &str) -> (String, Option<String>, Option<String>) {
    if let Some((op, after_using)) = head.split_once(" using ") {
        if let Some((idx, after_on)) = after_using.split_once(" on ") {
            let rel = after_on.split_whitespace().next().map(ToString::to_string);
            return (op.trim().to_string(), rel, Some(idx.trim().to_string()));
        }
        return (
            op.trim().to_string(),
            None,
            Some(after_using.trim().to_string()),
        );
    }
    if let Some((op, after_on)) = head.split_once(" on ") {
        let rel = after_on.split_whitespace().next().map(ToString::to_string);
        return (op.trim().to_string(), rel, None);
    }
    (head.to_string(), None, None)
}

fn parse_cost_section(rest: &str) -> Result<(f64, f64, f64), Error> {
    let end = rest
        .find(')')
        .ok_or_else(|| Error::InvalidPlan("unclosed cost parenthesis".to_string()))?;
    let inner = &rest[1..end];
    let mut startup = 0.0;
    let mut total = 0.0;
    let mut rows = 0.0;
    for token in inner.split_whitespace() {
        if let Some(c) = token.strip_prefix("cost=") {
            if let Some((s, t)) = c.split_once("..") {
                startup = s.parse::<f64>().unwrap_or(0.0);
                total = t.parse::<f64>().unwrap_or(0.0);
            }
        } else if let Some(r) = token.strip_prefix("rows=") {
            rows = r.parse::<f64>().unwrap_or(0.0);
        }
    }
    Ok((startup, total, rows))
}

fn parse_actual_section(rest: &str) -> (Option<f64>, Option<f64>, Option<f64>) {
    let Some(end) = rest.find(')') else {
        return (None, None, None);
    };
    let inner = &rest[1..end];
    let mut total_time = None;
    let mut rows = None;
    let mut loops = None;
    for token in inner.split_whitespace() {
        if let Some(t) = token.strip_prefix("time=") {
            if let Some((_, tot)) = t.split_once("..") {
                total_time = tot.parse::<f64>().ok();
            }
        } else if let Some(r) = token.strip_prefix("rows=") {
            rows = r.parse::<f64>().ok();
        } else if let Some(l) = token.strip_prefix("loops=") {
            loops = l.parse::<f64>().ok();
        }
    }
    (total_time, rows, loops)
}

fn apply_text_property_line(node: &mut PlanNode, content: &str) {
    if let Some(f) = content.strip_prefix("Filter:") {
        node.filter = Some(f.trim().to_string());
    } else if let Some(r) = content.strip_prefix("Rows Removed by Filter:") {
        node.rows_removed_by_filter = r.trim().parse::<f64>().ok();
    } else if let Some(sm) = content.strip_prefix("Sort Method:") {
        let trimmed = sm.trim();
        node.sort_method = Some(trimmed.to_string());
        if trimmed.to_ascii_lowercase().contains("disk:") {
            node.sort_space_type = Some("Disk".to_string());
        }
    }
}

struct JsonParser<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> JsonParser<'a> {
    const fn new(input: &'a str) -> Self {
        Self {
            bytes: input.as_bytes(),
            pos: 0,
        }
    }

    fn skip_ws(&mut self) {
        while self.pos < self.bytes.len() {
            match self.bytes[self.pos] {
                b' ' | b'\t' | b'\r' | b'\n' => self.pos += 1,
                _ => break,
            }
        }
    }

    fn parse_value(&mut self, depth: usize) -> Result<JsonVal, Error> {
        if depth > MAX_PARSE_DEPTH {
            return Err(Error::DepthLimitExceeded {
                limit: MAX_PARSE_DEPTH,
            });
        }
        self.skip_ws();
        let Some(&b) = self.bytes.get(self.pos) else {
            return Err(Error::InvalidPlan("unexpected end of JSON".to_string()));
        };
        match b {
            b'{' => self.parse_object(depth + 1),
            b'[' => self.parse_array(depth + 1),
            b'"' => self.parse_string().map(JsonVal::Str),
            b't' | b'f' => self.parse_bool(),
            b'n' => self.parse_null(),
            b'-' | b'0'..=b'9' => self.parse_number(),
            other => Err(Error::InvalidPlan(format!(
                "unexpected byte '{}' at offset {}",
                char::from(other),
                self.pos
            ))),
        }
    }

    fn parse_object(&mut self, depth: usize) -> Result<JsonVal, Error> {
        self.pos += 1;
        self.skip_ws();
        let mut map = BTreeMap::new();
        if self.bytes.get(self.pos) == Some(&b'}') {
            self.pos += 1;
            return Ok(JsonVal::Object(map));
        }
        loop {
            self.skip_ws();
            if self.bytes.get(self.pos) != Some(&b'"') {
                return Err(Error::InvalidPlan(
                    "expected string key in JSON object".to_string(),
                ));
            }
            let key = self.parse_string()?;
            self.skip_ws();
            if self.bytes.get(self.pos) != Some(&b':') {
                return Err(Error::InvalidPlan(
                    "expected ':' after key in JSON object".to_string(),
                ));
            }
            self.pos += 1;
            let val = self.parse_value(depth)?;
            map.insert(key, val);
            self.skip_ws();
            match self.bytes.get(self.pos) {
                Some(b',') => self.pos += 1,
                Some(b'}') => {
                    self.pos += 1;
                    return Ok(JsonVal::Object(map));
                }
                _ => {
                    return Err(Error::InvalidPlan(
                        "expected ',' or '}' in JSON object".to_string(),
                    ));
                }
            }
        }
    }

    fn parse_array(&mut self, depth: usize) -> Result<JsonVal, Error> {
        self.pos += 1;
        self.skip_ws();
        let mut items = Vec::new();
        if self.bytes.get(self.pos) == Some(&b']') {
            self.pos += 1;
            return Ok(JsonVal::Array(items));
        }
        loop {
            let val = self.parse_value(depth)?;
            items.push(val);
            self.skip_ws();
            match self.bytes.get(self.pos) {
                Some(b',') => self.pos += 1,
                Some(b']') => {
                    self.pos += 1;
                    return Ok(JsonVal::Array(items));
                }
                _ => {
                    return Err(Error::InvalidPlan(
                        "expected ',' or ']' in JSON array".to_string(),
                    ));
                }
            }
        }
    }

    fn parse_string(&mut self) -> Result<String, Error> {
        self.pos += 1;
        let mut out = String::new();
        while self.pos < self.bytes.len() {
            let b = self.bytes[self.pos];
            self.pos += 1;
            match b {
                b'"' => return Ok(out),
                b'\\' => {
                    let Some(&esc) = self.bytes.get(self.pos) else {
                        return Err(Error::InvalidPlan("unterminated escape".to_string()));
                    };
                    self.pos += 1;
                    match esc {
                        b'"' => out.push('"'),
                        b'\\' => out.push('\\'),
                        b'/' => out.push('/'),
                        b'b' => out.push('\u{0008}'),
                        b'f' => out.push('\u{000c}'),
                        b'n' => out.push('\n'),
                        b'r' => out.push('\r'),
                        b't' => out.push('\t'),
                        b'u' => {
                            if self.pos + 4 > self.bytes.len() {
                                return Err(Error::InvalidPlan("short unicode escape".to_string()));
                            }
                            let hex = std::str::from_utf8(&self.bytes[self.pos..self.pos + 4])
                                .map_err(|_| {
                                    Error::InvalidPlan("invalid unicode hex".to_string())
                                })?;
                            let code = u32::from_str_radix(hex, 16).map_err(|_| {
                                Error::InvalidPlan("invalid unicode hex digits".to_string())
                            })?;
                            self.pos += 4;
                            if let Some(ch) = char::from_u32(code) {
                                out.push(ch);
                            }
                        }
                        _ => {
                            return Err(Error::InvalidPlan("invalid escape sequence".to_string()));
                        }
                    }
                }
                other if other < 0x20 => {
                    return Err(Error::InvalidPlan(
                        "unescaped control character in JSON string".to_string(),
                    ));
                }
                _ => {
                    self.pos -= 1;
                    let rest = std::str::from_utf8(&self.bytes[self.pos..])
                        .map_err(|_| Error::InvalidPlan("invalid UTF-8 in JSON".to_string()))?;
                    let ch = rest
                        .chars()
                        .next()
                        .ok_or_else(|| Error::InvalidPlan("unexpected EOF".to_string()))?;
                    self.pos += ch.len_utf8();
                    out.push(ch);
                }
            }
        }
        Err(Error::InvalidPlan("unterminated JSON string".to_string()))
    }

    fn parse_bool(&mut self) -> Result<JsonVal, Error> {
        if self.bytes[self.pos..].starts_with(b"true") {
            self.pos += 4;
            Ok(JsonVal::Bool(true))
        } else if self.bytes[self.pos..].starts_with(b"false") {
            self.pos += 5;
            Ok(JsonVal::Bool(false))
        } else {
            Err(Error::InvalidPlan("invalid boolean literal".to_string()))
        }
    }

    fn parse_null(&mut self) -> Result<JsonVal, Error> {
        if self.bytes[self.pos..].starts_with(b"null") {
            self.pos += 4;
            Ok(JsonVal::Null)
        } else {
            Err(Error::InvalidPlan("invalid null literal".to_string()))
        }
    }

    fn parse_number(&mut self) -> Result<JsonVal, Error> {
        let start = self.pos;
        while self.pos < self.bytes.len() {
            match self.bytes[self.pos] {
                b'0'..=b'9' | b'-' | b'+' | b'.' | b'e' | b'E' => self.pos += 1,
                _ => break,
            }
        }
        let raw = std::str::from_utf8(&self.bytes[start..self.pos])
            .map_err(|_| Error::InvalidPlan("invalid number encoding".to_string()))?;
        let num = raw
            .parse::<f64>()
            .map_err(|_| Error::InvalidPlan(format!("invalid number '{}'", truncate_safe(raw))))?;
        Ok(JsonVal::Number(num))
    }
}
