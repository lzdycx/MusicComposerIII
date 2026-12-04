//! Markdown → 安全 HTML 片段渲染（纯 Rust，只依赖 std）。
//!
//! 用途：把编曲 Agent 的回复正文和「关于」对话框的内容渲染成 HTML 片段。
//!
//! 安全约定：输出里只有本模块自己生成的标签，所有文本和属性值都经过
//! [`escape_html`] 转义；原始 HTML（`<script>`、`<div>`、注释等）一律当普通文本显示，
//! 不做任何透传。链接与图片只接受 `http://`、`https://`、`mailto:` 三种协议，
//! 其余协议（`javascript:`、`data:`、`vbscript:`、`file:` 等）按纯文本输出。
//!
//! 支持范围：CommonMark 常用子集（ATX 标题、分隔线、围栏代码、引用、有序 / 无序列表、
//! 段落、转义、代码段、强调、链接、图片、尖括号自动链接、硬换行）以及 GFM 表格与任务列表。

/// HTML 转义：把 `& < > " '` 换成实体。
pub fn escape_html(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        push_escaped_char(&mut out, c);
    }
    out
}

/// 把 Markdown 渲染成 HTML 片段（空输入 → 空字符串；结果去除首尾空白，无外层包裹元素）。
pub fn render(md: &str) -> String {
    let cleaned = clean_input(md);
    let lines: Vec<&str> = cleaned.split('\n').collect();
    parse_blocks(&lines).join("\n").trim().to_string()
}

// ---------------------------------------------------------------------------
// 基础工具
// ---------------------------------------------------------------------------

/// 转义单个字符
fn push_escaped_char(out: &mut String, c: char) {
    match c {
        '&' => out.push_str("&amp;"),
        '<' => out.push_str("&lt;"),
        '>' => out.push_str("&gt;"),
        '"' => out.push_str("&quot;"),
        '\'' => out.push_str("&#39;"),
        _ => out.push(c),
    }
}

/// 转义整段文本
fn push_escaped_str(out: &mut String, s: &str) {
    for c in s.chars() {
        push_escaped_char(out, c);
    }
}

/// 清洗输入：统一换行符，去掉除 `\n`、`\t` 之外的 ASCII 控制字符。
fn clean_input(md: &str) -> String {
    let mut out = String::with_capacity(md.len());
    let mut chars = md.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\r' => {
                // CRLF 只算一个换行
                if chars.peek() == Some(&'\n') {
                    chars.next();
                }
                out.push('\n');
            }
            '\n' | '\t' => out.push(c),
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
    out
}

/// 取字节下标 `i` 之后的字符（`i` 必须落在字符边界上）
fn char_after(s: &str, i: usize) -> Option<char> {
    s.get(i..).and_then(|r| r.chars().next())
}

/// 取字节下标 `i` 之前的字符
fn char_before(s: &str, i: usize) -> Option<char> {
    s.get(..i).and_then(|r| r.chars().next_back())
}

/// 标点判定：ASCII 标点，或非 ASCII 的「非字母数字、非空白、非控制」字符（如中文标点）
fn is_punct(c: char) -> bool {
    if c.is_ascii() {
        c.is_ascii_punctuation()
    } else {
        !c.is_alphanumeric() && !c.is_whitespace() && !c.is_control()
    }
}

/// 行首缩进宽度（空格 1 列，制表符 4 列）
fn indent_width(s: &str) -> usize {
    let mut w = 0usize;
    for c in s.chars() {
        match c {
            ' ' => w += 1,
            '\t' => w += 4,
            _ => break,
        }
    }
    w
}

/// 字符串按列宽计（制表符算 4 列，其余每字符 1 列）
fn columns_of(s: &str) -> usize {
    let mut w = 0usize;
    for c in s.chars() {
        w += if c == '\t' { 4 } else { 1 };
    }
    w
}

/// 去掉行首最多 `n` 列缩进（不足则去掉已有缩进），返回剩余部分
fn strip_cols(s: &str, n: usize) -> &str {
    let mut w = 0usize;
    let mut idx = 0usize;
    for (bi, c) in s.char_indices() {
        if w >= n {
            idx = bi;
            break;
        }
        match c {
            ' ' => w += 1,
            '\t' => w += 4,
            _ => {
                idx = bi;
                break;
            }
        }
        idx = bi + c.len_utf8();
    }
    &s[idx..]
}

// ---------------------------------------------------------------------------
// 块级解析
// ---------------------------------------------------------------------------

/// 把若干行解析成一组顶层块（每个元素是一个块标签，不含首尾换行）
fn parse_blocks(lines: &[&str]) -> Vec<String> {
    parse_blocks_at(lines, 0)
}

/// 块级解析主体；`depth` 限制引用 / 列表的嵌套层数，防止恶意输入把栈打爆。
fn parse_blocks_at(lines: &[&str], depth: u8) -> Vec<String> {
    if depth > 24 {
        // 超过层数上限：剩下的内容整体按普通段落输出（依旧全部转义）
        let text = lines.join("\n");
        let text = text.trim();
        if text.is_empty() {
            return Vec::new();
        }
        return vec![format!("<p>{}</p>", inline(text))];
    }
    let mut out: Vec<String> = Vec::new();
    let mut i = 0usize;
    while i < lines.len() {
        let line = lines[i];
        if line.trim().is_empty() {
            i += 1;
            continue;
        }

        // 围栏代码块
        if let Some((ch, n, info)) = fence_start(line) {
            let mut code = String::new();
            let mut j = i + 1;
            while j < lines.len() {
                let t = lines[j].trim_start();
                if is_closing_fence(t, ch, n) {
                    j += 1;
                    break;
                }
                code.push_str(lines[j]);
                code.push('\n');
                j += 1;
            }
            let mut html = String::from("<pre><code");
            if let Some(lang) = lang_of(&info) {
                html.push_str(" class=\"language-");
                html.push_str(&lang);
                html.push('"');
            }
            html.push('>');
            html.push_str(&escape_html(&code));
            html.push_str("</code></pre>");
            out.push(html);
            i = j;
            continue;
        }

        // ATX 标题
        if let Some((level, text)) = parse_heading(line) {
            let inner = inline(text);
            out.push(format!("<h{}>{}</h{}>", level, inner, level));
            i += 1;
            continue;
        }

        // 分隔线
        if is_hr(line) {
            out.push("<hr>".to_string());
            i += 1;
            continue;
        }

        // 引用块：剥一层 `>` 后递归
        if is_quote_line(line) {
            let mut inner_lines: Vec<String> = Vec::new();
            while i < lines.len() && is_quote_line(lines[i]) {
                inner_lines.push(strip_quote(lines[i]).to_string());
                i += 1;
            }
            let refs: Vec<&str> = inner_lines.iter().map(|s| s.as_str()).collect();
            let inner = parse_blocks_at(&refs, depth + 1).join("\n");
            if inner.is_empty() {
                out.push("<blockquote></blockquote>".to_string());
            } else {
                out.push(format!("<blockquote>\n{}\n</blockquote>", inner));
            }
            continue;
        }

        // GFM 表格
        if i + 1 < lines.len() && is_table_pair(line, lines[i + 1]) {
            let (html, next) = render_table(lines, i);
            out.push(html);
            i = next;
            continue;
        }

        // 列表
        if parse_marker(line).is_some() {
            let (html, next) = render_list(lines, i, depth);
            out.push(html);
            i = next;
            continue;
        }

        // 段落
        let mut para: Vec<&str> = vec![line];
        let mut j = i + 1;
        while j < lines.len() && !lines[j].trim().is_empty() && !starts_block(lines, j) {
            para.push(lines[j]);
            j += 1;
        }
        out.push(format!("<p>{}</p>", inline(&paragraph_text(&para))));
        i = j;
    }
    out
}

/// 把段落各行拼成待解析的文本：保留软换行，硬换行（行尾两个空格或反斜杠）换成哨兵 `\u{1}`。
fn paragraph_text(lines: &[&str]) -> String {
    let mut out = String::new();
    for (idx, raw) in lines.iter().enumerate() {
        let trimmed = raw.trim_end_matches(|c: char| c == ' ' || c == '\t');
        let trailing_spaces = raw.len() - trimmed.len();
        let mut content = trimmed;
        let mut hard = trailing_spaces >= 2;
        if !hard && content.ends_with('\\') && !content.ends_with("\\\\") {
            content = &content[..content.len() - 1];
            hard = true;
        }
        out.push_str(content);
        if idx + 1 < lines.len() {
            out.push(if hard { '\u{1}' } else { '\n' });
        }
    }
    out
}

/// 该行是否是新的块级开头（用于结束段落）
fn starts_block(lines: &[&str], i: usize) -> bool {
    let l = lines[i];
    if l.trim().is_empty() {
        return true;
    }
    if parse_heading(l).is_some() || is_hr(l) || fence_start(l).is_some() || is_quote_line(l) {
        return true;
    }
    if parse_marker(l).is_some() {
        return true;
    }
    i + 1 < lines.len() && is_table_pair(l, lines[i + 1])
}

// --- 标题 ---

/// ATX 标题：`#` 到 `######`，要求 `#` 后有空白；结尾的 `#` 串去掉。
fn parse_heading(line: &str) -> Option<(usize, &str)> {
    if indent_width(line) > 3 {
        return None;
    }
    let t = line.trim_start_matches(|c: char| c == ' ' || c == '\t');
    let b = t.as_bytes();
    let mut n = 0usize;
    while n < b.len() && b[n] == b'#' {
        n += 1;
    }
    if n == 0 || n > 6 {
        return None;
    }
    let rest = &t[n..];
    if !rest.is_empty() && !rest.starts_with(' ') && !rest.starts_with('\t') {
        return None;
    }
    let mut text = rest.trim();
    let tb = text.as_bytes();
    let mut e = text.len();
    while e > 0 && tb[e - 1] == b'#' {
        e -= 1;
    }
    if e == 0 {
        text = "";
    } else if e < text.len() && (tb[e - 1] == b' ' || tb[e - 1] == b'\t') {
        text = text[..e].trim_end();
    }
    Some((n, text))
}

// --- 分隔线 ---

/// 分隔线：整行只有 `-`、`*` 或 `_`（允许中间夹空格），至少 3 个。
fn is_hr(line: &str) -> bool {
    if indent_width(line) > 3 {
        return false;
    }
    let t = line.trim();
    if t.len() < 3 {
        return false;
    }
    let mut marker: Option<char> = None;
    let mut count = 0usize;
    for c in t.chars() {
        match c {
            ' ' | '\t' => continue,
            '-' | '*' | '_' => match marker {
                None => {
                    marker = Some(c);
                    count += 1;
                }
                Some(m) if m == c => count += 1,
                _ => return false,
            },
            _ => return false,
        }
    }
    count >= 3
}

// --- 围栏代码块 ---

/// 围栏开始：返回（围栏字符，长度，info 串）。
fn fence_start(line: &str) -> Option<(char, usize, String)> {
    let t = line.trim_start_matches(|c: char| c == ' ' || c == '\t');
    let ch = t.chars().next()?;
    if ch != '`' && ch != '~' {
        return None;
    }
    let mut n = 0usize;
    for c in t.chars() {
        if c == ch {
            n += 1;
        } else {
            break;
        }
    }
    if n < 3 {
        return None;
    }
    let info = t[n..].trim();
    // 反引号围栏的 info 串里不能再出现反引号
    if ch == '`' && info.contains('`') {
        return None;
    }
    Some((ch, n, info.to_string()))
}

/// 是否是结束围栏：同字符、长度不短于开始围栏、其后只有空白。
fn is_closing_fence(t: &str, ch: char, n: usize) -> bool {
    let mut count = 0usize;
    for c in t.chars() {
        if c == ch {
            count += 1;
        } else {
            break;
        }
    }
    if count < n {
        return false;
    }
    // 前 count 个字节都是 ASCII，可以安全切片
    t[count..].trim().is_empty()
}

/// info 串的第一个词 → 语言名（小写，只保留字母数字与 `-` `_` `+`）。
fn lang_of(info: &str) -> Option<String> {
    let word = info.split_whitespace().next()?;
    let lang: String = word
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '+'))
        .collect();
    if lang.is_empty() {
        None
    } else {
        Some(lang.to_ascii_lowercase())
    }
}

// --- 引用块 ---

/// 是否是引用行（允许前导空白）
fn is_quote_line(line: &str) -> bool {
    line.trim_start_matches(|c: char| c == ' ' || c == '\t')
        .starts_with('>')
}

/// 剥掉一层引用标记：`>` 及其后一个空格
fn strip_quote(line: &str) -> &str {
    let t = line.trim_start_matches(|c: char| c == ' ' || c == '\t');
    let rest = t.strip_prefix('>').unwrap_or(t);
    rest.strip_prefix(' ').unwrap_or(rest)
}

// --- 列表 ---

/// 列表项的起始标记信息
#[derive(Clone, Copy)]
struct Marker {
    /// 标记所在列的缩进
    indent: usize,
    ordered: bool,
    /// 有序列表的起始编号
    num: u64,
    /// 内容在原始行里的字节下标
    content_start: usize,
}

/// 解析行首的列表标记（`-` `*` `+` 或 `1.` / `1)`），标记后必须是空白或行尾。
fn parse_marker(line: &str) -> Option<Marker> {
    let indent = indent_width(line);
    let ws_bytes = line.len()
        - line
            .trim_start_matches(|c: char| c == ' ' || c == '\t')
            .len();
    let rest = &line[ws_bytes..];
    let b = rest.as_bytes();
    if b.is_empty() {
        return None;
    }

    let (ordered, num, marker_len) = if matches!(b[0], b'-' | b'*' | b'+') {
        (false, 0u64, 1usize)
    } else if b[0].is_ascii_digit() {
        let mut n = 0usize;
        while n < b.len() && b[n].is_ascii_digit() {
            n += 1;
        }
        if n > 9 || n >= b.len() {
            return None;
        }
        if b[n] != b'.' && b[n] != b')' {
            return None;
        }
        let num = rest[..n].parse::<u64>().unwrap_or(1).min(999_999_999);
        (true, num, n + 1)
    } else {
        return None;
    };

    // 标记后必须是行尾或空白
    if marker_len < b.len() && b[marker_len] != b' ' && b[marker_len] != b'\t' {
        return None;
    }
    // 跳过标记后的空白，作为内容起点
    let mut cs = marker_len;
    while cs < b.len() && (b[cs] == b' ' || b[cs] == b'\t') {
        cs += 1;
    }
    Some(Marker {
        indent,
        ordered,
        num,
        content_start: ws_bytes + cs,
    })
}

/// 任务列表标记：`[ ]` / `[x]` / `[X]`，返回是否勾选，并把这些字符从行首去掉。
fn take_task(item: &mut Vec<String>) -> Option<bool> {
    let first = item.first()?;
    let trimmed = first.trim_start_matches(|c: char| c == ' ' || c == '\t');
    let b = trimmed.as_bytes();
    if b.len() < 3 || b[0] != b'[' || b[2] != b']' {
        return None;
    }
    let mark = b[1];
    if mark != b' ' && mark != b'x' && mark != b'X' {
        return None;
    }
    if b.len() > 3 && b[3] != b' ' && b[3] != b'\t' {
        return None;
    }
    let rest = if b.len() > 3 {
        trimmed[4..].trim_start_matches(|c: char| c == ' ' || c == '\t')
    } else {
        ""
    };
    item[0] = rest.to_string();
    Some(mark != b' ')
}

/// 渲染一个列表块，返回（HTML，下一个待处理行号）
fn render_list(lines: &[&str], start: usize, depth: u8) -> (String, usize) {
    let first = match parse_marker(lines[start]) {
        Some(m) => m,
        None => return (String::new(), start + 1),
    };
    let base_indent = first.indent;
    let ordered = first.ordered;
    let mut items: Vec<Vec<String>> = Vec::new();
    let mut loose = false;
    let mut i = start;

    while i < lines.len() {
        let m = match parse_marker(lines[i]) {
            Some(m) if m.indent == base_indent && m.ordered == ordered => m,
            _ => break,
        };
        let content_cols = columns_of(&lines[i][..m.content_start]);
        let mut item: Vec<String> = vec![lines[i][m.content_start..].to_string()];
        i += 1;

        // 收集缩进更深的续行（嵌套列表、引用、代码等）
        let mut pending_blank = 0usize;
        while i < lines.len() {
            let l = lines[i];
            if l.trim().is_empty() {
                pending_blank += 1;
                i += 1;
                continue;
            }
            let ind = indent_width(l);
            if let Some(nm) = parse_marker(l) {
                if nm.indent <= base_indent {
                    break;
                }
            } else if ind <= base_indent {
                break;
            }
            if pending_blank > 0 {
                for _ in 0..pending_blank {
                    item.push(String::new());
                }
                loose = true;
                pending_blank = 0;
            }
            item.push(strip_cols(l, content_cols).to_string());
            i += 1;
        }
        if pending_blank > 0 {
            // 隔开两个同类列表项才算松散；列表收尾处的空行不算
            if let Some(nm) = lines.get(i).and_then(|l| parse_marker(l)) {
                if nm.indent == base_indent && nm.ordered == ordered {
                    loose = true;
                }
            }
        }
        items.push(item);
    }

    if items.is_empty() {
        return (String::new(), i);
    }

    let mut html = String::new();
    if ordered {
        if first.num != 1 {
            html.push_str(&format!("<ol start=\"{}\">", first.num));
        } else {
            html.push_str("<ol>");
        }
    } else {
        html.push_str("<ul>");
    }
    html.push('\n');

    let mut li_html: Vec<String> = Vec::new();
    for mut item in items {
        let task = take_task(&mut item);
        let refs: Vec<&str> = item.iter().map(|s| s.as_str()).collect();
        let inner = parse_blocks_at(&refs, depth + 1);
        // 紧凑列表且只有一段时去掉 <p> 包裹；含多个块时保留段落
        let body = if !loose && inner.len() == 1 {
            match inner[0]
                .strip_prefix("<p>")
                .and_then(|s| s.strip_suffix("</p>"))
            {
                Some(t) => t.to_string(),
                None => inner[0].clone(),
            }
        } else {
            inner.join("\n")
        };
        let mut li = String::from("<li>");
        match task {
            Some(true) => li.push_str("<input type=\"checkbox\" checked disabled> "),
            Some(false) => li.push_str("<input type=\"checkbox\" disabled> "),
            None => {}
        }
        li.push_str(&body);
        li.push_str("</li>");
        li_html.push(li);
    }
    html.push_str(&li_html.join("\n"));
    html.push('\n');
    html.push_str(if ordered { "</ol>" } else { "</ul>" });
    (html, i)
}

// --- GFM 表格 ---

/// 列对齐方式
#[derive(Clone, Copy, PartialEq)]
enum Align {
    None,
    Left,
    Center,
    Right,
}

/// 对齐方式对应的属性串（无对齐时为空）
fn align_attr(a: Align) -> &'static str {
    match a {
        Align::Left => " align=\"left\"",
        Align::Center => " align=\"center\"",
        Align::Right => " align=\"right\"",
        Align::None => "",
    }
}

/// 按未转义的 `|` 切分一行表格，去掉首尾空单元（首尾竖线造成），每个单元 trim。
fn split_row(line: &str) -> Vec<String> {
    let mut cells: Vec<String> = Vec::new();
    let mut cur = String::new();
    let mut escaped = false;
    for c in line.trim().chars() {
        if escaped {
            cur.push('\\');
            cur.push(c);
            escaped = false;
            continue;
        }
        match c {
            '\\' => escaped = true,
            '|' => {
                cells.push(cur.trim().to_string());
                cur.clear();
            }
            _ => cur.push(c),
        }
    }
    if escaped {
        cur.push('\\');
    }
    cells.push(cur.trim().to_string());
    if cells.len() > 1 && cells.first().map(|s| s.is_empty()).unwrap_or(false) {
        cells.remove(0);
    }
    if cells.len() > 1 && cells.last().map(|s| s.is_empty()).unwrap_or(false) {
        cells.pop();
    }
    cells
}

/// 解析表格分隔行，返回每列对齐方式；不是合法分隔行时返回 `None`。
fn parse_table_delim(line: &str) -> Option<Vec<Align>> {
    if !line.contains('|') {
        return None;
    }
    let cells = split_row(line);
    if cells.is_empty() {
        return None;
    }
    let mut aligns = Vec::with_capacity(cells.len());
    for cell in &cells {
        let t = cell.trim();
        if t.is_empty() {
            return None;
        }
        let left = t.starts_with(':');
        let right = t.ends_with(':');
        let core = t.trim_start_matches(':').trim_end_matches(':');
        if core.is_empty() || !core.chars().all(|c| c == '-') {
            return None;
        }
        aligns.push(if left && right {
            Align::Center
        } else if left {
            Align::Left
        } else if right {
            Align::Right
        } else {
            Align::None
        });
    }
    Some(aligns)
}

/// 表头行 + 分隔行是否构成表格
fn is_table_pair(header: &str, delim: &str) -> bool {
    if !header.contains('|') {
        return false;
    }
    match parse_table_delim(delim) {
        Some(aligns) => aligns.len() == split_row(header).len(),
        None => false,
    }
}

/// 渲染表格，返回（HTML，下一个待处理行号）
fn render_table(lines: &[&str], start: usize) -> (String, usize) {
    let header = split_row(lines[start]);
    let aligns = parse_table_delim(lines[start + 1]).unwrap_or_default();
    let width = header.len();
    let mut rows: Vec<Vec<String>> = Vec::new();
    let mut i = start + 2;
    while i < lines.len() {
        let l = lines[i];
        if l.trim().is_empty() || !l.contains('|') {
            break;
        }
        let mut cells = split_row(l);
        cells.truncate(width);
        while cells.len() < width {
            cells.push(String::new());
        }
        rows.push(cells);
        i += 1;
    }

    let mut html = String::from("<table>\n<thead>\n<tr>");
    for (idx, cell) in header.iter().enumerate() {
        html.push_str("<th");
        if let Some(a) = aligns.get(idx) {
            html.push_str(align_attr(*a));
        }
        html.push('>');
        html.push_str(&inline(cell.trim()));
        html.push_str("</th>");
    }
    html.push_str("</tr>\n</thead>\n");

    if rows.is_empty() {
        html.push_str("<tbody>\n</tbody>\n</table>");
    } else {
        html.push_str("<tbody>\n");
        for (ri, row) in rows.iter().enumerate() {
            if ri > 0 {
                html.push('\n');
            }
            html.push_str("<tr>");
            for cell in row.iter() {
                html.push_str("<td>");
                html.push_str(&inline(cell.trim()));
                html.push_str("</td>");
            }
            html.push_str("</tr>");
        }
        html.push_str("\n</tbody>\n</table>");
    }
    (html, i)
}

// ---------------------------------------------------------------------------
// 行内解析
// ---------------------------------------------------------------------------

/// 解析一段行内文本
fn inline(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 16);
    inline_into(s, &mut out, 0);
    out
}

/// 行内解析主体；`depth` 限制递归深度，防止恶意嵌套把栈打爆。
fn inline_into(s: &str, out: &mut String, depth: u8) {
    if depth > 16 {
        push_escaped_str(out, s);
        return;
    }
    let b = s.as_bytes();
    let mut i = 0usize;
    let mut text = 0usize; // 尚未冲刷的纯文本起点
    while i < b.len() {
        let c = b[i];
        match c {
            // 反斜杠转义 ASCII 标点
            b'\\' => {
                if i + 1 < b.len() {
                    let ch = match char_after(s, i + 1) {
                        Some(ch) => ch,
                        None => {
                            i += 1;
                            continue;
                        }
                    };
                    if ch.is_ascii_punctuation() {
                        push_escaped_str(out, &s[text..i]);
                        push_escaped_char(out, ch);
                        i = i + 1 + ch.len_utf8();
                        text = i;
                        continue;
                    }
                }
                i += 1;
            }
            // 代码段
            b'`' => {
                if let Some((end, code)) = parse_code_span(s, i) {
                    push_escaped_str(out, &s[text..i]);
                    out.push_str("<code>");
                    push_escaped_str(out, &code);
                    out.push_str("</code>");
                    i = end;
                    text = i;
                } else {
                    i += 1;
                }
            }
            // 图片
            b'!' if b.get(i + 1) == Some(&b'[') => {
                if let Some((end, alt, url, title)) = parse_link(s, i + 1) {
                    push_escaped_str(out, &s[text..i]);
                    if safe_url(&url) {
                        out.push_str("<img src=\"");
                        push_escaped_str(out, &url);
                        out.push_str("\" alt=\"");
                        push_escaped_str(out, &alt);
                        out.push('"');
                        if let Some(t) = title.as_deref() {
                            out.push_str(" title=\"");
                            push_escaped_str(out, t);
                            out.push('"');
                        }
                        out.push('>');
                    } else {
                        // 不安全的协议：整段按纯文本输出
                        push_escaped_str(out, &s[i..end]);
                    }
                    i = end;
                    text = i;
                } else {
                    i += 1;
                }
            }
            // 链接
            b'[' => {
                if let Some((end, label, url, title)) = parse_link(s, i) {
                    push_escaped_str(out, &s[text..i]);
                    if safe_url(&url) {
                        out.push_str("<a href=\"");
                        push_escaped_str(out, &url);
                        out.push('"');
                        if let Some(t) = title.as_deref() {
                            out.push_str(" title=\"");
                            push_escaped_str(out, t);
                            out.push('"');
                        }
                        out.push('>');
                        inline_into(label, out, depth + 1);
                        out.push_str("</a>");
                    } else {
                        push_escaped_str(out, &s[i..end]);
                    }
                    i = end;
                    text = i;
                } else {
                    i += 1;
                }
            }
            // 尖括号自动链接
            b'<' => {
                if let Some((end, inner)) = parse_autolink(s, i) {
                    push_escaped_str(out, &s[text..i]);
                    out.push_str("<a href=\"");
                    push_escaped_str(out, inner);
                    out.push_str("\">");
                    push_escaped_str(out, inner);
                    out.push_str("</a>");
                    i = end;
                    text = i;
                } else {
                    i += 1;
                }
            }
            // 强调 / 加粗 / 斜体加粗
            b'*' | b'_' => {
                if let Some((end, content, kind)) = find_emphasis(s, i) {
                    push_escaped_str(out, &s[text..i]);
                    emit_emphasis(out, kind, content, depth);
                    i = end;
                    text = i;
                } else {
                    i += 1;
                }
            }
            // 删除线
            b'~' => {
                if let Some((end, content)) = find_del(s, i) {
                    push_escaped_str(out, &s[text..i]);
                    out.push_str("<del>");
                    inline_into(content, out, depth + 1);
                    out.push_str("</del>");
                    i = end;
                    text = i;
                } else {
                    i += 1;
                }
            }
            // 软换行
            b'\n' => {
                push_escaped_str(out, &s[text..i]);
                out.push('\n');
                i += 1;
                text = i;
            }
            // 硬换行哨兵
            0x01 => {
                push_escaped_str(out, &s[text..i]);
                out.push_str("<br>\n");
                i += 1;
                text = i;
            }
            _ => i += 1,
        }
    }
    push_escaped_str(out, &s[text..]);
}

/// 代码段：1..n 个反引号；内容转义，若首尾各有一个空格且不全为空格则各去掉一个。
fn parse_code_span(s: &str, i: usize) -> Option<(usize, String)> {
    let b = s.as_bytes();
    let mut n = 0usize;
    while i + n < b.len() && b[i + n] == b'`' {
        n += 1;
    }
    if n == 0 {
        return None;
    }
    let mut j = i + n;
    while j < b.len() {
        if b[j] == b'`' {
            let mut m = 0usize;
            while j + m < b.len() && b[j + m] == b'`' {
                m += 1;
            }
            if m == n {
                let raw = &s[i + n..j];
                let mut content = String::with_capacity(raw.len());
                for c in raw.chars() {
                    content.push(if c == '\n' { ' ' } else { c });
                }
                if content.len() >= 2
                    && content.starts_with(' ')
                    && content.ends_with(' ')
                    && !content.trim().is_empty()
                {
                    content = content[1..content.len() - 1].to_string();
                }
                return Some((j + n, content));
            }
            j += m;
        } else {
            j += 1;
        }
    }
    None
}

/// 解析链接 / 图片：`[text](url "title")`，`i` 指向 `[`。
/// 返回（结束后字节下标，链接文字，URL，标题）。
fn parse_link(s: &str, i: usize) -> Option<(usize, &str, String, Option<String>)> {
    let b = s.as_bytes();
    if b.get(i) != Some(&b'[') {
        return None;
    }
    let mut k = i + 1;
    let mut depth = 1usize;
    while k < b.len() {
        match b[k] {
            b'\\' => {
                k += 2;
                continue;
            }
            b'`' => {
                if let Some((end, _)) = parse_code_span(s, k) {
                    k = end;
                    continue;
                }
            }
            b'[' => depth += 1,
            b']' => {
                depth -= 1;
                if depth == 0 {
                    break;
                }
            }
            _ => {}
        }
        k += 1;
    }
    if k >= b.len() || b[k] != b']' {
        return None;
    }
    let text_end = k;
    let after = k + 1;
    if b.get(after) != Some(&b'(') {
        return None;
    }
    let (end, url, title) = parse_link_tail(s, after)?;
    Some((end, &s[i + 1..text_end], url, title))
}

/// 解析链接尾部的 `(url "title")`，`paren` 指向 `(`。
fn parse_link_tail(s: &str, paren: usize) -> Option<(usize, String, Option<String>)> {
    let b = s.as_bytes();
    let mut i = paren + 1;
    while i < b.len() && matches!(b[i], b' ' | b'\t' | b'\n') {
        i += 1;
    }

    let mut url = String::new();
    if i < b.len() && b[i] == b'<' {
        // <带空格的地址>
        let start = i + 1;
        let mut j = start;
        while j < b.len() && b[j] != b'>' && b[j] != b'\n' {
            j += 1;
        }
        if j >= b.len() || b[j] != b'>' {
            return None;
        }
        url.push_str(&s[start..j]);
        i = j + 1;
    } else {
        // 裸地址：到空白或最外层 `)` 为止
        let mut depth = 0usize;
        while i < b.len() {
            let c = b[i];
            if c >= 0x80 {
                let ch = char_after(s, i)?;
                url.push(ch);
                i += ch.len_utf8();
                continue;
            }
            match c {
                b'\\' if i + 1 < b.len() => {
                    let ch = char_after(s, i + 1)?;
                    if ch.is_ascii_punctuation() {
                        url.push(ch);
                        i = i + 1 + ch.len_utf8();
                    } else {
                        url.push('\\');
                        i += 1;
                    }
                }
                b'(' => {
                    depth += 1;
                    url.push('(');
                    i += 1;
                }
                b')' => {
                    if depth == 0 {
                        break;
                    }
                    depth -= 1;
                    url.push(')');
                    i += 1;
                }
                b' ' | b'\t' | b'\n' => break,
                _ => {
                    url.push(c as char);
                    i += 1;
                }
            }
        }
    }

    while i < b.len() && matches!(b[i], b' ' | b'\t' | b'\n') {
        i += 1;
    }

    let mut title: Option<String> = None;
    if i < b.len() && (b[i] == b'"' || b[i] == b'\'') {
        let quote = b[i];
        i += 1;
        let mut t = String::new();
        while i < b.len() {
            let c = b[i];
            if c >= 0x80 {
                let ch = char_after(s, i)?;
                t.push(ch);
                i += ch.len_utf8();
                continue;
            }
            if c == b'\\' && i + 1 < b.len() {
                let ch = char_after(s, i + 1)?;
                t.push(ch);
                i = i + 1 + ch.len_utf8();
                continue;
            }
            if c == quote {
                i += 1;
                break;
            }
            t.push(c as char);
            i += 1;
        }
        title = Some(t);
        while i < b.len() && matches!(b[i], b' ' | b'\t' | b'\n') {
            i += 1;
        }
    }

    if i >= b.len() || b[i] != b')' {
        return None;
    }
    Some((i + 1, url, title))
}

/// 尖括号自动链接：`<https://…>` 之类；只接受安全协议。
fn parse_autolink(s: &str, i: usize) -> Option<(usize, &str)> {
    let b = s.as_bytes();
    let mut j = i + 1;
    while j < b.len() {
        let c = b[j];
        if c == b'>' {
            break;
        }
        if c >= 0x80 {
            return None;
        }
        if matches!(c, b' ' | b'\t' | b'\n' | b'<') {
            return None;
        }
        j += 1;
    }
    if j >= b.len() || b[j] != b'>' {
        return None;
    }
    let inner = &s[i + 1..j];
    if !safe_url(inner) {
        return None;
    }
    Some((j + 1, inner))
}

/// 地址白名单：只放行 http、https、mailto。
fn safe_url(url: &str) -> bool {
    let lower = url.trim().to_ascii_lowercase();
    lower.starts_with("http://") || lower.starts_with("https://") || lower.starts_with("mailto:")
}

/// 寻找强调的结束位置；返回（结束后下标，内容，层级 1=斜体 / 2=加粗 / 3=两者）。
fn find_emphasis(s: &str, i: usize) -> Option<(usize, &str, usize)> {
    let b = s.as_bytes();
    let d = b[i];
    let mut run = 0usize;
    while i + run < b.len() && b[i + run] == d {
        run += 1;
    }
    if run == 0 || run > 3 {
        return None;
    }
    if !left_flanking(s, i, run) {
        return None;
    }
    // 下划线不做词内强调：snake_case_name 保持字面
    if d == b'_' {
        if let Some(p) = char_before(s, i) {
            if p.is_alphanumeric() {
                return None;
            }
        }
    }

    let mut k = i + run;
    while k < b.len() {
        let c = b[k];
        if c == b'\\' {
            k += 2;
            continue;
        }
        if c == b'`' {
            if let Some((end, _)) = parse_code_span(s, k) {
                k = end;
            } else {
                k += 1;
            }
            continue;
        }
        if c == d {
            let mut crun = 0usize;
            while k + crun < b.len() && b[k + crun] == d {
                crun += 1;
            }
            if crun >= run && right_flanking(s, k, run) {
                let ok = if d == b'_' {
                    match char_after(s, k + crun) {
                        Some(n) => !n.is_alphanumeric(),
                        None => true,
                    }
                } else {
                    true
                };
                if ok && k > i + run {
                    return Some((k + run, &s[i + run..k], run));
                }
            }
            k += crun;
            continue;
        }
        k += 1;
    }
    None
}

/// 输出强调标签
fn emit_emphasis(out: &mut String, kind: usize, content: &str, depth: u8) {
    match kind {
        1 => {
            out.push_str("<em>");
            inline_into(content, out, depth + 1);
            out.push_str("</em>");
        }
        2 => {
            out.push_str("<strong>");
            inline_into(content, out, depth + 1);
            out.push_str("</strong>");
        }
        _ => {
            out.push_str("<em><strong>");
            inline_into(content, out, depth + 1);
            out.push_str("</strong></em>");
        }
    }
}

/// 寻找删除线 `~~…~~` 的结束位置。
fn find_del(s: &str, i: usize) -> Option<(usize, &str)> {
    let b = s.as_bytes();
    if b.get(i) != Some(&b'~') || b.get(i + 1) != Some(&b'~') {
        return None;
    }
    match char_after(s, i + 2) {
        Some(c) if !c.is_whitespace() => {}
        _ => return None,
    }
    let mut k = i + 2;
    while k + 1 < b.len() {
        if b[k] == b'~' && b[k + 1] == b'~' {
            if k > i + 2 {
                if let Some(p) = char_before(s, k) {
                    if !p.is_whitespace() {
                        return Some((k + 2, &s[i + 2..k]));
                    }
                }
            }
        }
        k += 1;
    }
    None
}

/// 左侧边界：后面不是空白，且（后面不是标点，或前面是空白 / 标点 / 行首）
fn left_flanking(s: &str, i: usize, run: usize) -> bool {
    let next = match char_after(s, i + run) {
        Some(c) => c,
        None => return false,
    };
    if next.is_whitespace() {
        return false;
    }
    if is_punct(next) {
        return match char_before(s, i) {
            Some(p) => p.is_whitespace() || is_punct(p),
            None => true,
        };
    }
    true
}

/// 右侧边界：前面不是空白，且（前面不是标点，或后面是空白 / 标点 / 行尾）
fn right_flanking(s: &str, i: usize, run: usize) -> bool {
    let prev = match char_before(s, i) {
        Some(c) => c,
        None => return false,
    };
    if prev.is_whitespace() {
        return false;
    }
    if is_punct(prev) {
        return match char_after(s, i + run) {
            Some(n) => n.is_whitespace() || is_punct(n),
            None => true,
        };
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escapes_html_entities() {
        assert_eq!(
            escape_html("<a href=\"x\">&'</a>"),
            "&lt;a href=&quot;x&quot;&gt;&amp;&#39;&lt;/a&gt;"
        );
    }

    #[test]
    fn empty_input_renders_nothing() {
        assert_eq!(render(""), "");
        assert_eq!(render("   \n\n \t \n"), "");
    }

    #[test]
    fn renders_headings() {
        assert_eq!(
            render("# 标题\n\n### 三级 ###\n\n###### 六级"),
            "<h1>标题</h1>\n<h3>三级</h3>\n<h6>六级</h6>"
        );
        // 井号后没有空格不是标题
        assert_eq!(render("#不是标题"), "<p>#不是标题</p>");
    }

    #[test]
    fn renders_thematic_break() {
        assert_eq!(render("---\n\n* * *\n\n___"), "<hr>\n<hr>\n<hr>");
    }

    #[test]
    fn renders_fenced_code_with_language() {
        let md = "```rust\nfn main() {\n    println!(\"hi\");\n}\n```";
        assert_eq!(
            render(md),
            "<pre><code class=\"language-rust\">fn main() {\n    println!(&quot;hi&quot;);\n}\n</code></pre>"
        );
    }

    #[test]
    fn renders_unclosed_fence_to_end() {
        assert_eq!(
            render("~~~\nabc\ndef"),
            "<pre><code>abc\ndef\n</code></pre>"
        );
    }

    #[test]
    fn renders_nested_blockquote() {
        assert_eq!(
            render("> 第一层\n>\n> > 第二层"),
            "<blockquote>\n<p>第一层</p>\n<blockquote>\n<p>第二层</p>\n</blockquote>\n</blockquote>"
        );
    }

    #[test]
    fn renders_nested_lists_with_start() {
        let md = "3. 第三步\n   - 子项甲\n   - 子项乙\n4. 第四步";
        assert_eq!(
            render(md),
            "<ol start=\"3\">\n<li><p>第三步</p>\n<ul>\n<li>子项甲</li>\n<li>子项乙</li>\n</ul></li>\n<li>第四步</li>\n</ol>"
        );
    }

    #[test]
    fn renders_task_list() {
        assert_eq!(
            render("- [ ] 买牛奶\n- [x] 写代码"),
            "<ul>\n<li><input type=\"checkbox\" disabled> 买牛奶</li>\n<li><input type=\"checkbox\" checked disabled> 写代码</li>\n</ul>"
        );
    }

    #[test]
    fn renders_table_with_alignment() {
        let md = "| 左 | 中 | 右 | 无 |\n| :--- | :---: | ---: | --- |\n| 1 | 2 | 3 | 4 |\n| a | b |";
        let want = "<table>\n<thead>\n<tr><th align=\"left\">左</th><th align=\"center\">中</th><th align=\"right\">右</th><th>无</th></tr>\n</thead>\n<tbody>\n<tr><td>1</td><td>2</td><td>3</td><td>4</td></tr>\n<tr><td>a</td><td>b</td><td></td><td></td></tr>\n</tbody>\n</table>";
        assert_eq!(render(md), want);
    }

    #[test]
    fn renders_paragraph_with_hard_break() {
        assert_eq!(
            render("第一行  \n第二行"),
            "<p>第一行<br>\n第二行</p>"
        );
        // 行尾反斜杠也是硬换行
        assert_eq!(render("a\\\nb"), "<p>a<br>\nb</p>");
        // 普通换行是软换行
        assert_eq!(render("a\nb"), "<p>a\nb</p>");
    }

    #[test]
    fn renders_emphasis_and_intraword_underscore() {
        let md = "*斜* **粗** ***都有*** ~~删除~~ _下划线_ snake_case_name";
        assert_eq!(
            render(md),
            "<p><em>斜</em> <strong>粗</strong> <em><strong>都有</strong></em> <del>删除</del> <em>下划线</em> snake_case_name</p>"
        );
    }

    #[test]
    fn renders_code_span_with_backticks() {
        assert_eq!(render("`` a`b ``"), "<p><code>a`b</code></p>");
        assert_eq!(render("`<b>`"), "<p><code>&lt;b&gt;</code></p>");
    }

    #[test]
    fn renders_link_with_title() {
        assert_eq!(
            render("[点我](https://example.com/a?b=1&c=2 \"标题\")"),
            "<p><a href=\"https://example.com/a?b=1&amp;c=2\" title=\"标题\">点我</a></p>"
        );
        // 尖括号里可以带空格
        assert_eq!(
            render("[点我](<https://example.com/a b>)"),
            "<p><a href=\"https://example.com/a b\">点我</a></p>"
        );
    }

    #[test]
    fn renders_image() {
        assert_eq!(
            render("![封面](https://example.com/a.png \"图\")"),
            "<p><img src=\"https://example.com/a.png\" alt=\"封面\" title=\"图\"></p>"
        );
    }

    #[test]
    fn rejects_unsafe_link_schemes() {
        assert_eq!(
            render("[点我](javascript:alert(1))"),
            "<p>[点我](javascript:alert(1))</p>"
        );
        assert_eq!(
            render("![x](data:image/png;base64,AAA)"),
            "<p>![x](data:image/png;base64,AAA)</p>"
        );
        assert_eq!(render("[x](file:///C:/a.txt)"), "<p>[x](file:///C:/a.txt)</p>");
    }

    #[test]
    fn escapes_raw_html() {
        assert_eq!(
            render("<script>alert(1)</script>"),
            "<p>&lt;script&gt;alert(1)&lt;/script&gt;</p>"
        );
        assert_eq!(
            render("<div class=\"x\">文字</div>"),
            "<p>&lt;div class=&quot;x&quot;&gt;文字&lt;/div&gt;</p>"
        );
    }

    #[test]
    fn renders_autolink() {
        assert_eq!(
            render("<https://example.com/a>"),
            "<p><a href=\"https://example.com/a\">https://example.com/a</a></p>"
        );
        // 非安全协议仍然是文本
        assert_eq!(
            render("<javascript:alert(1)>"),
            "<p>&lt;javascript:alert(1)&gt;</p>"
        );
    }

    #[test]
    fn renders_chinese_agent_reply() {
        let md = "## 编曲说明\n\n1. **钢琴**：`gm_acoustic_grand_piano`\n2. 牛铃：所有琴键同一声音";
        assert_eq!(
            render(md),
            "<h2>编曲说明</h2>\n<ol>\n<li><strong>钢琴</strong>：<code>gm_acoustic_grand_piano</code></li>\n<li>牛铃：所有琴键同一声音</li>\n</ol>"
        );
    }

    #[test]
    fn strips_control_characters() {
        assert_eq!(render("a\u{0}b\u{7}c"), "<p>abc</p>");
        // CRLF 归一
        assert_eq!(render("a\r\n\r\nb"), "<p>a</p>\n<p>b</p>");
    }

    #[test]
    fn handles_backslash_escapes() {
        assert_eq!(
            render("\\*不是斜体\\*"),
            "<p>*不是斜体*</p>"
        );
        assert_eq!(render("a\\_b"), "<p>a_b</p>");
    }

    #[test]
    fn keeps_list_tight_at_end_of_input() {
        // 文件末尾的换行（空行）不该让列表变成松散列表
        assert_eq!(render("- a\n- b\n"), "<ul>\n<li>a</li>\n<li>b</li>\n</ul>");
        // 列表后面隔一个空行的普通段落同理
        assert_eq!(
            render("- a\n\n段落"),
            "<ul>\n<li>a</li>\n</ul>\n<p>段落</p>"
        );
        // 列表项之间有空行才是松散列表
        assert_eq!(
            render("- a\n\n- b"),
            "<ul>\n<li><p>a</p></li>\n<li><p>b</p></li>\n</ul>"
        );
    }

    #[test]
    fn bounds_deep_block_nesting() {
        // 30 层引用：最多渲染 25 层，剩下的内容退化成一段文字，不会栈溢出
        let md = format!("{}x", "> ".repeat(30));
        let mut want = String::new();
        for _ in 0..25 {
            want.push_str("<blockquote>\n");
        }
        want.push_str("<p>");
        for _ in 0..5 {
            want.push_str("&gt; ");
        }
        want.push_str("x</p>");
        for _ in 0..25 {
            want.push_str("\n</blockquote>");
        }
        assert_eq!(render(&md), want);
    }
}
