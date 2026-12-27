//! Écriture canonique (`docs/format.md` § 2) : RFC 8785, plus une coupure de ligne avant chaque
//! élément d'un tableau `blocks`.

use serde_json::Value;

/// Forme canonique, avec les coupures de ligne et la ligne finale.
pub fn canonical(v: &Value) -> String {
    let mut out = String::new();
    write(v, true, false, &mut out);
    out.push('\n');
    out
}

/// Forme RFC 8785 pure, sans coupure : celle qui est hachée pour la révision d'un bloc.
pub fn jcs(v: &Value) -> String {
    let mut out = String::new();
    write(v, false, false, &mut out);
    out
}

fn write(v: &Value, breaks: bool, blocks: bool, out: &mut String) {
    match v {
        Value::Null => out.push_str("null"),
        Value::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                out.push_str(&i.to_string());
            } else {
                let f = n.as_f64().unwrap_or(0.0);
                out.push_str(ryu_js::Buffer::new().format_finite(f));
            }
        }
        Value::String(s) => string(s, out),
        Value::Array(a) => {
            out.push('[');
            for (i, x) in a.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                if blocks {
                    out.push('\n');
                }
                write(x, breaks, false, out);
            }
            out.push(']');
        }
        Value::Object(m) => {
            let mut keys: Vec<&String> = m.keys().collect();
            keys.sort_by(|a, b| a.encode_utf16().cmp(b.encode_utf16()));
            out.push('{');
            for (i, k) in keys.into_iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                string(k, out);
                out.push(':');
                write(&m[k], breaks, breaks && k == "blocks", out);
            }
            out.push('}');
        }
    }
}

fn string(s: &str, out: &mut String) {
    out.push_str(&serde_json::to_string(s).expect("une chaîne se sérialise toujours"));
}

/// Nombre JSON : un entier s'écrit sans virgule.
pub fn num(f: f64) -> Value {
    if f.fract() == 0.0 && f.abs() < 9e15 {
        Value::from(f as i64)
    } else {
        Value::from(f)
    }
}
