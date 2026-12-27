use anyhow::Result;
use rayon::prelude::*;
use std::fs;
use std::path::PathBuf;

use crate::config::ResourceLimits;
use crate::types::SymbolInfo;

pub fn parse_parallel(files: &[PathBuf], limits: &ResourceLimits) -> Result<Vec<SymbolInfo>> {
    let workers = limits.max_parser_workers.max(1);
    // Prefer global/shared rayon; bound via install only when custom size differs.
    let mut out: Vec<SymbolInfo> = if workers != rayon::current_num_threads() {
        let pool = rayon::ThreadPoolBuilder::new()
            .num_threads(workers)
            .build()?;
        pool.install(|| {
            files
                .par_iter()
                .flat_map_iter(|path| parse_one(path).unwrap_or_default())
                .collect()
        })
    } else {
        files
            .par_iter()
            .flat_map_iter(|path| parse_one(path).unwrap_or_default())
            .collect()
    };
    out.par_sort_by(|a, b| (&a.path, a.line, &a.name).cmp(&(&b.path, b.line, &b.name)));
    Ok(out)
}

fn parse_one(path: &PathBuf) -> Result<Vec<SymbolInfo>> {
    let source = fs::read_to_string(path)?;
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();

    match parse_tree_sitter(path, &source, &ext) {
        Ok(syms) if !syms.is_empty() => Ok(syms),
        _ => Ok(parse_regex(path, &source)),
    }
}

fn parse_tree_sitter(path: &PathBuf, source: &str, ext: &str) -> Result<Vec<SymbolInfo>> {
    let mut parser = tree_sitter::Parser::new();
    let language = match ext {
        "rs" => tree_sitter_rust::LANGUAGE.into(),
        "js" | "jsx" | "mjs" | "cjs" => tree_sitter_javascript::LANGUAGE.into(),
        "ts" => tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into(),
        "tsx" => tree_sitter_typescript::LANGUAGE_TSX.into(),
        "py" => tree_sitter_python::LANGUAGE.into(),
        _ => return Ok(Vec::new()),
    };
    parser.set_language(&language)?;

    // Incremental API: parse once; if we had an old tree we'd call parse(source, Some(&old)).
    let tree = parser
        .parse(source, None)
        .ok_or_else(|| anyhow::anyhow!("parse failed"))?;
    let mut out = Vec::new();
    walk(path, source.as_bytes(), tree.root_node(), &mut out);
    Ok(out)
}

/// Re-parse with prior tree when available (incremental path).
#[allow(dead_code)]
pub fn parse_incremental(
    path: &PathBuf,
    source: &str,
    old_tree: Option<&tree_sitter::Tree>,
    ext: &str,
) -> Result<(tree_sitter::Tree, Vec<SymbolInfo>)> {
    let mut parser = tree_sitter::Parser::new();
    let language = match ext {
        "rs" => tree_sitter_rust::LANGUAGE.into(),
        "js" | "jsx" => tree_sitter_javascript::LANGUAGE.into(),
        "ts" => tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into(),
        "tsx" => tree_sitter_typescript::LANGUAGE_TSX.into(),
        "py" => tree_sitter_python::LANGUAGE.into(),
        _ => anyhow::bail!("unsupported"),
    };
    parser.set_language(&language)?;
    let tree = parser
        .parse(source, old_tree)
        .ok_or_else(|| anyhow::anyhow!("incremental parse failed"))?;
    let mut out = Vec::new();
    walk(path, source.as_bytes(), tree.root_node(), &mut out);
    Ok((tree, out))
}

fn walk(path: &PathBuf, src: &[u8], node: tree_sitter::Node, out: &mut Vec<SymbolInfo>) {
    let kind = node.kind();
    let interesting = matches!(
        kind,
        "function_item"
            | "struct_item"
            | "function_declaration"
            | "class_declaration"
            | "method_definition"
            | "function_definition"
            | "class_definition"
    );
    if interesting {
        if let Some(name_node) = node.child_by_field_name("name") {
            let name = name_node.utf8_text(src).unwrap_or("").to_string();
            if !name.is_empty() {
                let sym_kind = if kind.contains("class") || kind.contains("struct") {
                    "class"
                } else {
                    "function"
                };
                out.push(SymbolInfo {
                    name,
                    kind: sym_kind.into(),
                    path: path.clone(),
                    line: name_node.start_position().row + 1,
                    column: name_node.start_position().column + 1,
                });
            }
        }
    }
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        walk(path, src, child, out);
    }
}

fn parse_regex(path: &PathBuf, source: &str) -> Vec<SymbolInfo> {
    let mut out = Vec::new();
    for (i, line) in source.lines().enumerate() {
        let trimmed = line.trim();
        for (prefix, kind) in [
            ("export class ", "class"),
            ("export function ", "function"),
            ("class ", "class"),
            ("function ", "function"),
            ("pub struct ", "class"),
            ("pub fn ", "function"),
            ("fn ", "function"),
            ("def ", "function"),
        ] {
            if let Some(rest) = trimmed.strip_prefix(prefix) {
                let name: String = rest
                    .chars()
                    .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
                    .collect();
                if !name.is_empty() {
                    out.push(SymbolInfo {
                        name,
                        kind: kind.into(),
                        path: path.clone(),
                        line: i + 1,
                        column: 1,
                    });
                }
            }
        }
    }
    out
}
