//! 在交给 `tui-markdown` 之前做轻量预处理：该库不渲染 GFM 表格（仅 warn），
//! 表格会退化成一行行带 `|` 的纯文本，且与卡片前缀 `│` 叠在一起很难读。

use ratatui::text::{Line, Span, Text};

/// 预处理 + `tui_markdown` 渲染，得到不借用临时 `String` 的 [`Text`]（供卡片拼接生命周期使用）。
pub fn rendered_markdown_block(content: &str) -> Text<'static> {
    let prepared = preprocess_for_tui(content);
    let tmp = tui_markdown::from_str(&prepared);
    text_to_static(tmp)
}

fn text_to_static(t: Text<'_>) -> Text<'static> {
    Text::from(
        t.lines
            .into_iter()
            .map(|line| {
                let mut out = Line::from_iter(line.spans.into_iter().map(|s| {
                    Span::styled(s.content.into_owned(), s.style)
                }));
                out.style = line.style;
                out.alignment = line.alignment;
                out
            })
            .collect::<Vec<Line<'static>>>(),
    )
}

/// 将 GFM 管道表格转为无序列表（每行一条），以便 `tui_markdown::from_str` 正常出样式。
/// 代码围栏（```）内的内容不改动，避免误伤示例里的竖线。
pub fn preprocess_for_tui(input: &str) -> String {
    let lines: Vec<&str> = input.lines().collect();
    let mut out = String::with_capacity(input.len().saturating_mul(2) / 3);
    let mut i = 0usize;
    let mut in_fence = false;

    while i < lines.len() {
        let line = lines[i];
        let trimmed_start = line.trim_start();
        if trimmed_start.starts_with("```") {
            in_fence = !in_fence;
            out.push_str(line);
            out.push('\n');
            i += 1;
            continue;
        }
        if in_fence {
            out.push_str(line);
            out.push('\n');
            i += 1;
            continue;
        }

        if let Some((end, block)) = try_extract_gfm_table(&lines, i) {
            if !out.is_empty() && !out.ends_with('\n') {
                out.push('\n');
            }
            out.push_str(block.trim_end());
            out.push('\n');
            i = end;
            continue;
        }

        out.push_str(line);
        out.push('\n');
        i += 1;
    }

    out
}

fn split_table_cells(line: &str) -> Vec<String> {
    let mut s = line.trim();
    if s.starts_with('|') {
        s = &s[1..];
    }
    if s.ends_with('|') {
        s = &s[..s.len().saturating_sub(1)];
    }
    s.split('|').map(|c| c.trim().to_string()).collect()
}

fn is_separator_cell(s: &str) -> bool {
    let t = s.trim();
    !t.is_empty() && t.chars().all(|ch| ch == '-' || ch == ':' || ch.is_whitespace())
}

fn is_separator_row(line: &str) -> bool {
    if !line.contains('|') {
        return false;
    }
    let cells = split_table_cells(line);
    !cells.is_empty() && cells.iter().all(|c| is_separator_cell(c))
}

/// 若 `start` 起为 GFM 表格，返回（下一行索引，替换用的 Markdown 文本）；否则 `None`。
fn try_extract_gfm_table(lines: &[&str], start: usize) -> Option<(usize, String)> {
    if start + 2 > lines.len() {
        return None;
    }
    let header_line = lines[start].trim();
    let sep_line = lines[start + 1].trim();
    if !header_line.contains('|') || is_separator_row(header_line) || !is_separator_row(sep_line) {
        return None;
    }

    let headers = split_table_cells(header_line);
    if headers.is_empty() {
        return None;
    }

    let mut j = start + 2;
    let mut rows: Vec<Vec<String>> = Vec::new();
    while j < lines.len() {
        let line = lines[j].trim();
        if line.is_empty() {
            break;
        }
        if is_separator_row(line) {
            j += 1;
            continue;
        }
        if !line.contains('|') {
            break;
        }
        rows.push(split_table_cells(line));
        j += 1;
    }
    if rows.is_empty() {
        return None;
    }

    let mut buf = String::new();
    for row in rows {
        buf.push_str("- ");
        let n = headers.len().max(row.len());
        for k in 0..n {
            if k > 0 {
                buf.push_str(" · ");
            }
            let h = headers.get(k).map(|s| s.as_str()).unwrap_or("");
            let c = row.get(k).map(|s| s.as_str()).unwrap_or("");
            if !h.is_empty() {
                buf.push_str("**");
                buf.push_str(h);
                buf.push_str("**: ");
            }
            buf.push_str(c);
        }
        buf.push('\n');
    }
    Some((j, buf))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_simple_table() {
        let md = "| A | B |\n| --- | --- |\n| 1 | 2 |\n";
        let out = preprocess_for_tui(md);
        assert!(out.contains("**A**"));
        assert!(out.contains("**B**"));
        assert!(!out.contains("| --- |"));
    }

    #[test]
    fn skips_table_inside_fence() {
        let md = "```\n| x | y |\n| --- | --- |\n| 1 | 2 |\n```\n";
        assert_eq!(preprocess_for_tui(md), md);
    }

    #[test]
    fn rendered_block_is_static_and_nonempty_for_table() {
        let md = "| A | B |\n| --- | --- |\n| 1 | 2 |\n";
        let t = rendered_markdown_block(md);
        assert!(!t.lines.is_empty());
        let joined: String = t
            .lines
            .iter()
            .flat_map(|l| l.spans.iter().map(|s| s.content.as_ref()))
            .collect();
        assert!(joined.contains('1'));
        assert!(joined.contains('2'));
    }
}
