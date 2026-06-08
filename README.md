# count_unsafe

A Rust tool for counting unsafe lines in Rust projects. **Only counts active source code** that Cargo would actually compile.

## What is an Unsafe Line?

This tool counts lines of code that are in unsafe contexts:

1. **Unsafe functions**: Every line in the body of an `unsafe fn` is counted as unsafe
2. **Unsafe blocks**: Every line inside `unsafe { ... }` blocks is counted
3. **Unsafe extern blocks**: Lines inside `unsafe extern "C" { ... }` are counted (but only if non-empty)

### Important Notes:
- Empty braces and function signatures are NOT counted
- Only actual code lines within unsafe contexts are counted
- `unsafe extern "C" {}` with no content = 0 unsafe lines

## Active Code Only

**The tool only counts files that Cargo would actually compile:**
- Follows the `src/` directory (including symlinks)
- Handles broken symlinks by resolving them relative to the project root
- Does NOT scan alternative source directories like `src.1`, `src.2`, etc.
- Only scans standard Cargo directories: `src/`, `tests/`, `benches/`, `examples/`

This ensures accurate counts of unsafe code in your actual codebase, not unused or alternative versions.

## Installation

```bash
cargo build --release
```

## Usage

```bash
./target/release/count_unsafe <path-to-Cargo.toml>
```

### Example

```bash
./target/release/count_unsafe data/cJSON-d32/.c2rust/default/rust/Cargo.toml
```

## Output

The tool will:
1. Scan all Rust source files that Cargo would compile
2. Parse each file using the `syn` crate
3. Count unsafe lines using AST analysis
4. Display results sorted by unsafe line count
5. Show total statistics

Example output:
```
Analyzing Rust project at: data/cJSON-d32/.c2rust/default/rust

Warning: src is a broken symlink pointing to: /home/rust/.../src.2
Scanning data/cJSON-d32/.c2rust/default/rust/src.2 (resolved broken symlink)
Found 4 Rust source files

Files with unsafe code:
--------------------------------------------------------------------------------
  2230 unsafe lines: src.2/mod_cJSON.rs
  1125 unsafe lines: src.2/mod_cJSON_Utils.rs
   177 unsafe lines: src.2/mod_test.rs
    48 unsafe lines: src.2/lib.rs
--------------------------------------------------------------------------------
  3580 TOTAL UNSAFE LINES

Total files analyzed: 4
Files with unsafe code: 4
```

## Implementation

- **Parser**: Uses `syn` with `span-locations` feature for accurate AST parsing
- **Line counting**: Tracks actual code lines using span information
- **Visitor pattern**: Implements `syn::visit::Visit` to traverse the AST
- **Symlink handling**: Properly follows symlinks and handles broken symlinks
- **Active code only**: Only scans directories that Cargo would actually use
- **Handles**: `unsafe fn`, `unsafe {}` blocks, and `unsafe extern "C" {}` blocks

## Dependencies

- `syn` (v2.0): Rust parser with full syntax support
- `proc-macro2`: Span location tracking
- `walkdir`: Recursive directory traversal
- `toml`: Cargo.toml parsing
- `serde`: Configuration deserialization
- `anyhow`: Error handling
