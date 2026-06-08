use anyhow::{Context, Result};
use serde::Deserialize;
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use syn::spanned::Spanned;
use syn::visit::Visit;
use syn::ItemFn;
use walkdir::WalkDir;

#[derive(Debug, Deserialize)]
struct CargoToml {
    #[serde(rename = "lib")]
    #[allow(dead_code)]
    lib: Option<LibConfig>,
    #[serde(rename = "bin")]
    #[allow(dead_code)]
    bin: Option<Vec<BinConfig>>,
}

#[derive(Debug, Deserialize)]
struct LibConfig {
    #[allow(dead_code)]
    path: Option<String>,
}

#[derive(Debug, Deserialize)]
struct BinConfig {
    #[allow(dead_code)]
    path: Option<String>,
}

/// Tracks unsafe lines in a Rust source file
struct UnsafeLineCounter {
    /// Set of line numbers that are considered unsafe
    unsafe_lines: HashSet<usize>,
    /// Current source code for reference
    source: String,
}

impl UnsafeLineCounter {
    fn new(source: String) -> Self {
        Self {
            unsafe_lines: HashSet::new(),
            source,
        }
    }

    /// Check if a span represents an empty block (only whitespace/braces)
    fn is_empty_block(&self, start_line: usize, end_line: usize) -> bool {
        // Get the content between start and end
        let lines: Vec<&str> = self.source.lines().collect();
        if start_line == 0 || start_line > lines.len() {
            return true;
        }

        // Get the content between start and end
        let content: String = lines
            .iter()
            .skip(start_line - 1)
            .take(end_line - start_line + 1)
            .map(|s| *s)
            .collect::<Vec<_>>()
            .join("\n");

        // Check if it's essentially empty (only braces, whitespace, and keywords)
        let trimmed = content
            .replace("unsafe", "")
            .replace("extern", "")
            .replace("\"C\"", "")
            .replace('{', "")
            .replace('}', "")
            .trim()
            .to_string();

        trimmed.is_empty()
    }
}

impl<'ast> Visit<'ast> for UnsafeLineCounter {
    fn visit_item_fn(&mut self, node: &'ast ItemFn) {
        // Check if the function is unsafe
        if node.sig.unsafety.is_some() {
            // Get the span of the entire function body
            let span = node.block.span();
            let start_line = span.start().line;
            let end_line = span.end().line;

            // Check if it's not an empty block
            if !self.is_empty_block(start_line, end_line) {
                // Count actual code lines, not just the braces
                let lines: Vec<&str> = self.source.lines().collect();
                for i in start_line..end_line {
                    if i > 0 && i <= lines.len() {
                        let line = lines[i - 1].trim();
                        // Add line if it's not empty and not just a brace
                        if !line.is_empty() && line != "{" && line != "}" {
                            self.unsafe_lines.insert(i);
                        }
                    }
                }
            }
        }

        // Continue visiting nested items
        syn::visit::visit_item_fn(self, node);
    }

    fn visit_expr_unsafe(&mut self, node: &'ast syn::ExprUnsafe) {
        // This handles unsafe { ... } blocks
        let span = node.block.span();
        let start_line = span.start().line;
        let end_line = span.end().line;

        if !self.is_empty_block(start_line, end_line) {
            // Add all lines within the unsafe block
            let lines: Vec<&str> = self.source.lines().collect();
            for i in start_line..end_line {
                if i > 0 && i <= lines.len() {
                    let line = lines[i - 1].trim();
                    if !line.is_empty() && line != "{" && line != "}" {
                        self.unsafe_lines.insert(i);
                    }
                }
            }
        }

        // Continue visiting
        syn::visit::visit_expr_unsafe(self, node);
    }

    fn visit_item_foreign_mod(&mut self, node: &'ast syn::ItemForeignMod) {
        // This handles unsafe extern "C" { ... } blocks
        if node.unsafety.is_some() {
            let span = node.span();
            let start_line = span.start().line;
            let end_line = span.end().line;

            // Only count if not empty
            if !self.is_empty_block(start_line, end_line) && !node.items.is_empty() {
                let lines: Vec<&str> = self.source.lines().collect();
                for i in start_line..end_line {
                    if i > 0 && i <= lines.len() {
                        let line = lines[i - 1].trim();
                        if !line.is_empty() && line != "{" && line != "}" {
                            self.unsafe_lines.insert(i);
                        }
                    }
                }
            }
        }

        syn::visit::visit_item_foreign_mod(self, node);
    }
}

/// Count unsafe lines in a single Rust source file
fn count_unsafe_lines_in_file(path: &Path) -> Result<usize> {
    let source = fs::read_to_string(path)
        .with_context(|| format!("Failed to read file: {}", path.display()))?;

    let syntax_tree = syn::parse_file(&source)
        .with_context(|| format!("Failed to parse file: {}", path.display()))?;

    let mut counter = UnsafeLineCounter::new(source);
    counter.visit_file(&syntax_tree);

    Ok(counter.unsafe_lines.len())
}

/// Find all Rust source files in a Cargo project (only active sources)
fn find_rust_files(project_root: &Path) -> Result<Vec<PathBuf>> {
    let mut rust_files = Vec::new();
    let mut scanned_dirs = HashSet::new();

    // Parse Cargo.toml to understand the project structure
    let cargo_toml_path = project_root.join("Cargo.toml");
    let cargo_content = fs::read_to_string(&cargo_toml_path)
        .context("Failed to read Cargo.toml")?;
    let _cargo_config: CargoToml = toml::from_str(&cargo_content)
        .context("Failed to parse Cargo.toml")?;

    // Check for src directory (including broken symlinks)
    let src_dir = project_root.join("src");

    // Use symlink_metadata to check if src exists (even if it's a broken symlink)
    if let Ok(metadata) = fs::symlink_metadata(&src_dir) {
        if metadata.is_symlink() {
            // It's a symlink, try to follow it
            if let Ok(canonical_src) = fs::canonicalize(&src_dir) {
                // Symlink is valid
                println!("Scanning src/ -> {}", canonical_src.display());
                scan_directory(&canonical_src, &mut rust_files)?;
                scanned_dirs.insert(canonical_src);
            } else if let Ok(target) = fs::read_link(&src_dir) {
                // Symlink is broken, try to resolve it manually
                println!("Warning: src is a broken symlink pointing to: {}", target.display());

                // Try to resolve by taking the filename and looking in project root
                if let Some(file_name) = target.file_name() {
                    let resolved = project_root.join(file_name);
                    if resolved.exists() {
                        println!("Scanning {} (resolved broken symlink)", resolved.display());
                        scan_directory(&resolved, &mut rust_files)?;
                        if let Ok(canonical) = fs::canonicalize(&resolved) {
                            scanned_dirs.insert(canonical);
                        }
                    } else {
                        eprintln!("Error: Could not find target directory: {}", resolved.display());
                    }
                }
            }
        } else if metadata.is_dir() {
            // It's a regular directory
            println!("Scanning src/");
            scan_directory(&src_dir, &mut rust_files)?;
            if let Ok(canonical) = fs::canonicalize(&src_dir) {
                scanned_dirs.insert(canonical);
            }
        }
    }

    // Scan standard Cargo directories if they exist (and aren't already scanned via symlinks)
    for dir_name in &["tests", "benches", "examples"] {
        let dir = project_root.join(dir_name);
        if dir.exists() {
            // Canonicalize to avoid scanning the same directory twice
            if let Ok(canonical_dir) = fs::canonicalize(&dir) {
                if !scanned_dirs.contains(&canonical_dir) {
                    println!("Scanning {}/", dir_name);
                    scan_directory(&canonical_dir, &mut rust_files)?;
                    scanned_dirs.insert(canonical_dir);
                }
            }
        }
    }

    Ok(rust_files)
}

/// Recursively scan a directory for Rust source files
fn scan_directory(dir: &Path, rust_files: &mut Vec<PathBuf>) -> Result<()> {
    for entry in WalkDir::new(dir).follow_links(true) {
        let entry = entry?;
        if entry.file_type().is_file() {
            if let Some(ext) = entry.path().extension() {
                if ext == "rs" {
                    rust_files.push(entry.path().to_path_buf());
                }
            }
        }
    }
    Ok(())
}

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().collect();

    if args.len() < 2 {
        eprintln!("Usage: {} <path-to-Cargo.toml>", args[0]);
        eprintln!("Example: {} data/cJSON-d32/.c2rust/default/rust/Cargo.toml", args[0]);
        std::process::exit(1);
    }

    let cargo_toml_path = Path::new(&args[1]);

    if !cargo_toml_path.exists() {
        anyhow::bail!("Cargo.toml not found at: {}", cargo_toml_path.display());
    }

    let project_root = cargo_toml_path.parent()
        .context("Failed to get project root")?;

    println!("Analyzing Rust project at: {}", project_root.display());
    println!();

    let rust_files = find_rust_files(project_root)?;

    if rust_files.is_empty() {
        println!("No Rust source files found in project.");
        return Ok(());
    }

    println!("Found {} Rust source files", rust_files.len());
    println!();

    let mut total_unsafe_lines = 0;
    let mut file_counts = Vec::new();

    for file in &rust_files {
        match count_unsafe_lines_in_file(file) {
            Ok(count) => {
                if count > 0 {
                    file_counts.push((file.clone(), count));
                }
                total_unsafe_lines += count;
            }
            Err(e) => {
                eprintln!("Warning: Failed to process {}: {}", file.display(), e);
            }
        }
    }

    // Sort by count descending
    file_counts.sort_by(|a, b| b.1.cmp(&a.1));

    println!("Files with unsafe code:");
    println!("{:-<80}", "");
    for (file, count) in &file_counts {
        let relative_path = file.strip_prefix(project_root)
            .unwrap_or(file);
        println!("{:>6} unsafe lines: {}", count, relative_path.display());
    }
    println!("{:-<80}", "");
    println!("{:>6} TOTAL UNSAFE LINES", total_unsafe_lines);
    println!();
    println!("Total files analyzed: {}", rust_files.len());
    println!("Files with unsafe code: {}", file_counts.len());

    Ok(())
}
