/// Recovering JSON from a local model's raw output.
///
/// Small models break JSON in a few repeatable ways: they wrap it in prose or a
/// markdown fence, they leave an inner quote unescaped, they write the last two
/// closers in the wrong order, and they get cut off mid-structure by the token
/// limit. Each case is repaired here, in this order, and nothing is invented:
/// the repairs fix syntax only. `extract_json` returns the first object it can
/// obtain, or `None` when nothing parseable exists.
///
/// This is the behaviour of `extractJson`/`repairJson`/`closeTruncated` in
/// `src/main/ai/provider.ts`, ported test for test.
use serde_json::Value;

use regex::Regex;

/// The first JSON object recoverable from `raw`, or None.
pub fn extract_json(raw: &str) -> Option<Value> {
    let trimmed = raw.trim();

    // Fast path: it is already valid JSON.
    if let Some(v) = try_parse(trimmed) {
        if v.is_object() {
            return Some(v);
        }
    }

    // Strip a leading/trailing markdown fence if present.
    if let Some(caps) = Regex::new(r"(?i)```(?:json)?\s*([\s\S]*?)```")
        .ok()?
        .captures(trimmed)
    {
        let inner = caps.get(1)?.as_str().trim();
        if let Some(v) = try_parse(inner).or_else(|| try_parse(&repair_json(inner))) {
            if v.is_object() {
                return Some(v);
            }
        }
    }

    // Work from the first '{' onward (drops any prose prefix).
    let start = trimmed.find('{')?;
    let candidate = &trimmed[start..];

    // Complete JSON with unescaped quotes / trailing commas: repair the whole
    // candidate. This also covers cases where a brace scan would desync on an
    // inner quote.
    if let Some(v) = try_parse(&repair_json(candidate)) {
        if v.is_object() {
            return Some(v);
        }
    }

    // First balanced top-level object (quote-aware scan).
    if let Some(end) = find_balanced_end(candidate) {
        let slice = &candidate[..end];
        if let Some(v) = try_parse(slice).or_else(|| try_parse(&repair_json(slice))) {
            if v.is_object() {
                return Some(v);
            }
        }
    }

    // No balanced close: the model was cut off mid-JSON. Repair first (so the
    // closer sees a consistent string state), then close open structures — a
    // partial report beats no report.
    let closed = try_parse(&close_truncated(&repair_json(candidate)))
        .or_else(|| try_parse(&repair_json(&close_truncated(candidate))));
    closed.filter(|v| v.is_object())
}

/// Byte index just past the '}' that closes the first top-level object.
/// Unlike a naive quote toggle, a `"` only ends a string when what follows is
/// structural (`,` `}` `]` `:` or end-of-text) — so unescaped inner quotes do
/// not desync the scan.
fn find_balanced_end(s: &str) -> Option<usize> {
    let mut depth = 0usize;
    let mut in_string = false;
    let mut escape = false;
    let chars: Vec<(usize, char)> = s.char_indices().collect();
    for (i, (byte, ch)) in chars.iter().enumerate() {
        if escape {
            escape = false;
            continue;
        }
        if *ch == '\\' {
            escape = true;
            continue;
        }
        if *ch == '"' {
            if !in_string {
                in_string = true;
            } else {
                // Look at the next non-space character to decide whether this
                // quote really closes the string.
                let mut j = i + 1;
                while j < chars.len() && chars[j].1.is_ascii_whitespace() {
                    j += 1;
                }
                let next = chars.get(j).map(|c| c.1);
                if matches!(next, Some(',') | Some('}') | Some(']') | Some(':')) || next.is_none() {
                    in_string = false;
                }
            }
            continue;
        }
        if in_string {
            continue;
        }
        if *ch == '{' {
            depth += 1;
        } else if *ch == '}' {
            depth = depth.saturating_sub(1);
            if depth == 0 {
                // Slice up to and including this '}'.
                let end = byte + ch.len_utf8();
                return Some(end);
            }
        }
    }
    None
}

fn try_parse(s: &str) -> Option<Value> {
    serde_json::from_str(s).ok()
}

/// Conservative repairs for common LLM JSON breakage: unescaped inner quotes and
/// trailing commas. Fixes syntax only — never invents content.
pub fn repair_json(s: &str) -> String {
    let mut out = String::new();
    let chars: Vec<char> = s.chars().collect();
    let mut in_str = false;
    let mut esc = false;
    let mut i = 0;
    while i < chars.len() {
        let ch = chars[i];
        if !in_str {
            if ch == '"' {
                in_str = true;
            }
            out.push(ch);
            i += 1;
            continue;
        }
        if esc {
            esc = false;
            out.push(ch);
            i += 1;
            continue;
        }
        if ch == '\\' {
            esc = true;
            out.push(ch);
            i += 1;
            continue;
        }
        if ch == '"' {
            // A real closing quote is followed by , } ] : or end-of-text.
            // Anything else means the model forgot to escape an inner quote.
            let mut j = i + 1;
            while j < chars.len() && chars[j].is_ascii_whitespace() {
                j += 1;
            }
            let next = chars.get(j).copied();
            if matches!(next, Some(',') | Some('}') | Some(']') | Some(':')) || next.is_none() {
                in_str = false;
                out.push(ch);
            } else {
                out.push_str("\\\"");
            }
            i += 1;
            continue;
        }
        out.push(ch);
        i += 1;
    }
    // Trailing commas before a closer: `, }` → `}`.
    let no_trailing = remove_trailing_commas(&out);
    fix_swapped_closers(&no_trailing)
}

/// `,\s*}` and `,\s*]` → `}` / `]` (outside strings, which the caller has already
/// normalized).
fn remove_trailing_commas(s: &str) -> String {
    let mut out = String::new();
    let chars: Vec<char> = s.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let ch = chars[i];
        if ch == ',' {
            let mut j = i + 1;
            while j < chars.len() && chars[j].is_ascii_whitespace() {
                j += 1;
            }
            if matches!(chars.get(j), Some('}') | Some(']')) {
                i += 1;
                continue;
            }
        }
        out.push(ch);
        i += 1;
    }
    out
}

/// Swap adjacent mismatched closers outside strings (`}]` → `]}`) — a common LLM
/// slip where the last two closing brackets come out in the wrong order.
pub fn fix_swapped_closers(s: &str) -> String {
    let chars: Vec<char> = s.chars().collect();
    let mut out = String::new();
    let mut in_str = false;
    let mut esc = false;
    let mut stack: Vec<char> = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let ch = chars[i];
        if in_str {
            if esc {
                esc = false;
            } else if ch == '\\' {
                esc = true;
            } else if ch == '"' {
                in_str = false;
            }
            out.push(ch);
            i += 1;
            continue;
        }
        if ch == '"' {
            in_str = true;
            out.push(ch);
            i += 1;
            continue;
        }
        if ch == '{' || ch == '[' {
            stack.push(ch);
            out.push(ch);
            i += 1;
            continue;
        }
        if ch == '}' || ch == ']' {
            let top = stack.last().copied();
            let matches = (top == Some('{') && ch == '}') || (top == Some('[') && ch == ']');
            if !matches {
                if let Some(top) = top {
                    let closes_top = if top == '[' { ']' } else { '}' };
                    let other = if top == '[' { '}' } else { ']' };
                    if ch == other && chars.get(i + 1) == Some(&closes_top) {
                        out.push(closes_top);
                        out.push(ch);
                        i += 2;
                        stack.pop();
                        if !stack.is_empty() {
                            stack.pop();
                        }
                        continue;
                    }
                }
            }
            if top.is_some() {
                stack.pop();
            }
            out.push(ch);
            i += 1;
            continue;
        }
        out.push(ch);
        i += 1;
    }
    out
}

/// Close a truncated JSON prefix: finish an open string (or drop a partial key),
/// drop a dangling `,"key":` / trailing comma, push the missing closers.
pub fn close_truncated(s: &str) -> String {
    let chars: Vec<char> = s.chars().collect();
    let mut in_str = false;
    let mut esc = false;
    let mut str_start: usize = 0;
    let mut stack: Vec<char> = Vec::new();
    for (i, ch) in chars.iter().enumerate() {
        if in_str {
            if esc {
                esc = false;
            } else if ch == &'\\' {
                esc = true;
            } else if ch == &'"' {
                in_str = false;
            }
            continue;
        }
        if *ch == '"' {
            in_str = true;
            str_start = i;
        } else if *ch == '{' || *ch == '[' {
            stack.push(*ch);
        } else if *ch == '}' || *ch == ']' {
            stack.pop();
        }
    }

    let mut closed: String = chars.iter().collect();
    if in_str {
        // Open string at end of input. What precedes it (skipping whitespace)
        // decides: a ':' means it is a partial VALUE (keep + close the string);
        // '{' or ',' means a partial KEY (drop the fragment).
        let mut k = str_start as i64 - 1;
        while k >= 0 && chars[k as usize].is_ascii_whitespace() {
            k -= 1;
        }
        let preceded_by_colon = k >= 0 && chars[k as usize] == ':';
        if stack.last() == Some(&'{') && !preceded_by_colon {
            let cut = if k >= 0 && chars[k as usize] == ',' { k as usize } else { str_start };
            let mut head: String = chars[..cut].iter().collect();
            let trimmed_head = head.trim_end().to_string();
            closed = trimmed_head;
            head.clear();
        } else {
            closed.push('"');
        }
    }
    // Drop a dangling `,"key":` (key with colon, no value) and bare trailing commas.
    closed = drop_dangling_key(&closed);
    while let Some(top) = stack.pop() {
        closed.push(if top == '{' { '}' } else { ']' });
    }
    closed
}

fn drop_dangling_key(s: &str) -> String {
    let mut out = s.to_string();
    // `,\s*"key"\s*:\s*$` → ""  and `,\s*$` → ""
    if let Some(idx) = find_dangling_key_start(&out) {
        out = out[..idx].to_string();
    }
    let trimmed = out.trim_end();
    if let Some(stripped) = trimmed.strip_suffix(',') {
        out = stripped.to_string();
    }
    out
}

/// Start index of a trailing `,"key":` with nothing after it.
fn find_dangling_key_start(s: &str) -> Option<usize> {
    let chars: Vec<char> = s.chars().collect();
    let end = chars.len();
    let mut i = end;
    // skip trailing whitespace
    while i > 0 && chars[i - 1].is_ascii_whitespace() {
        i -= 1;
    }
    if i == 0 || chars[i - 1] != ':' {
        return None;
    }
    i -= 1;
    // scan back over the string literal
    let mut j = i;
    let mut acc = String::new();
    while j > 0 {
        let c = chars[j - 1];
        if c == '"' {
            // found the closing quote of the key; walk to the opening quote
            let mut k = j - 1;
            let mut depth = 0;
            while k > 0 {
                if chars[k - 1] == '\\' {
                    depth += 1;
                    k -= 1;
                    continue;
                }
                if chars[k - 1] == '"' {
                    if depth == 0 {
                        break;
                    }
                    depth -= 1;
                }
                k -= 1;
            }
            acc.push('"');
            // chars[k-1] is the opening quote → the key is chars[k-1..j-1]
            if k == 0 {
                return None;
            }
            // expect a preceding comma, skipping whitespace
            let mut m = k - 1;
            while m > 0 && chars[m - 1].is_ascii_whitespace() {
                m -= 1;
            }
            if m > 0 && chars[m - 1] == ',' {
                return Some(m - 1);
            }
            return None;
        }
        acc.push(c);
        j -= 1;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    // Ported one by one from `test/provider.test.ts` (extractJson cases), keeping
    // the exact inputs and the exact expectations of the TypeScript suite.

    /// Ported from `test/provider.test.ts:1` — clean JSON parses.
    #[test]
    fn parses_clean_json() {
        let v = extract_json(r#"{"a": 42}"#).unwrap();
        assert_eq!(serde_json::to_string(&v).unwrap(), r#"{"a":42}"#);
    }

    /// Ported from `test/provider.test.ts:2` — markdown fences are stripped.
    #[test]
    fn strips_markdown_fences() {
        let v = extract_json("```json
{\"b\":\"x\"}
```").unwrap();
        assert_eq!(v["b"].as_str(), Some("x"));
    }

    /// Ported from `test/provider.test.ts:3` — an object inside prose is recovered.
    #[test]
    fn recovers_an_object_from_prose() {
        let raw = "Sure! Here is the result:
{\"score\": 0.8, \"ok\": true}
Let me know.";
        let v = extract_json(raw).unwrap();
        assert_eq!(v["score"].as_f64(), Some(0.8));
        assert_eq!(v["ok"].as_bool(), Some(true));
    }

    /// Ported from `test/provider.test.ts:4` — nested objects and braces inside strings.
    #[test]
    fn handles_nested_objects_and_braces_inside_strings() {
        let raw = r#"result: {"outer": {"inner": "a}b"}, "n": 3} done"#;
        let v = extract_json(raw).unwrap();
        assert_eq!(v["n"].as_i64(), Some(3));
    }

    /// Ported from `test/provider.test.ts:5` — garbage yields nothing.
    #[test]
    fn returns_none_on_garbage() {
        assert!(extract_json("no json here").is_none());
    }

    /// Ported from `test/provider.test.ts:6` — unescaped inner quotes in a complete object.
    #[test]
    fn repairs_unescaped_inner_quotes_in_a_complete_object() {
        let raw = r#"{"verdict": "Il a "refait" le site en React", "strengths": ["concret"]}"#;
        let v = extract_json(raw).unwrap();
        assert_eq!(v["verdict"].as_str(), Some("Il a \"refait\" le site en React"));
    }

    /// Ported from `test/provider.test.ts:7` — truncated JSON with an earlier unescaped quote.
    #[test]
    fn recovers_truncated_json_with_an_earlier_unescaped_quote() {
        let raw = r#"{"verdict": "Candidat "full stack" solide", "strengths": ["exp e-commerce", "design system"]"#;
        let v = extract_json(raw).expect("the truncated answer must be recovered");
        let strengths: Vec<String> = v["strengths"].as_array().unwrap().iter().map(|s| s.as_str().unwrap().to_string()).collect();
        assert_eq!(strengths, vec!["exp e-commerce", "design system"]);
    }

    /// Ported from `test/provider.test.ts:8` — prose-wrapped JSON with trailing commas.
    #[test]
    fn keeps_prose_wrapped_json_with_trailing_commas() {
        let raw = r#"Voici : {"a": [1, 2,], "b": "x",} fin"#;
        let v = extract_json(raw).unwrap();
        let a: Vec<i64> = v["a"].as_array().unwrap().iter().map(|x| x.as_i64().unwrap()).collect();
        assert_eq!(a, vec![1, 2]);
    }

    /// Ported from `test/provider.test.ts:9` — swapped closers (`}]` written as `}`).
    #[test]
    fn repairs_swapped_closers() {
        let raw = r#"{"verdict": "ok", "strengths": ["x"], "weaknesses": ["p", "q"}]"#;
        let v = extract_json(raw).unwrap();
        let w: Vec<String> = v["weaknesses"].as_array().unwrap().iter().map(|s| s.as_str().unwrap().to_string()).collect();
        assert_eq!(w, vec!["p", "q"]);
    }
}
