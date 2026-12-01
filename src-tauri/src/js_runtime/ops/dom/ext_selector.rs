// ============================================
// 扩展选择器 — Jsoup 扩展伪类 + 标准 CSS 统一 AST
// ============================================

use fancy_regex::Regex;
use scraper::{Element, ElementRef, Selector};

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Combinator {
    Descendant,
    Child,
    NextSibling,
    SubsequentSibling,
}

#[derive(Debug)]
pub enum SimpleSelector {
    Standard(Selector),
    Matches(Regex),
    MatchesOwn(Regex),
    Contains(String),
    ContainsOwn(String),
    MatchesWhole(Regex),
    MatchesWholeOwn(Regex),
    Has(Vec<SelectorAst>),
    ContainsData(String),
    AttrRegex(String, Regex),
    AttrNotEqual(String, String),
    Not(Vec<SelectorAst>),
}

impl SimpleSelector {
    fn matches(&self, el: &ElementRef<'_>) -> bool {
        match self {
            SimpleSelector::Standard(sel) => sel.matches(el),
            SimpleSelector::Matches(re) => re.is_match(&text_of(el)).unwrap_or(false),
            SimpleSelector::MatchesOwn(re) => re.is_match(&own_text_of(el)).unwrap_or(false),
            SimpleSelector::Contains(s) => text_of(el).contains(s),
            SimpleSelector::ContainsOwn(s) => own_text_of(el).contains(s),
            SimpleSelector::MatchesWhole(re) => {
                let t = text_of(el);
                re.find(&t)
                    .ok()
                    .flatten()
                    .map(|m| m.start() == 0 && m.end() == t.len())
                    .unwrap_or(false)
            }
            SimpleSelector::MatchesWholeOwn(re) => {
                let t = own_text_of(el);
                re.find(&t)
                    .ok()
                    .flatten()
                    .map(|m| m.start() == 0 && m.end() == t.len())
                    .unwrap_or(false)
            }
            SimpleSelector::Has(inner_asts) => inner_asts
                .iter()
                .any(|ast| !select_ast(ast, *el, false).is_empty()),
            SimpleSelector::ContainsData(s) => element_data(el).contains(s),
            SimpleSelector::AttrRegex(name, re) => el
                .value()
                .attr(name)
                .map(|v| re.is_match(v).unwrap_or(false))
                .unwrap_or(false),
            SimpleSelector::AttrNotEqual(name, val) => el
                .value()
                .attr(name)
                .map(|v| v != val)
                .unwrap_or(true),
            SimpleSelector::Not(inner_asts) => inner_asts
                .iter()
                .all(|ast| select_ast(ast, *el, true).is_empty()),
        }
    }
}

#[derive(Debug)]
pub struct CompoundSelector {
    pub combinator: Combinator,
    pub simples: Vec<SimpleSelector>,
}

#[derive(Debug)]
pub struct SelectorAst {
    pub compounds: Vec<CompoundSelector>,
}

pub fn compile_multi(css: &str) -> Result<Vec<SelectorAst>, String> {
    let trimmed = css.trim();
    if trimmed.is_empty() {
        return Ok(Vec::new());
    }
    let groups = split_top_level(trimmed, ',');
    let mut result = Vec::with_capacity(groups.len());
    for g in groups {
        let g = g.trim();
        if g.is_empty() {
            continue;
        }
        result.push(compile_single(g)?);
    }
    Ok(result)
}

fn compile_single(css: &str) -> Result<SelectorAst, String> {
    let mut p = Parser::new(css);
    let ast = p.parse_ast()?;
    p.expect_end()?;
    Ok(ast)
}

struct Parser<'a> {
    s: &'a str,
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> Parser<'a> {
    fn new(s: &'a str) -> Self {
        Self { s, bytes: s.as_bytes(), pos: 0 }
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    fn advance(&mut self) -> Option<u8> {
        let b = self.peek()?;
        self.pos += 1;
        Some(b)
    }

    fn skip_ws(&mut self) -> bool {
        let start = self.pos;
        while let Some(b) = self.peek() {
            if b == b' ' || b == b'\t' || b == b'\n' || b == b'\r' {
                self.pos += 1;
            } else {
                break;
            }
        }
        self.pos > start
    }

    fn expect_end(&self) -> Result<(), String> {
        if self.pos < self.bytes.len() {
            Err(format!("unexpected trailing input at {}: {:?}", self.pos, &self.s[self.pos..]))
        } else {
            Ok(())
        }
    }

    fn parse_ast(&mut self) -> Result<SelectorAst, String> {
        let mut compounds: Vec<CompoundSelector> = Vec::new();
        let mut first = true;
        loop {
            let had_ws = if first { false } else { self.skip_ws() };
            let combinator = if first {
                Combinator::Descendant
            } else {
                match self.peek() {
                    Some(b'>') => { self.advance(); self.skip_ws(); Combinator::Child }
                    Some(b'+') => { self.advance(); self.skip_ws(); Combinator::NextSibling }
                    Some(b'~') => { self.advance(); self.skip_ws(); Combinator::SubsequentSibling }
                    _ => {
                        if !had_ws && !compounds.is_empty() {
                            break;
                        }
                        Combinator::Descendant
                    }
                }
            };

            let simples = self.parse_compound()?;
            if simples.is_empty() {
                if first {
                    return Err("empty selector".to_string());
                } else {
                    break;
                }
            }
            compounds.push(CompoundSelector { combinator, simples });
            first = false;

            match self.peek() {
                Some(b'>') | Some(b'+') | Some(b'~') => continue,
                Some(b' ') | Some(b'\t') | Some(b'\n') | Some(b'\r') => continue,
                None | Some(b',') | Some(b')') => break,
                _ => break,
            }
        }
        Ok(SelectorAst { compounds })
    }

    fn parse_compound(&mut self) -> Result<Vec<SimpleSelector>, String> {
        let mut simples: Vec<SimpleSelector> = Vec::new();
        let mut std_buf = String::new();

        macro_rules! flush_std {
            () => {
                let s = std_buf.trim().to_string();
                std_buf.clear();
                if !s.is_empty() {
                    let sel = Selector::parse(&s)
                        .map_err(|e| format!("invalid standard css '{}': {:?}", s, e))?;
                    simples.push(SimpleSelector::Standard(sel));
                }
            };
        }

        loop {
            match self.peek() {
                None | Some(b'>') | Some(b'+') | Some(b'~') | Some(b',') | Some(b')') => break,
                Some(b' ') | Some(b'\t') | Some(b'\n') | Some(b'\r') => {
                    let save = self.pos;
                    self.skip_ws();
                    match self.peek() {
                        None | Some(b'>') | Some(b'+') | Some(b'~') | Some(b',') | Some(b')') => {
                            self.pos = save;
                            break;
                        }
                        _ => {
                            self.pos = save;
                            break;
                        }
                    }
                }
                Some(b'[') => {
                    let save = self.pos;
                    self.advance();
                    let attr_name_start = self.pos;
                    while let Some(b) = self.peek() {
                        if b.is_ascii_alphanumeric() || b == b'-' || b == b':' || b == b'_' {
                            self.advance();
                        } else {
                            break;
                        }
                    }
                    let attr_name = self.s[attr_name_start..self.pos].to_string();
                    let mut op = String::new();
                    if self.peek() == Some(b'~') || self.peek() == Some(b'!')
                        || self.peek() == Some(b'^') || self.peek() == Some(b'$')
                        || self.peek() == Some(b'*') || self.peek() == Some(b'|')
                    {
                        op.push(self.advance().unwrap() as char);
                        if self.peek() == Some(b'=') {
                            op.push(self.advance().unwrap() as char);
                        }
                    } else if self.peek() == Some(b'=') {
                        op.push(self.advance().unwrap() as char);
                    }
                    let val_start = self.pos;
                    let mut quote: Option<u8> = None;
                    let mut bracket_depth = 0usize;
                    while let Some(b) = self.peek() {
                        if let Some(q) = quote {
                            if b == q { quote = None; self.advance(); continue; }
                            if b == b'\\' { self.advance(); self.advance(); continue; }
                            self.advance();
                            continue;
                        }
                        if b == b'\'' || b == b'"' { quote = Some(b); self.advance(); continue; }
                        if b == b'[' { bracket_depth += 1; self.advance(); continue; }
                        if b == b']' {
                            if bracket_depth > 0 {
                                bracket_depth -= 1;
                                self.advance();
                                continue;
                            }
                            break;
                        }
                        self.advance();
                    }
                    let raw_val = self.s[val_start..self.pos].to_string();
                    let val = raw_val.trim_matches(|c| c == '\'' || c == '"').to_string();
                    if self.peek() == Some(b']') {
                        self.advance();
                    } else {
                        return Err(format!("unbalanced '[' at {}", save));
                    }
                    crate::js_runtime::ops::emit_log(
                        "info",
                        &format!("[parse_compound] attr_name={} op={} val={} raw_val={}", attr_name, op, val, raw_val),
                    );
                    if op == "~=" {
                        let re = Regex::new(&val).map_err(|e| format!("bad attr regex '{}': {}", val, e))?;
                        flush_std!();
                        simples.push(SimpleSelector::AttrRegex(attr_name, re));
                    } else if op == "!=" {
                        flush_std!();
                        simples.push(SimpleSelector::AttrNotEqual(attr_name, val));
                    } else {
                        std_buf.push('[');
                        std_buf.push_str(&attr_name);
                        std_buf.push_str(&op);
                        if val.contains(':') || val.contains('[') || val.contains(']') || val.contains(' ') || val.contains('(') || val.contains(')') {
                            std_buf.push('"');
                            std_buf.push_str(&val);
                            std_buf.push('"');
                        } else {
                            std_buf.push_str(&raw_val);
                        }
                        std_buf.push(']');
                        crate::js_runtime::ops::emit_log(
                            "info",
                            &format!("[parse_compound] std_buf={}", std_buf),
                        );
                    }
                }
                Some(b':') => {
                    let save = self.pos;
                    self.advance();
                    let Some(name) = self.read_ident() else {
                        std_buf.push(':');
                        continue;
                    };
                    if self.peek() != Some(b'(') {
                        std_buf.push(':');
                        std_buf.push_str(&name);
                        continue;
                    }
                    let Some(ext_kind) = ext_kind(&name) else {
                        std_buf.push(':');
                        std_buf.push_str(&name);
                        continue;
                    };
                    flush_std!();
                    let arg = self.read_paren_arg().map_err(|e| { self.pos = save; e })?;
                    let simple = build_ext_simple(ext_kind, &arg)?;
                    simples.push(simple);
                }
                _ => {
                    let b = self.advance().unwrap();
                    let ch_len = utf8_char_len(b);
                    std_buf.push_str(&self.s[self.pos - 1..self.pos - 1 + ch_len]);
                    self.pos = self.pos - 1 + ch_len;
                }
            }
        }
        flush_std!();
        Ok(simples)
    }

    fn read_ident(&mut self) -> Option<String> {
        let start = self.pos;
        let first = self.peek()?;
        if !(first.is_ascii_alphabetic() || first == b'-') {
            return None;
        }
        self.advance();
        while let Some(b) = self.peek() {
            if b.is_ascii_alphanumeric() || b == b'-' {
                self.advance();
            } else {
                break;
            }
        }
        Some(self.s[start..self.pos].to_string())
    }

    fn read_paren_arg(&mut self) -> Result<String, String> {
        if self.peek() != Some(b'(') {
            return Err(format!("expected '(' at {}", self.pos));
        }
        self.advance();
        let start = self.pos;
        let mut depth = 1usize;
        let mut in_single = false;
        let mut in_double = false;
        while let Some(b) = self.peek() {
            if in_single {
                if b == b'\\' { self.advance(); self.advance(); continue; }
                if b == b'\'' { in_single = false; }
                self.advance();
                continue;
            }
            if in_double {
                if b == b'\\' { self.advance(); self.advance(); continue; }
                if b == b'"' { in_double = false; }
                self.advance();
                continue;
            }
            match b {
                b'\'' => { in_single = true; self.advance(); }
                b'"' => { in_double = true; self.advance(); }
                b'(' => { depth += 1; self.advance(); }
                b')' => {
                    depth -= 1;
                    if depth == 0 {
                        let end = self.pos;
                        self.advance();
                        return Ok(self.s[start..end].to_string());
                    }
                    self.advance();
                }
                _ => { self.advance(); }
            }
        }
        Err(format!("unbalanced '(' at {}", start - 1))
    }
}

fn utf8_char_len(b: u8) -> usize {
    if b < 0x80 { 1 }
    else if b < 0xE0 { 2 }
    else if b < 0xF0 { 3 }
    else { 4 }
}

#[derive(Clone, Copy)]
enum ExtKind {
    Matches, MatchesOwn, Contains, ContainsOwn,
    MatchesWholeText, MatchesWholeOwnText, Has, ContainsData, Not,
}

fn ext_kind(name: &str) -> Option<ExtKind> {
    match name {
        "matches" => Some(ExtKind::Matches),
        "matchesOwn" => Some(ExtKind::MatchesOwn),
        "contains" => Some(ExtKind::Contains),
        "containsOwn" => Some(ExtKind::ContainsOwn),
        "matchesWholeText" => Some(ExtKind::MatchesWholeText),
        "matchesWholeOwnText" => Some(ExtKind::MatchesWholeOwnText),
        "has" => Some(ExtKind::Has),
        "containsData" => Some(ExtKind::ContainsData),
        "not" => Some(ExtKind::Not),
        _ => None,
    }
}

fn build_ext_simple(kind: ExtKind, arg: &str) -> Result<SimpleSelector, String> {
    match kind {
        ExtKind::Matches => Ok(SimpleSelector::Matches(
            Regex::new(arg).map_err(|e| format!("bad regex '{}': {}", arg, e))?,
        )),
        ExtKind::MatchesOwn => Ok(SimpleSelector::MatchesOwn(
            Regex::new(arg).map_err(|e| format!("bad regex '{}': {}", arg, e))?,
        )),
        ExtKind::Contains => Ok(SimpleSelector::Contains(arg.to_string())),
        ExtKind::ContainsOwn => Ok(SimpleSelector::ContainsOwn(arg.to_string())),
        ExtKind::MatchesWholeText => Ok(SimpleSelector::MatchesWhole(
            Regex::new(arg).map_err(|e| format!("bad regex '{}': {}", arg, e))?,
        )),
        ExtKind::MatchesWholeOwnText => Ok(SimpleSelector::MatchesWholeOwn(
            Regex::new(arg).map_err(|e| format!("bad regex '{}': {}", arg, e))?,
        )),
        ExtKind::Has => {
            let asts = compile_multi(arg)?;
            if asts.is_empty() {
                return Err(":has() requires non-empty selector".to_string());
            }
            Ok(SimpleSelector::Has(asts))
        }
        ExtKind::ContainsData => Ok(SimpleSelector::ContainsData(arg.to_string())),
        ExtKind::Not => {
            let asts = compile_multi(arg)?;
            if asts.is_empty() {
                return Err(":not() requires non-empty selector".to_string());
            }
            Ok(SimpleSelector::Not(asts))
        }
    }
}

pub fn select_in<'a>(root: ElementRef<'a>, ast: &SelectorAst) -> Vec<ElementRef<'a>> {
    select_ast(ast, root, true)
}

pub fn select_in_with_root<'a>(root: ElementRef<'a>, ast: &SelectorAst, include_root: bool) -> Vec<ElementRef<'a>> {
    select_ast(ast, root, include_root)
}

fn select_ast<'a>(ast: &SelectorAst, root: ElementRef<'a>, include_root: bool) -> Vec<ElementRef<'a>> {
    if ast.compounds.is_empty() {
        return Vec::new();
    }

    let mut current: Vec<ElementRef<'a>>;
    let rest_start: usize;

    if include_root {
        let first = &ast.compounds[0];
        let mut v = Vec::new();
        for el in root.descendants().filter_map(ElementRef::wrap) {
            if match_compound(&first.simples, &el) {
                v.push(el);
            }
        }
        current = v;
        rest_start = 1;
    } else {
        let first = &ast.compounds[0];
        let mut v = Vec::new();
        for el in root.descendants().filter_map(ElementRef::wrap) {
            if el.id() == root.id() {
                continue;
            }
            if match_compound(&first.simples, &el) {
                v.push(el);
            }
        }
        current = v;
        rest_start = 1;
    }

    for compound in ast.compounds.iter().skip(rest_start) {
        current = expand_and_match(compound, &current);
        if current.is_empty() {
            return Vec::new();
        }
    }

    current
}

fn expand_and_match<'a>(compound: &CompoundSelector, current: &[ElementRef<'a>]) -> Vec<ElementRef<'a>> {
    let mut out = Vec::new();
    for el in current {
        match compound.combinator {
            Combinator::Descendant => {
                for d in el.descendants().filter_map(ElementRef::wrap) {
                    if d.id() == el.id() {
                        continue;
                    }
                    if match_compound(&compound.simples, &d) {
                        out.push(d);
                    }
                }
            }
            Combinator::Child => {
                for c in el.children().filter_map(ElementRef::wrap) {
                    if match_compound(&compound.simples, &c) {
                        out.push(c);
                    }
                }
            }
            Combinator::NextSibling => {
                if let Some(n) = el.next_sibling_element() {
                    if match_compound(&compound.simples, &n) {
                        out.push(n);
                    }
                }
            }
            Combinator::SubsequentSibling => {
                for s in el.next_siblings().filter_map(ElementRef::wrap) {
                    if match_compound(&compound.simples, &s) {
                        out.push(s);
                    }
                }
            }
        }
    }
    let mut seen = std::collections::HashSet::new();
    out.retain(|e| seen.insert(e.id()));
    out
}

fn match_compound(simples: &[SimpleSelector], el: &ElementRef<'_>) -> bool {
    simples.iter().all(|s| s.matches(el))
}

fn normalize_text(raw: &str) -> String {
    raw.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn text_of(el: &ElementRef<'_>) -> String {
    normalize_text(&el.text().collect::<Vec<_>>().join(" "))
}

fn own_text_of(el: &ElementRef<'_>) -> String {
    let node_ref: &ego_tree::NodeRef<'_, scraper::Node> = el;
    let mut parts = Vec::new();
    for child in node_ref.children() {
        if let scraper::node::Node::Text(t) = child.value() {
            let normalized = normalize_text(&t.text);
            if !normalized.is_empty() {
                parts.push(normalized);
            }
        }
    }
    parts.join(" ")
}

fn element_data(el: &ElementRef<'_>) -> String {
    let mut out = String::new();
    for desc in el.descendants() {
        if let Some(t) = desc.value().as_text() {
            out.push_str(&t.text);
        }
        if let Some(c) = desc.value().as_comment() {
            out.push_str(c);
        }
    }
    out
}

fn split_top_level(s: &str, sep: char) -> Vec<&str> {
    let bytes = s.as_bytes();
    let mut out = Vec::new();
    let mut depth_paren = 0usize;
    let mut depth_bracket = 0usize;
    let mut depth_brace = 0usize;
    let mut in_single = false;
    let mut in_double = false;
    let mut last = 0usize;
    let sep_b = sep as u8;
    let mut i = 0usize;
    while i < bytes.len() {
        let b = bytes[i];
        if in_single {
            if b == b'\\' { i += 2; continue; }
            if b == b'\'' { in_single = false; }
            i += 1;
            continue;
        }
        if in_double {
            if b == b'\\' { i += 2; continue; }
            if b == b'"' { in_double = false; }
            i += 1;
            continue;
        }
        match b {
            b'\'' => in_single = true,
            b'"' => in_double = true,
            b'(' => depth_paren += 1,
            b')' => { if depth_paren > 0 { depth_paren -= 1; } }
            b'[' => depth_bracket += 1,
            b']' => { if depth_bracket > 0 { depth_bracket -= 1; } }
            b'{' => depth_brace += 1,
            b'}' => { if depth_brace > 0 { depth_brace -= 1; } }
            _ => {
                if b == sep_b && depth_paren == 0 && depth_bracket == 0 && depth_brace == 0 {
                    out.push(&s[last..i]);
                    last = i + 1;
                }
            }
        }
        i += 1;
    }
    out.push(&s[last..]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use scraper::Html;

    fn parse_html(s: &str) -> Html { Html::parse_fragment(s) }
    fn first_el(h: &Html) -> ElementRef<'_> { h.root_element() }

    fn select(css: &str, html: &Html) -> Vec<ElementRef<'_>> {
        let asts = compile_multi(css).expect("compile");
        let root = first_el(html);
        let mut out = Vec::new();
        for ast in &asts {
            for el in select_in(root, ast) {
                out.push(el);
            }
        }
        let mut seen = std::collections::HashSet::new();
        out.retain(|e| seen.insert(e.id()));
        out
    }

    #[test]
    fn test_has_multi_group() {
        let h = parse_html(r#"<div><p><span>x</span></p><p>y</p></div>"#);
        assert_eq!(select("p:has(span, b)", &h).len(), 1);
    }

    #[test]
    fn test_not_has_multi_group() {
        let h = parse_html(r#"<div><a href="/1"><span>x</span></a><a href="/2">y</a></div>"#);
        assert_eq!(select("a:not(:has(span), [href~=/1])", &h).len(), 1);
    }

    #[test]
    fn test_attr_value_with_colon() {
        let h = parse_html(r#"<div><a href="javascript:void(0)">1</a><a href="/ok">2</a></div>"#);
        assert_eq!(select("a[href^=javascript:]", &h).len(), 1);
    }
}
