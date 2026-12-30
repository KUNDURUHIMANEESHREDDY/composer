//! Claude Code CLI brain - code analysis engine.
//! Analyzes source files and extracts structural information.

use serde::{Deserialize, Serialize};
use std::fs;
use std::path::Path;

/// Result of analyzing a single source file.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FileAnalysis {
    pub path: String,
    pub language: String,
    pub line_count: usize,
    pub function_count: usize,
    pub import_count: usize,
}

/// Result of analyzing a whole directory.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AnalysisReport {
    pub root: String,
    pub files: Vec<FileAnalysis>,
    pub total_functions: usize,
    pub total_imports: usize,
}

/// Analyze a single source file.
pub fn analyze_file(path: &Path) -> Result<FileAnalysis, Box<dyn std::error::Error>> {
    let content = fs::read_to_string(path)?;
    let extension = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("unknown")
        .to_owned();
    let language = match extension.as_str() {
        "rs" => "rust",
        "py" => "python",
        "js" => "javascript",
        "ts" => "typescript",
        "go" => "go",
        _ => "text",
    }
    .to_owned();
    let line_count = content.lines().count();
    let function_count = content
        .lines()
        .filter(|l| l.trim_start().starts_with("fn ") || l.trim_start().starts_with("def "))
        .count();
    let import_count = content
        .lines()
        .filter(|l| {
            l.trim_start().starts_with("use ")
                || l.trim_start().starts_with("import ")
                || l.trim_start().starts_with("from ")
        })
        .count();
    Ok(FileAnalysis {
        path: path.display().to_string(),
        language,
        line_count,
        function_count,
        import_count,
    })
}

/// Recursively walk a directory and collect source files.
fn walk_dir(dir: &Path, files: &mut Vec<std::path::PathBuf>) -> std::io::Result<()> {
    if dir.is_dir() {
        for entry in fs::read_dir(dir)? {
            let entry = entry?;
            let path = entry.path();
            if path.is_dir() {
                walk_dir(&path, files)?;
            } else if path.extension().and_then(|e| e.to_str()).map_or(false, |e| {
                matches!(e, "rs" | "py" | "js" | "ts" | "go")
            }) {
                files.push(path);
            }
        }
    }
    Ok(())
}

/// Analyze all source files in a directory recursively.
pub fn analyze_directory(root: &Path) -> Result<AnalysisReport, Box<dyn std::error::Error>> {
    let mut paths = Vec::new();
    walk_dir(root, &mut paths)?;

    let mut files = Vec::new();
    let mut total_functions = 0usize;
    let mut total_imports = 0usize;

    for path in paths {
        if let Ok(analysis) = analyze_file(&path) {
            total_functions += analysis.function_count;
            total_imports += analysis.import_count;
            files.push(analysis);
        }
    }

    Ok(AnalysisReport {
        root: root.display().to_string(),
        files,
        total_functions,
        total_imports,
    })
}

/// Print a summary of an analysis report.
pub fn print_summary(report: &AnalysisReport) {
    println!("Brain analysis: {}", report.root);
    println!("  Files analyzed: {}", report.files.len());
    println!("  Total functions: {}", report.total_functions);
    println!("  Total imports: {}", report.total_imports);
}
