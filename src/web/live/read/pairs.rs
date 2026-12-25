//! `key=value` pairs, as logfmt writes a whole line and most loggers the
//! end of one

type Pairs = Vec<(String, String)>;

/// every pair of a text that is nothing but pairs
pub fn all(text: &str) -> Option<Pairs> {
    from(text, 0).ok()
}

/// the message a text begins with and the pairs it ends in. none where the
/// text ends in anything but a pair, or where a pair's value could as well
/// be part of a sentence
pub fn trailing(text: &str) -> Option<(&str, Pairs)> {
    let mut at = 0;
    loop {
        // where the next word that could begin a pair starts
        at += text[at..].find('=')?;
        let start = text[..at]
            .rfind([' ', '\t', '\n'])
            .map_or(0, |space| space + 1);
        match from(text, start) {
            Ok(pairs) => {
                let message = text[..start].trim_end();
                // a sentence with a pair of its own, `took a=1, b=2`, may well
                // go on to the end
                let own = message
                    .split_ascii_whitespace()
                    .any(|word| key(word).is_some());
                return (!message.is_empty() && !own).then_some((message, pairs));
            }
            // no pair before the one that failed can begin a run to the end
            Err(failed) => at = failed.max(at + 1),
        }
    }
}

/// the pairs from `at` to the end of the text, or where they stop being pairs
fn from(text: &str, mut at: usize) -> Result<Pairs, usize> {
    let mut pairs = Vec::new();
    while at < text.len() {
        let key = key(&text[at..]).ok_or(at)?;
        let start = at + key.len() + 1;
        let (value, len) = value(&text[start..]).ok_or(start)?;
        pairs.push((key.to_owned(), value));
        at = start + len;
        let rest = text[at..].trim_start();
        at = text.len() - rest.len();
    }
    if pairs.is_empty() {
        return Err(at);
    }
    Ok(pairs)
}

fn key(text: &str) -> Option<&str> {
    let end = text
        .bytes()
        .position(|b| !(b.is_ascii_alphanumeric() || b"_.-@".contains(&b)))?;
    let begins = |b: u8| b.is_ascii_alphabetic() || b == b'_' || b == b'@';
    (text.as_bytes()[end] == b'=' && begins(text.as_bytes()[0])).then(|| &text[..end])
}

/// the value a text begins with, and how many bytes it takes
fn value(text: &str) -> Option<(String, usize)> {
    let apart = |end: usize| text[end..].is_empty() || text[end..].starts_with([' ', '\t', '\n']);
    match text.as_bytes().first() {
        Some(b'"') => {
            let (value, len) = quoted(text)?;
            return apart(len).then_some((value, len));
        }
        Some(b'[' | b'{') => {
            if let Some(len) = balanced(text).filter(|len| apart(*len)) {
                return Some((text[..len].to_owned(), len));
            }
        }
        _ => {}
    }
    let len = text.find([' ', '\t', '\n']).unwrap_or(text.len());
    let value = &text[..len];
    let open = value.matches(['(', '[', '{']).count();
    let shut = value.matches([')', ']', '}']).count();
    (!value.ends_with([',', ';']) && open == shut).then(|| (value.to_owned(), len))
}

/// a quoted string, its escapes undone, and how many bytes it takes
fn quoted(text: &str) -> Option<(String, usize)> {
    let mut value = String::new();
    let mut chars = text.char_indices().skip(1);
    while let Some((at, c)) = chars.next() {
        match c {
            '"' => return Some((value, at + 1)),
            '\\' => match chars.next()?.1 {
                'n' => value.push('\n'),
                't' => value.push('\t'),
                'r' => {}
                c @ ('"' | '\\') => value.push(c),
                c => value.extend(['\\', c]),
            },
            c => value.push(c),
        }
    }
    None
}

/// how many bytes a bracketed value takes, up to the bracket that closes it
fn balanced(text: &str) -> Option<usize> {
    let mut depth = 0;
    let mut at = 0;
    let bytes = text.as_bytes();
    while at < bytes.len() {
        match bytes[at] {
            b'"' => at += quoted(&text[at..])?.1 - 1,
            b'[' | b'{' => depth += 1,
            b']' | b'}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(at + 1);
                }
            }
            _ => {}
        }
        at += 1;
    }
    None
}
