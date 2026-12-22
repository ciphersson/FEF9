use serde::Serialize;

#[derive(Debug, Clone, Default, Serialize)]
pub struct SourceSpan {
    pub file: String,
    pub start: usize,
    pub end: usize,
    pub line: usize,
    pub col: usize,
}

pub fn render_human(
    code: &str,
    severity: &str,
    stage: &str,
    message: &str,
    file: Option<&str>,
    line: usize,
    col: usize,
    len: usize,
    source: Option<&str>,
) -> String {
    let mut out = format!("{}[{}] ({}): {}\n", severity, code, stage, message);
    if line > 0 {
        let col_disp = col.max(1);
        let loc = file.unwrap_or("<input>");
        out.push_str(&format!("  --> {}:{}:{}\n", loc, line, col_disp));
        if let Some(src) = source {
            if let Some(src_line) = src.lines().nth(line - 1) {
                let gutter = format!("{} | ", line);
                let pad = " ".repeat(gutter.len().saturating_sub(2));
                out.push_str(&format!("{}|\n", pad));
                out.push_str(&format!("{}{}\n", gutter, src_line));
                let caret_offset = col_disp.saturating_sub(1).min(src_line.len());
                let caret_len = len.max(1).min(src_line.len().saturating_sub(caret_offset).max(1));
                out.push_str(&format!(
                    "{}| {}{}\n",
                    pad,
                    " ".repeat(caret_offset),
                    "^".repeat(caret_len)
                ));
            }
        }
    }
    out
}

pub fn render_json_diag(v: &serde_json::Value, fallback_file: &str, source: Option<&str>) -> String {
    let code = v["code"].as_str().unwrap_or("ERR");
    let severity = v["severity"].as_str().unwrap_or("error");
    let stage = v["stage"].as_str().unwrap_or("");
    let message = v["message"].as_str().unwrap_or("");
    let span = &v["span"];
    let line = span["line"].as_u64().unwrap_or(0) as usize;
    let col = span["col"].as_u64().unwrap_or(0) as usize;
    let start = span["start"].as_u64().unwrap_or(0) as usize;
    let end = span["end"].as_u64().unwrap_or(start as u64) as usize;
    let len = end.saturating_sub(start).max(1);
    let file = span["file"].as_str().unwrap_or(fallback_file);
    render_human(code, severity, stage, message, Some(file), line, col, len, source)
}
