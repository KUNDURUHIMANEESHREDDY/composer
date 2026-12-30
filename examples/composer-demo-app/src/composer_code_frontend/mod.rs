//! Codex app frontend - generates HTML views from analysis JSON.
//! Self-contained: reads analysis JSON, writes an HTML report.

use serde::Deserialize;

/// A single file entry from the analysis.
#[derive(Debug, Clone, Deserialize)]
pub struct AnalysisFile {
    pub path: String,
    pub language: String,
    pub line_count: usize,
    pub function_count: usize,
    pub import_count: usize,
}

/// Full analysis input.
#[derive(Debug, Clone, Deserialize)]
pub struct AnalysisInput {
    pub root: String,
    pub files: Vec<AnalysisFile>,
    pub total_functions: usize,
    pub total_imports: usize,
}

/// Render an HTML report from analysis input.
pub fn render_html(input: &AnalysisInput) -> String {
    let mut html = String::new();
    html.push_str("<!DOCTYPE html>\n<html lang=\"en\">\n<head>\n");
    html.push_str("<meta charset=\"UTF-8\">\n");
    html.push_str(&format!("<title>Codex - {}</title>\n", input.root));
    html.push_str("<style>\n");
    html.push_str("body { font-family: system-ui, sans-serif; max-width: 800px; margin: 2rem auto; padding: 0 1rem; }\n");
    html.push_str("h1 { color: #2563eb; }\n");
    html.push_str("table { border-collapse: collapse; width: 100%; margin-top: 1rem; }\n");
    html.push_str("th, td { border: 1px solid #e5e7eb; padding: 0.5rem; text-align: left; }\n");
    html.push_str("th { background: #f3f4f6; }\n");
    html.push_str(".summary { background: #f0f9ff; padding: 1rem; border-radius: 0.5rem; margin-bottom: 1rem; }\n");
    html.push_str("</style>\n</head>\n<body>\n");
    html.push_str(&format!("<h1>Codex - {}</h1>\n", input.root));
    html.push_str("<div class=\"summary\">\n");
    html.push_str(&format!("<p><strong>Root:</strong> {}</p>\n", input.root));
    html.push_str(&format!(
        "<p><strong>Files:</strong> {} | <strong>Functions:</strong> {} | <strong>Imports:</strong> {}</p>\n",
        input.files.len(),
        input.total_functions,
        input.total_imports
    ));
    html.push_str("</div>\n");
    html.push_str("<table>\n<thead><tr><th>Path</th><th>Language</th><th>Lines</th><th>Functions</th><th>Imports</th></tr></thead>\n<tbody>\n");
    for file in &input.files {
        html.push_str(&format!(
            "<tr><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td></tr>\n",
            file.path, file.language, file.line_count, file.function_count, file.import_count
        ));
    }
    html.push_str("</tbody>\n</table>\n</body>\n</html>\n");
    html
}

/// Write the HTML report to a file.
pub fn write_html_report(input: &AnalysisInput, output: &std::path::Path) -> Result<(), Box<dyn std::error::Error>> {
    let html = render_html(input);
    std::fs::write(output, html)?;
    Ok(())
}
