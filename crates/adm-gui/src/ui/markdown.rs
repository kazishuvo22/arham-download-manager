use eframe::egui::text::{LayoutJob, TextFormat};
use eframe::egui::{self, Color32, CornerRadius, FontFamily, FontId, Margin, RichText, Stroke};

use crate::theme::Palette;

/// Inline span produced by the lightweight Markdown parser.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MdSpan {
    Text {
        text: String,
        bold: bool,
        italic: bool,
        code: bool,
    },
    Link {
        label: String,
        url: String,
        bold: bool,
        italic: bool,
    },
}

/// Block element produced by the lightweight Markdown parser.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MdBlock {
    Heading {
        level: u8,
        spans: Vec<MdSpan>,
    },
    Paragraph(Vec<MdSpan>),
    BulletItem {
        indent: usize,
        marker: String,
        spans: Vec<MdSpan>,
    },
    BlockQuote(Vec<MdSpan>),
    CodeBlock {
        lang: String,
        code: String,
    },
    Table {
        headers: Vec<Vec<MdSpan>>,
        rows: Vec<Vec<Vec<MdSpan>>>,
    },
    Rule,
}

/// Parses GitHub-flavored Markdown release notes into structured blocks.
pub fn parse_markdown(input: &str) -> Vec<MdBlock> {
    let normalized = input.replace("\r\n", "\n");
    let lines: Vec<&str> = normalized.split('\n').collect();
    let mut blocks = Vec::new();
    let mut i = 0;

    while i < lines.len() {
        let line = lines[i];
        let trimmed = line.trim();

        if trimmed.is_empty() {
            i += 1;
            continue;
        }

        // Fenced code block (``` or ~~~).
        if let Some((fence_char, lang)) = parse_fence_open(trimmed) {
            let mut code_lines = Vec::new();
            i += 1;
            while i < lines.len() {
                if is_fence_close(lines[i].trim(), fence_char) {
                    i += 1;
                    break;
                }
                code_lines.push(lines[i]);
                i += 1;
            }
            blocks.push(MdBlock::CodeBlock {
                lang,
                code: code_lines.join("\n"),
            });
            continue;
        }

        // Heading (# .. ######).
        if let Some((level, text)) = parse_heading(trimmed) {
            blocks.push(MdBlock::Heading {
                level,
                spans: parse_inline(text),
            });
            i += 1;
            continue;
        }

        // Horizontal rule (---, ***, ___).
        if is_horizontal_rule(trimmed) {
            blocks.push(MdBlock::Rule);
            i += 1;
            continue;
        }

        // Pipe table (header row + separator row).
        if i + 1 < lines.len() && line.contains('|') && is_table_separator(lines[i + 1]) {
            let headers = split_table_row(line)
                .into_iter()
                .map(parse_inline)
                .collect();
            i += 2;
            let mut rows = Vec::new();
            while i < lines.len() {
                let row_line = lines[i];
                if row_line.trim().is_empty() || !row_line.contains('|') {
                    break;
                }
                let row = split_table_row(row_line)
                    .into_iter()
                    .map(parse_inline)
                    .collect();
                rows.push(row);
                i += 1;
            }
            blocks.push(MdBlock::Table { headers, rows });
            continue;
        }

        // Blockquote (> ...).
        if let Some(rest) = strip_blockquote(line) {
            let mut quote_parts = vec![rest.trim().to_string()];
            i += 1;
            while i < lines.len() {
                if let Some(next_rest) = strip_blockquote(lines[i]) {
                    let nt = next_rest.trim();
                    if !nt.is_empty() {
                        quote_parts.push(nt.to_string());
                    }
                    i += 1;
                } else {
                    break;
                }
            }
            blocks.push(MdBlock::BlockQuote(parse_inline(&quote_parts.join(" "))));
            continue;
        }

        // Bullet or ordered list item.
        if let Some((indent, marker, rest)) = parse_list_item(line) {
            blocks.push(MdBlock::BulletItem {
                indent,
                marker,
                spans: parse_inline(rest),
            });
            i += 1;
            continue;
        }

        // Paragraph: merge consecutive plain lines until blank or block starter.
        let mut para_parts = vec![trimmed.to_string()];
        i += 1;
        while i < lines.len() {
            let next = lines[i];
            let next_trimmed = next.trim();
            if next_trimmed.is_empty()
                || parse_fence_open(next_trimmed).is_some()
                || parse_heading(next_trimmed).is_some()
                || is_horizontal_rule(next_trimmed)
                || strip_blockquote(next).is_some()
                || parse_list_item(next).is_some()
                || (i + 1 < lines.len() && next.contains('|') && is_table_separator(lines[i + 1]))
            {
                break;
            }
            para_parts.push(next_trimmed.to_string());
            i += 1;
        }
        blocks.push(MdBlock::Paragraph(parse_inline(&para_parts.join(" "))));
    }

    blocks
}

/// Parses inline Markdown (`**bold**`, `*italic*`, `` `code` ``, `[label](url)`, bare URLs).
pub fn parse_inline(input: &str) -> Vec<MdSpan> {
    let mut raw = Vec::new();
    parse_inline_styled(input, false, false, &mut raw);
    coalesce_spans(raw)
}

fn parse_inline_styled(input: &str, bold: bool, italic: bool, out: &mut Vec<MdSpan>) {
    let mut rest = input;
    let mut buf = String::new();
    let mut prev_is_alnum = false;

    while !rest.is_empty() {
        // Backslash escape.
        if let Some(after_slash) = rest.strip_prefix('\\') {
            if let Some(ch) = after_slash.chars().next() {
                if matches!(ch, '*' | '_' | '`' | '[' | ']' | '\\' | '|') {
                    flush_text(&mut buf, bold, italic, out);
                    push_text_char(&mut buf, ch);
                    prev_is_alnum = ch.is_alphanumeric();
                    rest = &after_slash[ch.len_utf8()..];
                    continue;
                }
            }
        }

        // Inline code span (`...`) — highest precedence.
        if let Some(after_tick) = rest.strip_prefix('`') {
            if let Some(end) = after_tick.find('`') {
                flush_text(&mut buf, bold, italic, out);
                let code_text = &after_tick[..end];
                out.push(MdSpan::Text {
                    text: code_text.to_string(),
                    bold,
                    italic,
                    code: true,
                });
                prev_is_alnum = code_text.chars().last().is_some_and(char::is_alphanumeric);
                rest = &after_tick[end + 1..];
                continue;
            }
        }

        // Markdown link [label](url).
        if rest.starts_with('[') {
            if let Some((label, url, consumed)) = parse_md_link(rest) {
                flush_text(&mut buf, bold, italic, out);
                if is_safe_http_url(url) {
                    out.push(MdSpan::Link {
                        label: label.to_string(),
                        url: url.to_string(),
                        bold,
                        italic,
                    });
                } else {
                    parse_inline_styled(label, bold, italic, out);
                }
                prev_is_alnum = label.chars().last().is_some_and(char::is_alphanumeric);
                rest = &rest[consumed..];
                continue;
            }
        }

        // Bold **...**.
        if let Some(after_open) = rest.strip_prefix("**") {
            if !after_open.is_empty() && !after_open.starts_with(char::is_whitespace) {
                if let Some(end) = find_closing_delim(after_open, "**") {
                    flush_text(&mut buf, bold, italic, out);
                    let inner = &after_open[..end];
                    parse_inline_styled(inner, true, italic, out);
                    prev_is_alnum = inner.chars().last().is_some_and(char::is_alphanumeric);
                    rest = &after_open[end + 2..];
                    continue;
                }
            }
        }

        // Bold __...__ (only at word start).
        if !prev_is_alnum {
            if let Some(after_open) = rest.strip_prefix("__") {
                if !after_open.is_empty() && !after_open.starts_with(char::is_whitespace) {
                    if let Some(end) = find_closing_delim(after_open, "__") {
                        flush_text(&mut buf, bold, italic, out);
                        let inner = &after_open[..end];
                        parse_inline_styled(inner, true, italic, out);
                        prev_is_alnum = inner.chars().last().is_some_and(char::is_alphanumeric);
                        rest = &after_open[end + 2..];
                        continue;
                    }
                }
            }
        }

        // Italic *...* (single asterisk, not **).
        if rest.starts_with('*') && !rest.starts_with("**") {
            let after_open = &rest[1..];
            if !after_open.is_empty() && !after_open.starts_with(char::is_whitespace) {
                if let Some(end) = find_closing_single(after_open, '*') {
                    flush_text(&mut buf, bold, italic, out);
                    let inner = &after_open[..end];
                    parse_inline_styled(inner, bold, true, out);
                    prev_is_alnum = inner.chars().last().is_some_and(char::is_alphanumeric);
                    rest = &after_open[end + 1..];
                    continue;
                }
            }
        }

        // Italic _..._ (only at word boundary so snake_case_names stay intact).
        if !prev_is_alnum && rest.starts_with('_') && !rest.starts_with("__") {
            let after_open = &rest[1..];
            if !after_open.is_empty() && !after_open.starts_with(char::is_whitespace) {
                if let Some(end) = find_closing_underscore(after_open) {
                    flush_text(&mut buf, bold, italic, out);
                    let inner = &after_open[..end];
                    parse_inline_styled(inner, bold, true, out);
                    prev_is_alnum = inner.chars().last().is_some_and(char::is_alphanumeric);
                    rest = &after_open[end + 1..];
                    continue;
                }
            }
        }

        // Bare HTTP(S) URL.
        if rest.starts_with("https://") || rest.starts_with("http://") {
            let end_ws = rest.find(char::is_whitespace).unwrap_or(rest.len());
            let candidate = &rest[..end_ws];
            let trimmed = candidate.trim_end_matches(['.', ',', ';', ')', ']']);
            if trimmed.len() > "http://".len() {
                flush_text(&mut buf, bold, italic, out);
                out.push(MdSpan::Link {
                    label: trimmed.to_string(),
                    url: trimmed.to_string(),
                    bold,
                    italic,
                });
                prev_is_alnum = trimmed.chars().last().is_some_and(char::is_alphanumeric);
                rest = &rest[trimmed.len()..];
                continue;
            }
        }

        let ch = rest.chars().next().expect("non-empty rest");
        buf.push(ch);
        prev_is_alnum = ch.is_alphanumeric();
        rest = &rest[ch.len_utf8()..];
    }

    flush_text(&mut buf, bold, italic, out);
}

fn push_text_char(buf: &mut String, ch: char) {
    buf.push(ch);
}

fn flush_text(buf: &mut String, bold: bool, italic: bool, out: &mut Vec<MdSpan>) {
    if !buf.is_empty() {
        out.push(MdSpan::Text {
            text: std::mem::take(buf),
            bold,
            italic,
            code: false,
        });
    }
}

fn coalesce_spans(spans: Vec<MdSpan>) -> Vec<MdSpan> {
    let mut out: Vec<MdSpan> = Vec::with_capacity(spans.len());
    for span in spans {
        match (&mut out.last_mut(), &span) {
            (
                Some(MdSpan::Text {
                    text: prev,
                    bold: pb,
                    italic: pi,
                    code: pc,
                }),
                MdSpan::Text {
                    text: next,
                    bold: nb,
                    italic: ni,
                    code: nc,
                },
            ) if *pb == *nb && *pi == *ni && *pc == *nc => {
                prev.push_str(next);
            }
            _ => out.push(span),
        }
    }
    out
}

fn parse_md_link(input: &str) -> Option<(&str, &str, usize)> {
    let after_open = input.strip_prefix('[')?;
    let close_bracket = after_open.find(']')?;
    let label = &after_open[..close_bracket];
    let after_bracket = &after_open[close_bracket + 1..];
    let after_paren = after_bracket.strip_prefix('(')?;
    let close_paren = after_paren.find(')')?;
    let url = after_paren[..close_paren].trim();
    if url.is_empty() {
        return None;
    }
    let consumed = 1 + close_bracket + 1 + 1 + close_paren + 1;
    Some((label, url, consumed))
}

fn is_safe_http_url(url: &str) -> bool {
    let lower = url.to_ascii_lowercase();
    lower.starts_with("http://") || lower.starts_with("https://")
}

fn find_closing_delim(input: &str, delim: &str) -> Option<usize> {
    let mut pos = 0;
    while pos < input.len() {
        let idx = input[pos..].find(delim)?;
        let abs = pos + idx;
        let before = input[..abs].chars().last();
        if abs > 0 && before != Some('\\') && !before.is_some_and(char::is_whitespace) {
            return Some(abs);
        }
        pos = abs + delim.len();
    }
    None
}

fn find_closing_single(input: &str, delim: char) -> Option<usize> {
    let mut iter = input.char_indices().peekable();
    let mut prev: Option<char> = None;
    while let Some((idx, ch)) = iter.next() {
        if ch == delim
            && prev != Some('\\')
            && prev.is_some()
            && !prev.is_some_and(char::is_whitespace)
            && iter.peek().map(|(_, c)| *c) != Some(delim)
        {
            return Some(idx);
        }
        prev = Some(ch);
    }
    None
}

fn find_closing_underscore(input: &str) -> Option<usize> {
    let mut iter = input.char_indices().peekable();
    let mut prev: Option<char> = None;
    while let Some((idx, ch)) = iter.next() {
        let next_ch = iter.peek().map(|(_, c)| *c);
        if ch == '_'
            && prev != Some('\\')
            && prev.is_some()
            && !prev.is_some_and(char::is_whitespace)
            && next_ch != Some('_')
            && !next_ch.is_some_and(char::is_alphanumeric)
        {
            return Some(idx);
        }
        prev = Some(ch);
    }
    None
}

fn parse_fence_open(trimmed: &str) -> Option<(char, String)> {
    let fence_char = if trimmed.starts_with("```") {
        '`'
    } else if trimmed.starts_with("~~~") {
        '~'
    } else {
        return None;
    };
    let rest = trimmed.trim_start_matches(fence_char);
    Some((fence_char, rest.trim().to_string()))
}

fn is_fence_close(trimmed: &str, fence_char: char) -> bool {
    let count = trimmed.chars().take_while(|&c| c == fence_char).count();
    count >= 3 && trimmed[count..].trim().is_empty()
}

fn parse_heading(trimmed: &str) -> Option<(u8, &str)> {
    let level = trimmed.chars().take_while(|&c| c == '#').count();
    if !(1..=6).contains(&level) {
        return None;
    }
    let rest = trimmed[level..].strip_prefix(' ')?;
    let cleaned = rest.trim().trim_end_matches('#').trim();
    Some((level as u8, cleaned))
}

fn is_horizontal_rule(trimmed: &str) -> bool {
    let chars: Vec<char> = trimmed.chars().filter(|c| !c.is_whitespace()).collect();
    if chars.len() < 3 {
        return false;
    }
    let first = chars[0];
    matches!(first, '-' | '*' | '_') && chars.iter().all(|&c| c == first)
}

fn is_table_separator(line: &str) -> bool {
    let trimmed = line.trim();
    if !trimmed.contains('|') {
        return false;
    }
    let cells = split_table_row(trimmed);
    !cells.is_empty()
        && cells.iter().all(|cell| {
            let c = cell.trim();
            !c.is_empty() && c.contains('-') && c.chars().all(|ch| matches!(ch, '-' | ':'))
        })
}

fn split_table_row(line: &str) -> Vec<&str> {
    let mut trimmed = line.trim();
    if let Some(s) = trimmed.strip_prefix('|') {
        trimmed = s;
    }
    if let Some(s) = trimmed.strip_suffix('|') {
        trimmed = s;
    }
    trimmed.split('|').map(str::trim).collect()
}

fn strip_blockquote(line: &str) -> Option<&str> {
    let trimmed = line.trim_start();
    let rest = trimmed.strip_prefix('>')?;
    Some(rest.strip_prefix(' ').unwrap_or(rest))
}

fn parse_list_item(line: &str) -> Option<(usize, String, &str)> {
    let spaces = line.bytes().take_while(|&b| b == b' ').count();
    let rest = &line[spaces..];
    let indent = spaces / 2;

    if let Some(content) = rest
        .strip_prefix("- ")
        .or_else(|| rest.strip_prefix("* "))
        .or_else(|| rest.strip_prefix("+ "))
    {
        let marker = if indent == 0 { "•" } else { "◦" };
        return Some((indent, marker.to_string(), content.trim()));
    }

    let digit_count = rest.bytes().take_while(|b| b.is_ascii_digit()).count();
    if digit_count > 0 {
        let after_digits = &rest[digit_count..];
        if let Some(content) = after_digits.strip_prefix(". ") {
            let marker = format!("{}.", &rest[..digit_count]);
            return Some((indent, marker, content.trim()));
        }
    }

    None
}

/// Renders Markdown release notes with full Dark & Light theme contrast inside an `egui::Ui`.
pub fn show_markdown(ui: &mut egui::Ui, markdown: &str, pal: Palette) {
    let body_size = ui
        .style()
        .text_styles
        .get(&egui::TextStyle::Body)
        .map(|f| f.size)
        .unwrap_or(14.0);
    let base = (body_size - 1.0).clamp(11.0, 16.0).round();
    let blocks = parse_markdown(markdown);

    for (block_idx, block) in blocks.into_iter().enumerate() {
        match block {
            MdBlock::Heading { level, spans } => {
                if block_idx > 0 {
                    ui.add_space(6.0);
                }
                let (size, show_rule) = match level {
                    1 => ((base + 3.0).round(), true),
                    2 => ((base + 1.5).round(), true),
                    _ => ((base + 0.5).round(), false),
                };
                let bold_spans = force_bold(spans);
                render_spans(ui, &bold_spans, size, pal.text_primary, pal);
                if show_rule {
                    ui.add_space(2.0);
                    ui.separator();
                }
                ui.add_space(4.0);
            }
            MdBlock::Paragraph(spans) => {
                render_spans(ui, &spans, base, pal.text_primary, pal);
                ui.add_space(6.0);
            }
            MdBlock::BulletItem {
                indent,
                marker,
                spans,
            } => {
                let left_pad = (indent.min(4) as f32) * 14.0;
                let marker_w = if marker.len() > 2 { 20.0 } else { 14.0 };
                ui.horizontal_top(|ui| {
                    if left_pad > 0.0 {
                        ui.add_space(left_pad);
                    }
                    ui.add_sized(
                        [marker_w, base + 4.0],
                        egui::Label::new(RichText::new(&marker).size(base).color(if indent == 0 {
                            pal.accent
                        } else {
                            pal.text_muted
                        })),
                    );
                    ui.vertical(|ui| {
                        render_spans(ui, &spans, base, pal.text_primary, pal);
                    });
                });
                ui.add_space(3.0);
            }
            MdBlock::BlockQuote(spans) => {
                let resp = egui::Frame::NONE
                    .inner_margin(Margin {
                        left: 10,
                        right: 4,
                        top: 2,
                        bottom: 2,
                    })
                    .show(ui, |ui| {
                        render_spans(ui, &spans, base, pal.text_muted, pal);
                    });
                let rect = resp.response.rect;
                let bar = egui::Rect::from_min_max(
                    egui::pos2(rect.left() + 1.0, rect.top() + 1.0),
                    egui::pos2(rect.left() + 4.0, rect.bottom() - 1.0),
                );
                ui.painter()
                    .rect_filled(bar, CornerRadius::same(2), pal.accent);
                ui.add_space(6.0);
            }
            MdBlock::CodeBlock { lang: _, code } => {
                egui::Frame::NONE
                    .fill(pal.surface)
                    .stroke(Stroke::new(1.0_f32, pal.border))
                    .corner_radius(6)
                    .inner_margin(Margin::same(8))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        egui::ScrollArea::horizontal()
                            .id_salt(ui.id().with(("md_code", block_idx)))
                            .show(ui, |ui| {
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(&code)
                                            .font(FontId::new(
                                                (base - 0.5).max(10.0),
                                                FontFamily::Monospace,
                                            ))
                                            .color(pal.text_primary),
                                    )
                                    .wrap_mode(egui::TextWrapMode::Extend),
                                );
                            });
                    });
                ui.add_space(6.0);
            }
            MdBlock::Table { headers, rows } => {
                egui::Frame::NONE
                    .fill(pal.surface)
                    .stroke(Stroke::new(1.0_f32, pal.border))
                    .corner_radius(6)
                    .inner_margin(Margin::same(8))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        egui::ScrollArea::horizontal()
                            .id_salt(ui.id().with(("md_table_scroll", block_idx)))
                            .show(ui, |ui| {
                                egui::Grid::new(ui.id().with(("md_table", block_idx)))
                                    .striped(true)
                                    .spacing([14.0, 5.0])
                                    .show(ui, |ui| {
                                        for cell in &headers {
                                            let bold_cell = force_bold(cell.clone());
                                            render_table_cell(
                                                ui,
                                                &bold_cell,
                                                (base - 0.5).max(10.5),
                                                pal.text_primary,
                                                pal,
                                            );
                                        }
                                        ui.end_row();
                                        for row in &rows {
                                            for cell in row {
                                                render_table_cell(
                                                    ui,
                                                    cell,
                                                    (base - 0.5).max(10.5),
                                                    pal.text_primary,
                                                    pal,
                                                );
                                            }
                                            ui.end_row();
                                        }
                                    });
                            });
                    });
                ui.add_space(6.0);
            }
            MdBlock::Rule => {
                ui.add_space(4.0);
                ui.separator();
                ui.add_space(4.0);
            }
        }
    }
}

fn force_bold(spans: Vec<MdSpan>) -> Vec<MdSpan> {
    spans
        .into_iter()
        .map(|s| match s {
            MdSpan::Text {
                text, italic, code, ..
            } => MdSpan::Text {
                text,
                bold: true,
                italic,
                code,
            },
            MdSpan::Link {
                label, url, italic, ..
            } => MdSpan::Link {
                label,
                url,
                bold: true,
                italic,
            },
        })
        .collect()
}

fn build_layout_job(
    spans: &[MdSpan],
    size: f32,
    color: Color32,
    pal: Palette,
    max_width: f32,
) -> LayoutJob {
    let mut job = LayoutJob::default();
    job.wrap.max_width = max_width.max(60.0);
    for span in spans {
        if let MdSpan::Text {
            text,
            bold,
            italic,
            code,
        } = span
        {
            if *code {
                let chip_text = format!(" {text} ");
                job.append(
                    &chip_text,
                    0.0,
                    TextFormat {
                        font_id: FontId::new((size - 0.5).max(10.0), FontFamily::Monospace),
                        color: pal.text_primary,
                        background: pal.surface_hover,
                        italics: *italic,
                        ..Default::default()
                    },
                );
            } else {
                let family = if *bold {
                    crate::fonts::semibold_family()
                } else {
                    FontFamily::Proportional
                };
                job.append(
                    text,
                    0.0,
                    TextFormat {
                        font_id: FontId::new(size, family),
                        color,
                        italics: *italic,
                        ..Default::default()
                    },
                );
            }
        }
    }
    job
}

fn render_spans(ui: &mut egui::Ui, spans: &[MdSpan], size: f32, color: Color32, pal: Palette) {
    let has_links = spans.iter().any(|s| matches!(s, MdSpan::Link { .. }));
    if !has_links {
        let job = build_layout_job(spans, size, color, pal, ui.available_width());
        ui.label(job);
        return;
    }

    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        let mut pending = Vec::new();
        let flush = |ui: &mut egui::Ui, buf: &mut Vec<MdSpan>| {
            if !buf.is_empty() {
                let job = build_layout_job(buf, size, color, pal, ui.available_width());
                ui.label(job);
                buf.clear();
            }
        };
        for span in spans {
            match span {
                MdSpan::Link {
                    label, url, bold, ..
                } => {
                    flush(ui, &mut pending);
                    let mut rt = RichText::new(label).size(size).color(pal.accent);
                    if *bold {
                        rt = rt.family(crate::fonts::semibold_family());
                    }
                    ui.hyperlink_to(rt, url);
                }
                other => pending.push(other.clone()),
            }
        }
        flush(ui, &mut pending);
    });
}

fn render_table_cell(ui: &mut egui::Ui, spans: &[MdSpan], size: f32, color: Color32, pal: Palette) {
    let has_links = spans.iter().any(|s| matches!(s, MdSpan::Link { .. }));
    if !has_links {
        let job = build_layout_job(spans, size, color, pal, 280.0);
        ui.label(job);
    } else {
        render_spans(ui, spans, size, color, pal);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_headings_nested_bullets_and_bold_with_inline_code() {
        let md = "# Title\n\n## What's New\n\n- **Modern Cross-Platform Typography (`adm-gui` & `adm-setup`)**\n  - Bundled **Inter** and `JetBrains Mono`.\n";
        let blocks = parse_markdown(md);
        assert_eq!(blocks.len(), 4);
        assert_eq!(
            blocks[0],
            MdBlock::Heading {
                level: 1,
                spans: vec![MdSpan::Text {
                    text: "Title".into(),
                    bold: false,
                    italic: false,
                    code: false,
                }]
            }
        );
        assert!(matches!(blocks[1], MdBlock::Heading { level: 2, .. }));
        assert_eq!(
            blocks[2],
            MdBlock::BulletItem {
                indent: 0,
                marker: "•".into(),
                spans: vec![
                    MdSpan::Text {
                        text: "Modern Cross-Platform Typography (".into(),
                        bold: true,
                        italic: false,
                        code: false,
                    },
                    MdSpan::Text {
                        text: "adm-gui".into(),
                        bold: true,
                        italic: false,
                        code: true,
                    },
                    MdSpan::Text {
                        text: " & ".into(),
                        bold: true,
                        italic: false,
                        code: false,
                    },
                    MdSpan::Text {
                        text: "adm-setup".into(),
                        bold: true,
                        italic: false,
                        code: true,
                    },
                    MdSpan::Text {
                        text: ")".into(),
                        bold: true,
                        italic: false,
                        code: false,
                    },
                ],
            }
        );
        assert!(matches!(
            blocks[3],
            MdBlock::BulletItem { indent: 1, ref marker, .. } if marker == "◦"
        ));
    }

    #[test]
    fn parses_tables_code_blocks_blockquotes_and_rules() {
        let md = "| Platform | File |\n| :--- | :--- |\n| **Windows** | `Setup.exe` |\n\n> Note here\n\n---\n\n```sh\necho hi\n```\n";
        let blocks = parse_markdown(md);
        assert_eq!(blocks.len(), 4);
        assert!(
            matches!(blocks[0], MdBlock::Table { ref headers, ref rows } if headers.len() == 2 && rows.len() == 1)
        );
        assert!(matches!(blocks[1], MdBlock::BlockQuote(_)));
        assert_eq!(blocks[2], MdBlock::Rule);
        assert_eq!(
            blocks[3],
            MdBlock::CodeBlock {
                lang: "sh".into(),
                code: "echo hi".into(),
            }
        );
    }

    #[test]
    fn parses_links_bare_urls_and_rejects_unsafe_schemes() {
        let spans = parse_inline(
            "By [Author](https://github.com/kazishuvo22), see https://example.com. Bad [x](javascript:alert(1)).",
        );
        assert!(spans.iter().any(|s| matches!(
            s,
            MdSpan::Link { label, url, .. }
            if label == "Author" && url == "https://github.com/kazishuvo22"
        )));
        assert!(spans.iter().any(|s| matches!(
            s,
            MdSpan::Link { label, url, .. }
            if label == "https://example.com" && url == "https://example.com"
        )));
        assert!(!spans.iter().any(|s| matches!(
            s,
            MdSpan::Link { url, .. } if url.contains("javascript:")
        )));
    }

    #[test]
    fn preserves_snake_case_and_multibyte_utf8() {
        let spans = parse_inline("Check `my_var`, plain_snake_name, and 한글 — *italic*!");
        assert!(spans.iter().any(|s| matches!(
            s,
            MdSpan::Text { text, italic: false, .. } if text.contains("plain_snake_name")
        )));
        assert!(spans.iter().any(|s| matches!(
            s,
            MdSpan::Text { text, italic: false, .. } if text.contains("한글 — ")
        )));
        assert!(spans.iter().any(|s| matches!(
            s,
            MdSpan::Text { text, italic: true, .. } if text == "italic"
        )));
    }
}
