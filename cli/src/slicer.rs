//! Tree-sitter based source slicing.
//!
//! Only the structs and functions that the model actually needs are sent to
//! the server, which keeps the token bill low (FR-2).

use std::path::Path;

use anyhow::{anyhow, Context, Result};
use tree_sitter::{Node, Parser, Tree};

/// Node kinds that represent a named item in Rust source.
pub const ITEM_KINDS: &[&str] = &[
    "function_item",
    "function_signature_item",
    "struct_item",
    "enum_item",
    "trait_item",
    "impl_item",
    "mod_item",
    "const_item",
    "static_item",
    "type_item",
    "union_item",
    "macro_definition",
];

/// What to extract from a source file.
#[derive(Debug, Clone, Default)]
pub struct SliceOptions {
    /// Names of the items to extract.
    pub symbols: Vec<String>,
    /// Node kinds to extract.
    pub kinds: Vec<String>,
    /// Whether doc comments and attributes should be kept with the item.
    pub include_attributes: bool,
}

impl SliceOptions {
    /// Extract the given symbols.
    pub fn symbols(symbols: Vec<String>) -> Self {
        Self {
            symbols,
            kinds: Vec::new(),
            include_attributes: true,
        }
    }

    /// Whether any filter is active.
    pub fn is_filtered(&self) -> bool {
        !self.symbols.is_empty() || !self.kinds.is_empty()
    }
}

/// A single extracted item.
#[derive(Debug, Clone)]
pub struct SliceItem {
    /// Name of the item, when it has one.
    pub name: Option<String>,
    /// Tree-sitter node kind, for example `function_item`.
    pub kind: String,
    /// Byte offset of the item inside the source.
    pub start_byte: usize,
    /// End byte offset of the item inside the source.
    pub end_byte: usize,
    /// First line of the item (1 based).
    pub start_line: usize,
    /// Last line of the item (1 based).
    pub end_line: usize,
    /// Source text of the item.
    pub text: String,
}

/// The outcome of a slicing operation.
#[derive(Debug, Clone, Default)]
pub struct SliceResult {
    /// The extracted items.
    pub items: Vec<SliceItem>,
    /// The concatenated source of all extracted items.
    pub text: String,
    /// Size of the original source in bytes.
    pub source_bytes: usize,
    /// Size of the extracted source in bytes.
    pub sliced_bytes: usize,
}

impl SliceResult {
    /// Fraction of the original source that was kept.
    pub fn saved_ratio(&self) -> f64 {
        if self.source_bytes == 0 {
            return 0.0;
        }
        1.0 - (self.sliced_bytes as f64 / self.source_bytes as f64)
    }
}

/// Load the Rust grammar.
fn language() -> tree_sitter::Language {
    tree_sitter_rust::LANGUAGE.into()
}

/// Parse Rust source into a tree-sitter tree.
pub fn parse(source: &str) -> Result<Tree> {
    let mut parser = Parser::new();
    parser
        .set_language(&language())
        .map_err(|err| anyhow!("failed to load the Rust grammar: {err}"))?;
    parser
        .parse(source, None)
        .ok_or_else(|| anyhow!("tree-sitter failed to parse the source"))
}

/// Whether the source parses without syntax errors.
pub fn is_valid_rust(source: &str) -> bool {
    match parse(source) {
        Ok(tree) => !tree.root_node().has_error(),
        Err(_) => false,
    }
}

/// Byte offsets of the start of every line.
fn line_starts(source: &str) -> Vec<usize> {
    let mut starts = vec![0usize];
    for (index, byte) in source.bytes().enumerate() {
        if byte == b'\n' {
            starts.push(index + 1);
        }
    }
    starts
}

/// Zero based line index of a byte offset.
fn line_of(line_starts: &[usize], offset: usize) -> usize {
    match line_starts.binary_search(&offset) {
        Ok(index) => index,
        Err(index) => index.saturating_sub(1),
    }
}

/// Text of a line without the trailing newline.
fn line_text<'a>(source: &'a str, line_starts: &[usize], line: usize) -> &'a str {
    let start = match line_starts.get(line) {
        Some(value) => *value,
        None => return "",
    };
    let end = line_starts.get(line + 1).copied().unwrap_or(source.len());
    source[start..end].trim_end_matches(['\r', '\n'])
}

/// Name of a node, including the type of an `impl` block.
fn node_name(node: Node, source: &str) -> Option<String> {
    if let Some(name) = node.child_by_field_name("name") {
        return Some(source[name.byte_range()].to_string());
    }
    if node.kind() == "impl_item" {
        if let Some(target) = node.child_by_field_name("type") {
            return Some(source[target.byte_range()].to_string());
        }
    }
    None
}

/// Whether the node is an item the slicer knows about.
fn is_item(node: Node) -> bool {
    ITEM_KINDS.contains(&node.kind())
}

/// Whether the node matches the requested filters.
///
/// A kind filter and a symbol filter are combined with a logical OR, but each
/// filter only applies when it is actually configured.
fn matches(node: Node, name: Option<&str>, options: &SliceOptions) -> bool {
    let kind_filtered = !options.kinds.is_empty();
    let symbol_filtered = !options.symbols.is_empty();

    if !kind_filtered && !symbol_filtered {
        return true;
    }

    let kind_ok = options
        .kinds
        .iter()
        .any(|kind| kind.trim() == node.kind() || kind.trim() == "all");

    let symbol_ok = match name {
        Some(name) => options.symbols.iter().any(|symbol| {
            let symbol = symbol.trim();
            symbol == name || format!("{symbol}()") == name
        }),
        None => false,
    };

    match (kind_filtered, symbol_filtered) {
        (true, true) => kind_ok || symbol_ok,
        (true, false) => kind_ok,
        (false, true) => symbol_ok,
        (false, false) => true,
    }
}

/// Walk the tree and collect the matching items.
fn collect(root: Node, source: &str, options: &SliceOptions, out: &mut Vec<SliceItem>) {
    let starts = line_starts(source);
    let mut cursor = root.walk();

    loop {
        let node = cursor.node();
        if is_item(node) {
            let name = node_name(node, source);
            let matches_filter = matches(node, name.as_deref(), options);
            let top_level = node.parent().map(|parent| !is_item(parent)).unwrap_or(true);
            let selected = if options.is_filtered() {
                matches_filter
            } else {
                top_level
            };

            if selected {
                let mut start_byte = node.start_byte();
                let start_row = node.start_position().row;

                if options.include_attributes {
                    let mut row = start_row;
                    while row > 0 {
                        let previous = line_text(source, &starts, row - 1).trim();
                        if previous.starts_with("#[")
                            || previous.starts_with("///")
                            || previous.starts_with("//!")
                        {
                            row -= 1;
                        } else {
                            break;
                        }
                    }
                    if row < start_row {
                        start_byte = starts[row];
                    }
                }

                let end_byte = node.end_byte();
                let text = source[start_byte..end_byte].to_string();
                out.push(SliceItem {
                    name,
                    kind: node.kind().to_string(),
                    start_byte,
                    end_byte,
                    start_line: line_of(&starts, start_byte) + 1,
                    end_line: node.end_position().row + 1,
                    text,
                });
            }
        }

        if cursor.goto_first_child() {
            continue;
        }
        loop {
            if cursor.goto_next_sibling() {
                break;
            }
            if !cursor.goto_parent() {
                return;
            }
        }
    }
}

/// Extract the requested items from a source string.
pub fn slice_source(source: &str, options: &SliceOptions) -> Result<SliceResult> {
    let tree = parse(source)?;
    let mut items = Vec::new();
    collect(tree.root_node(), source, options, &mut items);

    // Outer items are processed first so that nested duplicates can be removed.
    items.sort_by(|left, right| {
        left.start_byte
            .cmp(&right.start_byte)
            .then_with(|| right.end_byte.cmp(&left.end_byte))
    });

    let mut kept: Vec<SliceItem> = Vec::with_capacity(items.len());
    for item in items {
        let nested = kept
            .iter()
            .any(|outer| item.start_byte >= outer.start_byte && item.end_byte <= outer.end_byte);
        if nested {
            continue;
        }
        kept.push(item);
    }

    let items = kept;
    let text = items
        .iter()
        .map(|item| item.text.clone())
        .collect::<Vec<_>>()
        .join("\n\n");
    let sliced_bytes = items.iter().map(|item| item.text.len()).sum();

    Ok(SliceResult {
        items,
        text,
        source_bytes: source.len(),
        sliced_bytes,
    })
}

/// Extract the requested items from a file.
pub fn slice_file(path: &Path, options: &SliceOptions) -> Result<SliceResult> {
    let source = std::fs::read_to_string(path)
        .with_context(|| format!("failed to read {}", path.display()))?;
    slice_source(&source, options)
}

/// Find the smallest item that contains the given 1 based line.
pub fn item_containing_line(source: &str, line: usize) -> Result<Option<SliceItem>> {
    let tree = parse(source)?;
    let target_row = line.saturating_sub(1);

    let mut best: Option<SliceItem> = None;
    let mut cursor = tree.root_node().walk();

    loop {
        let node = cursor.node();
        if is_item(node) {
            let start_row = node.start_position().row;
            let end_row = node.end_position().row;
            if target_row >= start_row && target_row <= end_row {
                let span = end_row - start_row;
                let better = match &best {
                    Some(current) => span < current.end_line - current.start_line + 1,
                    None => true,
                };
                if better {
                    let name = node_name(node, source);
                    let start_byte = node.start_byte();
                    let end_byte = node.end_byte();
                    best = Some(SliceItem {
                        name,
                        kind: node.kind().to_string(),
                        start_byte,
                        end_byte,
                        start_line: start_row + 1,
                        end_line: end_row + 1,
                        text: source[start_byte..end_byte].to_string(),
                    });
                }
            }
        }

        if cursor.goto_first_child() {
            continue;
        }
        loop {
            if cursor.goto_next_sibling() {
                break;
            }
            if !cursor.goto_parent() {
                return Ok(best);
            }
        }
    }
}
