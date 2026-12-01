// ============================================
// DOM 查询 — select_in_subtree / select_all / size / each_text
// ============================================

use deno_core::op2;
use ego_tree::NodeId;
use scraper::{ElementRef, Html};

use super::ext_selector::{compile_multi, select_in_with_root};
use super::handle::{current_exec_id, with_table};

/// 在子树内执行选择：从 root_id 开始，匹配 selector。
/// 对齐 Jsoup 语义：
/// - Element.select(css) 包含自身（include_root = true）
/// - Document.select(css) 不包含自身（include_root = false）
fn select_nodes(html: &Html, root_id: NodeId, asts: &[super::ext_selector::SelectorAst]) -> Vec<NodeId> {
    let root = match html.tree.get(root_id) {
        Some(n) => n,
        None => return Vec::new(),
    };
    let (root_el, include_root) = match ElementRef::wrap(root) {
        Some(e) => (e, true),
        None => match root.descendants().find_map(ElementRef::wrap) {
            Some(e) => (e, false),
            None => return Vec::new(),
        },
    };
    crate::js_runtime::ops::emit_log(
        "info",
        &format!(
            "[select_nodes] root_el={:?} include_root={} root_id={:?}",
            root_el.value().name(),
            include_root,
            root_id
        ),
    );
    let mut result: Vec<NodeId> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for ast in asts {
        for el in select_in_with_root(root_el, ast, include_root) {
            let id = el.id();
            if seen.insert(id) {
                result.push(id);
            }
        }
    }
    result
}

/// 在指定节点的子树内执行选择，返回匹配节点的 u32 列表。
#[op2]
#[serde]
pub fn op_jsoup_select_in_subtree(handle: u32, node: u32, #[string] css: String) -> Vec<u32> {
    let exec_id = current_exec_id();
    let asts = match compile_multi(&css) {
        Ok(a) => a,
        Err(e) => {
            crate::js_runtime::ops::emit_log(
                "warn",
                &format!("[select_in_subtree] compile_multi failed css=\"{}\" err={}", css, e),
            );
            return Vec::new();
        }
    };
    with_table(|t| {
        if !t.owns(handle, exec_id) {
            crate::js_runtime::ops::emit_log(
                "warn",
                &format!("[select_in_subtree] handle not owned handle={} exec_id={}", handle, exec_id),
            );
            return Vec::new();
        }
        let entry = match t.get_mut(handle) {
            Some(e) => e,
            None => {
                crate::js_runtime::ops::emit_log(
                    "warn",
                    &format!("[select_in_subtree] entry missing handle={}", handle),
                );
                return Vec::new();
            }
        };
        let root_id = match entry.decode_node(node) {
            Some(id) => id,
            None => {
                crate::js_runtime::ops::emit_log(
                    "warn",
                    &format!("[select_in_subtree] decode_node failed node={}", node),
                );
                return Vec::new();
            }
        };
        let ids = select_nodes(entry.html(), root_id, &asts);
        crate::js_runtime::ops::emit_log(
            "info",
            &format!(
                "[select_in_subtree] css=\"{}\" node={} ids.len={}",
                css.chars().take(80).collect::<String>(),
                node,
                ids.len()
            ),
        );
        ids.into_iter().map(|id| entry.encode_node(id)).collect()
    })
}

/// 在整个文档内执行选择（等价于文档根的子树选择）。
#[op2]
#[serde]
pub fn op_jsoup_select_all(handle: u32, #[string] css: String) -> Vec<u32> {
    let exec_id = current_exec_id();
    let asts = match compile_multi(&css) {
        Ok(a) => a,
        Err(e) => {
            crate::js_runtime::ops::emit_log(
                "warn",
                &format!("[select_all] compile_multi failed css=\"{}\" err={}", css, e),
            );
            return Vec::new();
        }
    };
    with_table(|t| {
        if !t.owns(handle, exec_id) {
            return Vec::new();
        }
        let entry = match t.get_mut(handle) {
            Some(e) => e,
            None => return Vec::new(),
        };
        let root_id = entry.html().tree.root().id();
        let ids = select_nodes(entry.html(), root_id, &asts);
        ids.into_iter().map(|id| entry.encode_node(id)).collect()
    })
}

/// 返回子树内匹配元素的数量。
#[op2(fast)]
pub fn op_jsoup_size(handle: u32, node: u32, #[string] css: String) -> u32 {
    let exec_id = current_exec_id();
    let asts = match compile_multi(&css) {
        Ok(a) => a,
        Err(_) => return 0,
    };
    with_table(|t| {
        if !t.owns(handle, exec_id) {
            return 0;
        }
        let entry = match t.get(handle) {
            Some(e) => e,
            None => return 0,
        };
        let root_id = match entry.decode_node(node) {
            Some(id) => id,
            None => return 0,
        };
        select_nodes(entry.html(), root_id, &asts).len() as u32
    })
}

/// 返回子树内匹配元素的文本列表（每个元素经过 Jsoup 归一化）。
#[op2]
#[serde]
pub fn op_jsoup_each_text(handle: u32, node: u32, #[string] css: String) -> Vec<String> {
    let exec_id = current_exec_id();
    let asts = match compile_multi(&css) {
        Ok(a) => a,
        Err(_) => return Vec::new(),
    };
    with_table(|t| {
        if !t.owns(handle, exec_id) {
            return Vec::new();
        }
        let entry = match t.get(handle) {
            Some(e) => e,
            None => return Vec::new(),
        };
        let root_id = match entry.decode_node(node) {
            Some(id) => id,
            None => return Vec::new(),
        };
        let ids = select_nodes(entry.html(), root_id, &asts);
        let html = entry.html();
        ids.into_iter()
            .map(|id| match html.tree.get(id).and_then(ElementRef::wrap) {
                Some(el) => extract_text(&el),
                None => String::new(),
            })
            .collect()
    })
}

fn extract_text(el: &ElementRef) -> String {
    let raw: String = el.text().collect::<Vec<_>>().join(" ");
    raw.split_whitespace().collect::<Vec<_>>().join(" ")
}
