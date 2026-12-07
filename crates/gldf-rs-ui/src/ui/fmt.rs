//! Numbers and texts as a screen shows them. Formatted here, in shared
//! code, so every renderer shows the same and none of them formats.

/// `value` with `decimals` places; a decimal comma when `comma`.
pub fn number(value: f64, decimals: usize, comma: bool) -> String {
    if !value.is_finite() {
        return "–".to_string();
    }
    let mut s = format!("{value:.decimals$}");
    // "-0.0" reads as a mistake
    if s.starts_with('-') && s[1..].chars().all(|c| c == '0' || c == '.') {
        s.remove(0);
    }
    if comma {
        s = s.replace('.', ",");
    }
    s
}

/// The decimal places a step asks for (0.5 → 1, 0.05 → 2, 5 → 0; at most 6).
pub fn decimals_of(step: f64) -> usize {
    let mut places = 0;
    let mut s = step.abs();
    while places < 6 && (s - s.round()).abs() > 1e-9 {
        s *= 10.0;
        places += 1;
    }
    places
}

/// Replace `{key}` placeholders in a translated string:
/// `fill(&t.summary, &[("{name}", name), ("{lm}", lumens)])`.
pub fn fill(template: &str, pairs: &[(&str, String)]) -> String {
    let mut out = template.to_string();
    for (key, value) in pairs {
        out = out.replace(key, value);
    }
    out
}

/// Lux as people read them: 112 000, 75, 2.4, 0.25, 0.002.
pub fn lx(v: f64) -> String {
    if v >= 1000.0 {
        let n = v.round() as u64;
        let t = n.to_string();
        let mut out = String::new();
        for (i, c) in t.chars().enumerate() {
            if i > 0 && (t.len() - i).is_multiple_of(3) {
                out.push('\u{202f}');
            }
            out.push(c);
        }
        return out;
    }
    if v >= 100.0 {
        return format!("{v:.0}");
    }
    if v >= 1.0 {
        format!("{v:.1}")
    } else if v >= 0.01 {
        format!("{v:.2}")
    } else {
        format!("{v:.3}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_and_steps() {
        assert_eq!(number(2.5, 2, false), "2.50");
        assert_eq!(number(2.5, 1, true), "2,5");
        assert_eq!(number(-0.01, 1, false), "0.0");
        assert_eq!(number(-1.26, 1, false), "-1.3");
        assert_eq!(number(f64::NAN, 1, false), "–");
        assert_eq!(decimals_of(1.0), 0);
        assert_eq!(decimals_of(0.5), 1);
        assert_eq!(decimals_of(0.05), 2);
        assert_eq!(decimals_of(0.25), 2);
        assert_eq!(decimals_of(0.005), 3);
        assert_eq!(decimals_of(50.0), 0);
    }

    #[test]
    fn lux_and_templates() {
        assert_eq!(lx(112_000.0), "112\u{202f}000");
        assert_eq!(lx(75.2), "75.2");
        assert_eq!(lx(0.254), "0.25");
        assert_eq!(lx(0.002), "0.002");
        assert_eq!(
            fill("{a} of {b}", &[("{a}", "3".into()), ("{b}", "4".into())]),
            "3 of 4"
        );
    }
}
