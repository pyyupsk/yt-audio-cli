// File systems allow 255 bytes per name. This leaves room for the extension and the
// hidden `.part` temp name `cli/output.rs` adds around it.
const MAX_BYTES: usize = 200;

/// Same rules as v0.2.3: safe on every OS, runs of spaces and `_` become one `_`.
pub fn sanitize(title: &str) -> String {
    let mut out = String::new();
    for c in title.chars() {
        if c.is_control() {
            continue;
        }

        let c = if r#"\/:*?"<>|"#.contains(c) || c.is_whitespace() {
            '_'
        } else {
            c
        };
        if !(c == '_' && out.ends_with('_')) {
            out.push(c);
        }
    }

    let name = out.trim_matches('_');
    let cut = name
        .char_indices()
        .map(|(i, c)| i + c.len_utf8())
        .take_while(|end| *end <= MAX_BYTES)
        .last()
        .unwrap_or(0);
    let name = name[..cut].trim_end_matches('_');
    if name.is_empty() {
        "audio".to_owned()
    } else {
        name.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitizes_like_v0_2_3() {
        assert_eq!(
            sanitize("Free Alarm Sound - Creative Commons 0 License  | NO COPYRIGHT"),
            "Free_Alarm_Sound_-_Creative_Commons_0_License_NO_COPYRIGHT"
        );
        assert_eq!(sanitize("a/b\\c:d*e?f\"g<h>i|j"), "a_b_c_d_e_f_g_h_i_j");
        assert_eq!(sanitize("  __tab\there\u{7}__  "), "tabhere");
        assert_eq!(sanitize("???"), "audio");
        assert_eq!(sanitize(&"ก".repeat(300)), "ก".repeat(66));
        assert_eq!(sanitize(&"a".repeat(300)).len(), 200);
    }
}
