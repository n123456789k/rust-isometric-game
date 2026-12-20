const KEPT_PUNCTUATION: &str = "¿¡«»…‘’“”·–—";

fn translatable(c: char) -> bool {
    c.is_alphanumeric() || c.is_whitespace() || c.is_ascii_punctuation() || KEPT_PUNCTUATION.contains(c)
}

pub fn has_words(text: &str, letters: usize) -> bool {
    text.chars().filter(|c| c.is_alphabetic()).count() >= letters
}

const TAG_MAX: usize = 24;

fn tag_len(text: &str) -> Option<usize> {
    let inner = text.strip_prefix('[')?;
    let close = inner.find(']')?;
    let name = inner[..close].strip_prefix('/').unwrap_or(&inner[..close]);
    let valid = !name.is_empty()
        && close <= TAG_MAX
        && name.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '#' | '=' | ',' | '.'));
    valid.then_some(close + 2)
}

pub fn translate_with(text: &str, mut translate: impl FnMut(&str) -> String) -> String {
    let mut out = String::with_capacity(text.len() + text.len() / 4);
    let mut rest = text;
    while !rest.is_empty() {
        if let Some(len) = tag_len(rest) {
            out.push_str(&rest[..len]);
            rest = &rest[len..];
            continue;
        }
        let next_tag = rest.char_indices().skip(1).find(|&(i, c)| c == '[' && tag_len(&rest[i..]).is_some()).map_or(rest.len(), |(i, _)| i);
        let (segment, tail) = rest.split_at(next_tag);
        rest = tail;
        translate_segment(segment, &mut out, &mut translate);
    }
    out
}

fn translate_segment(text: &str, out: &mut String, translate: &mut impl FnMut(&str) -> String) {
    let mut rest = text;
    while let Some(first) = rest.chars().next() {
        let kind = translatable(first);
        let end = rest.find(|c: char| translatable(c) != kind).unwrap_or(rest.len());
        let (run, tail) = rest.split_at(end);
        rest = tail;
        let core = run.trim();
        if !kind || !core.chars().any(char::is_alphanumeric) {
            out.push_str(run);
            continue;
        }
        let lead = &run[..run.len() - run.trim_start().len()];
        let trail = &run[run.trim_end().len()..];
        out.push_str(lead);
        out.push_str(&decode_bytes(&translate(core)));
        out.push_str(trail);
    }
}

const DECODE_PASSES: usize = 4;

pub fn decode_bytes(text: &str) -> String {
    let mut out = text.to_string();
    for _ in 0..DECODE_PASSES {
        if !out.contains("<0x") {
            break;
        }
        let next = decode_once(&out);
        if next == out {
            break;
        }
        out = next;
    }
    out
}

fn decode_once(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut bytes = Vec::new();
    let mut rest = text;
    loop {
        let next = rest.find("<0x");
        let plain = &rest[..next.unwrap_or(rest.len())];
        if !plain.is_empty() {
            flush(&mut bytes, &mut out);
            out.push_str(plain);
        }
        let Some(at) = next else { break };
        let piece = &rest[at..];
        match piece.get(3..5).and_then(|hex| u8::from_str_radix(hex, 16).ok()).filter(|_| piece.as_bytes().get(5) == Some(&b'>')) {
            Some(byte) => {
                bytes.push(byte);
                rest = &piece[6..];
            }
            None => {
                flush(&mut bytes, &mut out);
                out.push_str("<0x");
                rest = &piece[3..];
            }
        }
    }
    flush(&mut bytes, &mut out);
    out
}

fn flush(bytes: &mut Vec<u8>, out: &mut String) {
    if bytes.is_empty() {
        return;
    }
    out.extend(String::from_utf8_lossy(bytes).chars().filter(|&c| c != char::REPLACEMENT_CHARACTER));
    bytes.clear();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn byte_pieces_become_their_characters() {
        assert_eq!(decode_bytes("ENCH<0xC3><0x88>RES"), "ENCHÈRES");
        assert_eq!(decode_bytes("a<0xE2><0x99>b"), "ab");
        assert_eq!(decode_bytes("plain <0xZZ> text"), "plain <0xZZ> text");
        assert_eq!(decode_bytes("<0x3C>0x2A>copier<0x3C>0x2A>"), "*copier*", "a pivot nests the first model's pieces");
        assert_eq!(decode_bytes("dit <0x3C>0xE2><0x3C>0x99><0x3C>0xA1>"), "dit ♡");
    }

    #[test]
    fn symbols_are_kept_and_only_words_are_translated() {
        let mut seen = Vec::new();
        let out = translate_with("SUBASTA♡ PREFERIDO ♡♡ GANA SOFA ★ xd", |t| {
            seen.push(t.to_string());
            t.to_lowercase()
        });
        assert_eq!(out, "subasta♡ preferido ♡♡ gana sofa ★ xd");
        assert_eq!(seen, vec!["SUBASTA", "PREFERIDO", "GANA SOFA", "xd"]);
    }

    #[test]
    fn bracket_tags_are_kept_and_only_their_text_is_translated() {
        let mut seen = Vec::new();
        let out = translate_with("[b]Hola amigo[/b] y [red]rojo[/red] [no es etiqueta]", |t| {
            seen.push(t.to_string());
            t.to_uppercase()
        });
        assert_eq!(out, "[b]HOLA AMIGO[/b] Y [red]ROJO[/red] [NO ES ETIQUETA]");
        assert_eq!(seen, vec!["Hola amigo", "y", "rojo", "[no es etiqueta]"]);
        assert_eq!(translate_with("[1]uno[/1][N]dos[/N]", |t| t.to_uppercase()), "[1]UNO[/1][N]DOS[/N]");
    }

    #[test]
    fn runs_without_words_are_left_alone() {
        assert_eq!(translate_with("♡ :) ♡", |_| unreachable!()), "♡ :) ♡");
    }

    #[test]
    fn words_need_enough_letters() {
        assert!(!has_words("xd", 3));
        assert!(has_words("le llamais techno", 3));
        assert!(!has_words("</3", 3));
    }
}
