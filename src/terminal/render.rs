use crate::markdown;
use crate::terminal::cards::{CardType, ChatCard};
use anyhow::Context;
use ratatui::backend::CrosstermBackend;
use ratatui::layout::{Constraint, Direction, Layout};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span, Text};
use ratatui::widgets::{Block, Borders, Paragraph, Wrap};
use std::io;

pub fn draw_ui(
    terminal: &mut ratatui::Terminal<CrosstermBackend<io::Stdout>>,
    cards: &[ChatCard],
    input: &str,
    status: &str,
    scroll_offset: &mut u16,
    auto_follow: bool,
) -> anyhow::Result<()> {
    terminal
        .draw(|frame| {
            let chunks = Layout::default()
                .direction(Direction::Vertical)
                .margin(1)
                .constraints([Constraint::Min(1), Constraint::Length(5), Constraint::Length(1)])
                .split(frame.area());

            let history_text = render_cards_text(cards);
            let max_scroll =
                compute_max_scroll(&history_text.to_string(), chunks[0].width, chunks[0].height);
            if auto_follow {
                *scroll_offset = max_scroll;
            } else {
                *scroll_offset = (*scroll_offset).min(max_scroll);
            }

            let history = Paragraph::new(history_text)
                .wrap(Wrap { trim: false })
                .scroll((*scroll_offset, 0))
                .block(
                    Block::default()
                        .title(format!("会话（滚动 {}/{}）", *scroll_offset, max_scroll))
                        .borders(Borders::ALL)
                        .border_style(Style::default().fg(Color::Cyan)),
                );
            frame.render_widget(history, chunks[0]);

            let input_box = Paragraph::new(Text::from(input))
                .wrap(Wrap { trim: false })
                .block(
                    Block::default()
                        .title("输入（Enter 发送，Esc 退出）")
                        .borders(Borders::ALL)
                        .border_style(Style::default().fg(Color::Green)),
                );
            frame.render_widget(input_box, chunks[1]);

            let status_bar = Paragraph::new(Text::from(status)).block(Block::default());
            frame.render_widget(status_bar, chunks[2]);
        })
        .context("failed to draw terminal ui")?;
    Ok(())
}

fn card_accent_for(card: &ChatCard) -> Color {
    match card.card_type {
        CardType::Thinking => Color::LightMagenta,
        CardType::Tool => Color::LightYellow,
        CardType::Text => match card.title.as_str() {
            "You" => Color::LightGreen,
            "Assistant" => Color::LightBlue,
            _ => Color::LightCyan,
        },
    }
}

fn card_pipe_span(accent: Color) -> Span<'static> {
    Span::styled("│ ", Style::default().fg(accent))
}

fn render_cards_text(cards: &[ChatCard]) -> Text<'static> {
    let mut lines: Vec<Line<'static>> = Vec::new();

    for (idx, card) in cards.iter().enumerate() {
        let ct = card.card_type;
        let accent_color = card_accent_for(card);
        let header_accent = Style::default()
            .fg(accent_color)
            .add_modifier(Modifier::BOLD);

        let label = match ct {
            CardType::Thinking => "思考",
            CardType::Tool => "工具",
            CardType::Text => "文本",
        };
        lines.push(Line::from(vec![Span::styled(
            format!("╭─ {} · {}", label, card.title),
            header_accent,
        )]));

        match card.card_type {
            CardType::Text => {
                let md = markdown::rendered_markdown_block(&card.content);
                if md.lines.is_empty() {
                    lines.push(Line::from(vec![
                        card_pipe_span(accent_color),
                        Span::raw(""),
                    ]));
                } else {
                    for mut line in md.lines {
                        line.spans.insert(0, card_pipe_span(accent_color));
                        lines.push(line);
                    }
                }
            }
            CardType::Thinking => {
                if card.content.is_empty() {
                    lines.push(Line::from(vec![
                        card_pipe_span(accent_color),
                        Span::raw(""),
                    ]));
                } else {
                    for line in card.content.lines() {
                        lines.push(Line::from(vec![
                            card_pipe_span(accent_color),
                            Span::raw(line.to_string()),
                        ]));
                    }
                }
            }
            CardType::Tool => {
                lines.push(Line::from(vec![
                    card_pipe_span(accent_color),
                    Span::raw(format!(
                        "tool: {}",
                        card.tool_name.as_deref().unwrap_or("unknown")
                    )),
                ]));
                lines.push(Line::from(vec![
                    card_pipe_span(accent_color),
                    Span::raw(format!(
                        "状态: {}",
                        if card.tool_response.is_some() {
                            "已完成"
                        } else {
                            "执行中"
                        }
                    )),
                ]));
                lines.push(Line::from(vec![
                    card_pipe_span(accent_color),
                    Span::raw(format!(
                        "详情: {} (按 Ctrl+E 展开/收起)",
                        if card.expanded { "已展开" } else { "已折叠" }
                    )),
                ]));

                if card.expanded {
                    lines.push(Line::from(vec![
                        card_pipe_span(accent_color),
                        Span::raw(""),
                    ]));
                    lines.push(Line::from(vec![
                        card_pipe_span(accent_color),
                        Span::styled("[request]", header_accent),
                    ]));
                    let request = sanitize_for_tui(&card.content);
                    for line in request.lines() {
                        lines.push(Line::from(vec![
                            card_pipe_span(accent_color),
                            Span::raw(line.to_string()),
                        ]));
                    }
                    if let Some(response) = &card.tool_response {
                        lines.push(Line::from(vec![
                            card_pipe_span(accent_color),
                            Span::raw(""),
                        ]));
                        lines.push(Line::from(vec![
                            card_pipe_span(accent_color),
                            Span::styled("[response]", header_accent),
                        ]));
                        let response = sanitize_for_tui(response);
                        for line in response.lines() {
                            lines.push(Line::from(vec![
                                card_pipe_span(accent_color),
                                Span::raw(line.to_string()),
                            ]));
                        }
                    }
                }
            }
        }

        lines.push(Line::from(vec![Span::styled(
            "╰────────────────",
            Style::default().fg(accent_color),
        )]));
        if idx + 1 < cards.len() {
            lines.push(Line::raw(""));
        }
    }

    Text::from(lines)
}

fn compute_max_scroll(history_text: &str, width: u16, height: u16) -> u16 {
    let inner_width = width.saturating_sub(2).max(1) as usize;
    let mut line_count: usize = 0;

    for raw_line in history_text.split('\n') {
        if raw_line.is_empty() {
            line_count += 1;
            continue;
        }
        let chars = raw_line.chars().count();
        let wrapped = chars.div_ceil(inner_width).max(1);
        line_count += wrapped;
    }

    let visible = height.saturating_sub(2) as usize;
    let overflow = line_count.saturating_sub(visible);
    overflow.min(u16::MAX as usize) as u16
}

pub fn sanitize_for_tui(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let chars: Vec<char> = input.chars().collect();
    let mut i = 0usize;

    while i < chars.len() {
        let c = chars[i];
        if c == '\u{1b}' {
            i += 1;
            if i < chars.len() && chars[i] == '[' {
                i += 1;
                while i < chars.len() {
                    let ch = chars[i];
                    if ('@'..='~').contains(&ch) {
                        i += 1;
                        break;
                    }
                    i += 1;
                }
                continue;
            }
            continue;
        }

        match c {
            '\r' => out.push('\n'),
            '\n' | '\t' => out.push(c),
            ch if ch.is_control() => {}
            _ => out.push(c),
        }
        i += 1;
    }

    out
}
