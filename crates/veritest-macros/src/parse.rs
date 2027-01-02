use proc_macro::{Delimiter, Group, Literal, TokenStream, TokenTree};

pub const MAX_TUPLE_ARITY: usize = 12;

pub fn error_ts(message: &str) -> TokenStream {
    let lit = Literal::string(message);
    format!("compile_error!({lit});")
        .parse()
        .expect("compile_error! token construction")
}

pub fn tokens_to_string(tokens: &[TokenTree]) -> String {
    tokens.iter().cloned().collect::<TokenStream>().to_string()
}

pub fn is_punct(tt: &TokenTree, ch: char) -> bool {
    matches!(tt, TokenTree::Punct(p) if p.as_char() == ch)
}

/// Splits on commas that are not nested inside angle brackets.
pub fn split_commas(tokens: &[TokenTree]) -> Vec<Vec<TokenTree>> {
    let mut parts = Vec::new();
    let mut current = Vec::new();
    let mut angle = 0i32;
    for tt in tokens {
        if is_punct(tt, '<') {
            angle += 1;
            current.push(tt.clone());
        } else if is_punct(tt, '>') {
            if angle > 0 {
                angle -= 1;
            }
            current.push(tt.clone());
        } else if is_punct(tt, ',') && angle == 0 {
            if !current.is_empty() {
                parts.push(std::mem::take(&mut current));
            }
        } else {
            current.push(tt.clone());
        }
    }
    if !current.is_empty() {
        parts.push(current);
    }
    parts
}

pub fn parse_int_literal(lit: &Literal) -> Result<u128, String> {
    let raw = lit.to_string();
    let mut s = raw.replace('_', "");
    for suffix in [
        "u128", "u64", "u32", "u16", "u8", "usize", "i128", "i64", "i32", "i16", "i8", "isize",
    ] {
        if let Some(stripped) = s.strip_suffix(suffix) {
            s = stripped.to_string();
            break;
        }
    }
    if let Some(hex) = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
        u128::from_str_radix(hex, 16).map_err(|_| format!("invalid integer literal `{raw}`"))
    } else {
        s.parse::<u128>()
            .map_err(|_| format!("invalid integer literal `{raw}`"))
    }
}

pub fn expect_ident(tokens: &[TokenTree], idx: usize) -> Option<String> {
    match tokens.get(idx) {
        Some(TokenTree::Ident(id)) => Some(id.to_string()),
        _ => None,
    }
}

fn is_simple_named_type(name: &str) -> bool {
    matches!(
        name,
        "bool"
            | "u8"
            | "u16"
            | "u32"
            | "u64"
            | "u128"
            | "usize"
            | "i8"
            | "i16"
            | "i32"
            | "i64"
            | "i128"
            | "isize"
            | "f32"
            | "f64"
            | "char"
            | "String"
    )
}

fn unsupported_primitive(name: &str) -> Option<&'static str> {
    match name {
        "str" => Some("unsized type `str` is not supported; use `String` instead"),
        "dyn" | "impl" | "fn" | "unsafe" | "extern" => Some("this type syntax is not supported"),
        _ => None,
    }
}

fn has_top_level_comma(tokens: &[TokenTree]) -> bool {
    let mut angle = 0i32;
    for tt in tokens {
        if is_punct(tt, '<') {
            angle += 1;
        } else if is_punct(tt, '>') {
            if angle > 0 {
                angle -= 1;
            }
        } else if is_punct(tt, ',') && angle == 0 {
            return true;
        }
    }
    false
}

fn validate_generic_arg(arg: &[TokenTree]) -> Result<(), String> {
    if arg.is_empty() {
        return Err("missing generic argument".to_string());
    }
    // Const generic literals (including negative integers like `-10`).
    if let [TokenTree::Literal(_)] = arg {
        return Ok(());
    }
    if let [TokenTree::Punct(p), TokenTree::Literal(_)] = arg {
        if p.as_char() == '-' {
            return Ok(());
        }
    }
    // Braced const expression `{ ... }`.
    if let [TokenTree::Group(g)] = arg {
        if g.delimiter() == Delimiter::Brace {
            return Ok(());
        }
    }
    // Const bool literals.
    if let [TokenTree::Ident(id)] = arg {
        let s = id.to_string();
        if s == "true" || s == "false" {
            return Ok(());
        }
    }
    validate_type(arg)
}

fn validate_path_with_optional_generics(tokens: &[TokenTree]) -> Result<(), String> {
    let mut i = 0;
    loop {
        match tokens.get(i) {
            Some(TokenTree::Ident(_)) => {}
            _ => return Err(format!("unsupported type `{}`", tokens_to_string(tokens))),
        }
        i += 1;
        if i == tokens.len() {
            return Ok(());
        }
        if is_punct(&tokens[i], '<') {
            let mut depth = 0i32;
            let mut close = None;
            for (j, tt) in tokens.iter().enumerate().skip(i) {
                if is_punct(tt, '<') {
                    depth += 1;
                } else if is_punct(tt, '>') {
                    depth -= 1;
                    if depth == 0 {
                        close = Some(j);
                        break;
                    }
                }
            }
            let close = close.ok_or_else(|| {
                format!(
                    "unbalanced generic arguments in `{}`",
                    tokens_to_string(tokens)
                )
            })?;
            let args = split_commas(&tokens[i + 1..close]);
            if args.is_empty() || args.iter().any(|a| a.is_empty()) {
                return Err(format!(
                    "missing generic argument in `{}`",
                    tokens_to_string(tokens)
                ));
            }
            for arg in &args {
                validate_generic_arg(arg)?;
            }
            i = close + 1;
            if i == tokens.len() {
                return Ok(());
            }
        }
        let double_colon = matches!(tokens.get(i), Some(TokenTree::Punct(p)) if p.as_char() == ':')
            && matches!(tokens.get(i + 1), Some(TokenTree::Punct(p)) if p.as_char() == ':');
        if double_colon {
            i += 2;
        } else {
            return Err(format!(
                "unsupported type syntax `{}`",
                tokens_to_string(tokens)
            ));
        }
    }
}

fn validate_array_group(g: &Group) -> Result<(), String> {
    let inner: Vec<TokenTree> = g.stream().into_iter().collect();
    let mut angle = 0i32;
    let mut semi = None;
    for (idx, tt) in inner.iter().enumerate() {
        if is_punct(tt, '<') {
            angle += 1;
        } else if is_punct(tt, '>') {
            if angle > 0 {
                angle -= 1;
            }
        } else if is_punct(tt, ';') && angle == 0 {
            semi = Some(idx);
            break;
        }
    }
    let Some(semi) = semi else {
        return Err(format!(
            "slice type `[{}]` is not supported; use `Vec<T>` or fixed-size array `[T; N]`",
            tokens_to_string(&inner)
        ));
    };
    let elem = &inner[..semi];
    let len = &inner[semi + 1..];
    if len.is_empty() {
        return Err(format!(
            "missing array length in `[{}]`",
            tokens_to_string(&inner)
        ));
    }
    validate_type(elem)
}

pub fn validate_type(tokens: &[TokenTree]) -> Result<(), String> {
    let Some(first) = tokens.first() else {
        return Err("missing parameter type".to_string());
    };
    match first {
        TokenTree::Punct(p) => match p.as_char() {
            '&' => Err(format!(
                "reference type `{}` is not supported; use an owned type",
                tokens_to_string(tokens)
            )),
            '*' => Err(format!(
                "raw pointer type `{}` is not supported",
                tokens_to_string(tokens)
            )),
            '\'' => Err("lifetime-parameterized types are not supported".to_string()),
            ':' if tokens.len() > 2 && is_punct(&tokens[1], ':') => {
                validate_path_with_optional_generics(&tokens[2..])
            }
            _ => Err(format!("unsupported type `{}`", tokens_to_string(tokens))),
        },
        TokenTree::Literal(_) => Err(format!("unsupported type `{}`", tokens_to_string(tokens))),
        TokenTree::Group(g) => {
            if tokens.len() != 1 {
                return Err(format!(
                    "unsupported type `{}`; trailing tokens after type",
                    tokens_to_string(tokens)
                ));
            }
            match g.delimiter() {
                Delimiter::Parenthesis => validate_tuple_group(g),
                Delimiter::Bracket => validate_array_group(g),
                _ => Err(format!("unsupported type `{}`", tokens_to_string(tokens))),
            }
        }
        TokenTree::Ident(id) => {
            if tokens.len() == 1 {
                let name = id.to_string();
                if let Some(reason) = unsupported_primitive(&name) {
                    return Err(format!("unsupported parameter type `{name}`: {reason}"));
                }
                if is_simple_named_type(&name) {
                    return Ok(());
                }
            }
            validate_path_with_optional_generics(tokens)
        }
    }
}

fn validate_tuple_group(g: &Group) -> Result<(), String> {
    let inner: Vec<TokenTree> = g.stream().into_iter().collect();
    if inner.is_empty() {
        return Ok(());
    }
    if !has_top_level_comma(&inner) {
        return validate_type(&inner);
    }
    let parts = split_commas(&inner);
    if parts.len() > MAX_TUPLE_ARITY {
        return Err(format!(
            "tuples with more than {MAX_TUPLE_ARITY} elements are not supported"
        ));
    }
    for part in &parts {
        if part.is_empty() {
            return Err("invalid tuple type".to_string());
        }
        validate_type(part)?;
    }
    Ok(())
}

pub(crate) fn splice_placeholder(
    stream: TokenStream,
    placeholder: &str,
    replacement: &TokenStream,
) -> TokenStream {
    let mut out: Vec<TokenTree> = Vec::new();
    for tt in stream {
        match tt {
            TokenTree::Ident(ref ident) if ident.to_string() == placeholder => {
                out.extend(replacement.clone());
            }
            TokenTree::Group(group) => {
                let inner = splice_placeholder(group.stream(), placeholder, replacement);
                let mut spliced = Group::new(group.delimiter(), inner);
                spliced.set_span(group.span());
                out.push(TokenTree::Group(spliced));
            }
            other => out.push(other),
        }
    }
    out.into_iter().collect()
}
