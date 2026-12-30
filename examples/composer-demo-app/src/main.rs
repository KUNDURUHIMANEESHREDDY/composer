// Software Composer: standalone application entry point
// Generated from verified Feature Capsules
// Integrated: Claude Code CLI brain + Codex app frontend

use std::env;
use std::process;

use codex_demo::{analyze_directory, write_html_report, AnalysisInput, AnalysisReport};

fn main() {
    let args: Vec<String> = env::args().collect();
    if args.len() < 3 {
        eprintln!("Usage: codex-demo <source-dir> <output-html>");
        process::exit(1);
    }
    let source_dir = std::path::Path::new(&args[1]);
    let output_html = std::path::Path::new(&args[2]);

    let report: AnalysisReport = match analyze_directory(source_dir) {
        Ok(r) => r,
        Err(err) => {
            eprintln!("Error analyzing {}: {}", source_dir.display(), err);
            process::exit(1);
        }
    };

    let input = AnalysisInput {
        root: report.root,
        files: report
            .files
            .into_iter()
            .map(|f| AnalysisInputFile {
                path: f.path,
                language: f.language,
                line_count: f.line_count,
                function_count: f.function_count,
                import_count: f.import_count,
            })
            .collect(),
        total_functions: report.total_functions,
        total_imports: report.total_imports,
    };

    if let Err(err) = write_html_report(&input, output_html) {
        eprintln!("Error writing report: {}", err);
        process::exit(1);
    }

    println!(
        "Codex report: {} files, {} functions, {} imports -> {}",
        input.files.len(),
        input.total_functions,
        input.total_imports,
        output_html.display()
    );
}

/// AnalysisInputFile mirrors the frontend's AnalysisFile (renamed to avoid
/// conflict with the brain's FileAnalysis in the glob re-export).
#[derive(Debug, Clone, serde::Deserialize)]
pub struct AnalysisInputFile {
    pub path: String,
    pub language: String,
    pub line_count: usize,
    pub function_count: usize,
    pub import_count: usize,
}
