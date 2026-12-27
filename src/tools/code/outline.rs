use tree_sitter::{Node, Parser, TreeCursor};

use super::lang::SourceLang;
use crate::tools::traits::ToolError;

#[derive(Debug, Clone)]
pub struct OutlineEntry {
    pub kind: String,
    pub name: String,
    pub start_line: usize,
    pub end_line: usize,
}

pub fn file_outline(source: &str, lang: SourceLang) -> Result<Vec<OutlineEntry>, ToolError> {
    let mut parser = Parser::new();
    parser
        .set_language(&lang.tree_sitter())
        .map_err(|e| ToolError::msg(format!("tree-sitter language: {e}")))?;

    let tree = parser
        .parse(source, None)
        .ok_or_else(|| ToolError::msg("tree-sitter failed to parse source"))?;

    let kinds = lang.definition_kinds();
    let mut out = Vec::new();
    let mut cursor = tree.root_node().walk();
    collect_defs(&mut cursor, source, lang, kinds, &mut out, 0);
    Ok(out)
}

fn collect_defs(
    cursor: &mut TreeCursor,
    source: &str,
    lang: SourceLang,
    kinds: &[&str],
    out: &mut Vec<OutlineEntry>,
    depth: usize,
) {
    if depth > 64 || out.len() >= 400 {
        return;
    }

    loop {
        let node = cursor.node();
        let kind = node.kind();

        if kinds.iter().any(|k| *k == kind) {
            if let Some(entry) = entry_from_node(node, source, lang) {
                out.push(entry);
            }

            if cursor.goto_first_child() {
                collect_defs(cursor, source, lang, kinds, out, depth + 1);
                cursor.goto_parent();
            }
        } else if depth == 0 {

            if should_descend(kind) && cursor.goto_first_child() {
                collect_defs(cursor, source, lang, kinds, out, depth + 1);
                cursor.goto_parent();
            }
        } else if should_descend(kind) && cursor.goto_first_child() {
            collect_defs(cursor, source, lang, kinds, out, depth + 1);
            cursor.goto_parent();
        }

        if !cursor.goto_next_sibling() {
            break;
        }
    }
}

fn should_descend(kind: &str) -> bool {
    matches!(
        kind,
        "source_file"
            | "module"
            | "program"
            | "declaration_list"
            | "class_body"
            | "impl_item"
            | "mod_item"
            | "export_statement"
            | "decorated_definition"
            | "block"
            | "statement_block"
            | "class_declaration"
            | "internal_module"
            | "interface_declaration"
            | "abstract_class_declaration"
    ) || kind.ends_with("_statement")
        || kind.ends_with("_item")
}

fn entry_from_node(node: Node, source: &str, lang: SourceLang) -> Option<OutlineEntry> {
    let kind = human_kind(node.kind(), lang);
    let name = resolve_name(node, source, lang)?;
    Some(OutlineEntry {
        kind: kind.into(),
        name,
        start_line: node.start_position().row + 1,
        end_line: node.end_position().row + 1,
    })
}

fn human_kind(kind: &str, lang: SourceLang) -> &'static str {
    match (lang, kind) {
        (_, "function_item" | "function_definition" | "function_declaration") => "fn",
        (_, "generator_function_declaration") => "fn*",
        (_, "method_definition" | "method_declaration") => "method",
        (_, "struct_item") => "struct",
        (_, "enum_item") => "enum",
        (_, "trait_item") => "trait",
        (_, "impl_item") => "impl",
        (_, "mod_item" | "module") => "mod",
        (_, "type_item" | "type_declaration") => "type",
        (_, "const_item" | "const_declaration") => "const",
        (_, "static_item") => "static",
        (_, "macro_definition") => "macro",
        (_, "class_definition" | "class_declaration") => "class",
        (_, "decorated_definition") => "def",
        (_, "export_statement") => "export",
        (_, "lexical_declaration" | "variable_declaration" | "var_declaration") => "var",
        _ => "symbol",
    }
}

fn resolve_name(node: Node, source: &str, lang: SourceLang) -> Option<String> {
    if let Some(name_node) = node.child_by_field_name("name") {
        return Some(slice(source, name_node));
    }


    if lang == SourceLang::Rust && node.kind() == "impl_item" {
        if let Some(ty) = node.child_by_field_name("type") {
            return Some(format!("impl {}", slice(source, ty).trim()));
        }
    }


    if lang == SourceLang::Python && node.kind() == "decorated_definition" {
        let mut c = node.walk();
        if c.goto_first_child() {
            loop {
                let child = c.node();
                if matches!(child.kind(), "function_definition" | "class_definition") {
                    return resolve_name(child, source, lang);
                }
                if !c.goto_next_sibling() {
                    break;
                }
            }
        }
    }


    if matches!(
        lang,
        SourceLang::JavaScript | SourceLang::TypeScript | SourceLang::Tsx
    ) && node.kind() == "export_statement"
    {
        let mut c = node.walk();
        if c.goto_first_child() {
            loop {
                let child = c.node();
                if let Some(n) = resolve_name(child, source, lang) {
                    return Some(n);
                }
                if !c.goto_next_sibling() {
                    break;
                }
            }
        }
    }


    if matches!(
        node.kind(),
        "lexical_declaration" | "variable_declaration" | "const_declaration" | "var_declaration"
    ) {
        if let Some(id) = first_identifier(node, source) {
            return Some(id);
        }
    }

    first_identifier(node, source)
}

fn first_identifier(node: Node, source: &str) -> Option<String> {
    let mut stack = vec![node];
    while let Some(n) = stack.pop() {
        if matches!(
            n.kind(),
            "identifier" | "property_identifier" | "type_identifier" | "field_identifier" | "name"
        ) {
            let text = slice(source, n);
            if !text.is_empty() {
                return Some(text);
            }
        }
        let mut c = n.walk();
        if c.goto_first_child() {
            let mut kids = Vec::new();
            loop {
                kids.push(c.node());
                if !c.goto_next_sibling() {
                    break;
                }
            }

            for k in kids.into_iter().rev() {
                stack.push(k);
            }
        }
    }
    None
}

fn slice(source: &str, node: Node) -> String {
    source
        .get(node.byte_range())
        .unwrap_or("")
        .trim()
        .to_string()
}
