use proc_macro::{Delimiter, Group, TokenStream, TokenTree};

use crate::parse::{
    expect_ident, is_punct, parse_int_literal, split_commas, tokens_to_string, validate_type,
};

struct PropertyArgs {
    cases: u32,
    seed: u64,
    max_len: Option<usize>,
    max_depth: Option<usize>,
}

fn parse_args(input: TokenStream) -> Result<PropertyArgs, String> {
    let tokens: Vec<TokenTree> = input.into_iter().collect();
    let mut cases: Option<u32> = None;
    let mut seed: Option<u64> = None;
    let mut max_len: Option<usize> = None;
    let mut max_depth: Option<usize> = None;
    for part in split_commas(&tokens) {
        if part.len() != 3 {
            return Err(format!(
                "expected `key = value` in #[property(...)], found `{}`",
                tokens_to_string(&part)
            ));
        }
        let key = match &part[0] {
            TokenTree::Ident(id) => id.to_string(),
            other => {
                return Err(format!(
                    "expected property argument name, found `{}`",
                    tokens_to_string(std::slice::from_ref(other))
                ))
            }
        };
        if !is_punct(&part[1], '=') {
            return Err(format!("expected `=` after `{key}` in #[property(...)]"));
        }
        let lit = match &part[2] {
            TokenTree::Literal(lit) => lit,
            other => {
                return Err(format!(
                    "expected integer literal for `{key}`, found `{}`",
                    tokens_to_string(std::slice::from_ref(other))
                ))
            }
        };
        let value = parse_int_literal(lit)?;
        match key.as_str() {
            "cases" => {
                if cases.is_some() {
                    return Err("duplicate `cases` argument".to_string());
                }
                let v: u32 = value
                    .try_into()
                    .map_err(|_| "`cases` must fit in u32".to_string())?;
                if v == 0 {
                    return Err("`cases` must be greater than zero".to_string());
                }
                cases = Some(v);
            }
            "seed" => {
                if seed.is_some() {
                    return Err("duplicate `seed` argument".to_string());
                }
                let v: u64 = value
                    .try_into()
                    .map_err(|_| "`seed` must fit in u64".to_string())?;
                seed = Some(v);
            }
            "max_len" => {
                if max_len.is_some() {
                    return Err("duplicate `max_len` argument".to_string());
                }
                let v: usize = value
                    .try_into()
                    .map_err(|_| "`max_len` must fit in usize".to_string())?;
                max_len = Some(v);
            }
            "max_depth" => {
                if max_depth.is_some() {
                    return Err("duplicate `max_depth` argument".to_string());
                }
                let v: usize = value
                    .try_into()
                    .map_err(|_| "`max_depth` must fit in usize".to_string())?;
                max_depth = Some(v);
            }
            other => {
                return Err(format!(
                    "unknown #[property] argument `{other}`; supported keys are `cases`, `seed`, `max_len`, and `max_depth`"
                ))
            }
        }
    }
    Ok(PropertyArgs {
        cases: cases.unwrap_or(256),
        seed: seed.unwrap_or(0),
        max_len,
        max_depth,
    })
}

struct Param {
    pattern: String,
    ty: String,
}

fn parse_params(group: &Group) -> Result<Vec<Param>, String> {
    let tokens: Vec<TokenTree> = group.stream().into_iter().collect();
    if tokens.is_empty() {
        return Ok(Vec::new());
    }
    let mut params = Vec::new();
    for part in split_commas(&tokens) {
        if part.is_empty() {
            continue;
        }
        let colon = part
            .iter()
            .position(|tt| is_punct(tt, ':'))
            .ok_or_else(|| {
                format!(
                    "expected `pattern: type`, found `{}`",
                    tokens_to_string(&part)
                )
            })?;
        let lhs = &part[..colon];
        let rhs = &part[colon + 1..];
        if rhs.is_empty() {
            return Err(format!(
                "missing type for parameter `{}`",
                tokens_to_string(lhs)
            ));
        }
        let pattern = match lhs {
            [TokenTree::Ident(id)] => id.to_string(),
            [TokenTree::Ident(m), TokenTree::Ident(id)] if m.to_string() == "mut" => {
                format!("mut {}", id)
            }
            _ => {
                return Err(format!(
                    "unsupported parameter pattern `{}`; use a simple identifier binding",
                    tokens_to_string(lhs)
                ))
            }
        };
        validate_type(rhs).map_err(|err| format!("parameter `{pattern}`: {err}"))?;
        params.push(Param {
            pattern,
            ty: tokens_to_string(rhs),
        });
    }
    Ok(params)
}

pub fn expand_property(args: TokenStream, item: TokenStream) -> Result<TokenStream, String> {
    let args = parse_args(args)?;
    let tokens: Vec<TokenTree> = item.into_iter().collect();
    let mut i = 0;
    let mut preserved_attrs: Vec<TokenTree> = Vec::new();
    while i + 1 < tokens.len() && is_punct(&tokens[i], '#') {
        match &tokens[i + 1] {
            TokenTree::Group(g) if g.delimiter() == Delimiter::Bracket => {
                let attr_tokens: Vec<TokenTree> = g.stream().into_iter().collect();
                let attr_name = match attr_tokens.first() {
                    Some(TokenTree::Ident(id)) => id.to_string(),
                    _ => String::new(),
                };
                if attr_name == "test" || attr_name == "property" {
                    // We add #[test] ourselves; skip duplicates.
                } else if attr_name == "should_panic" {
                    return Err(
                        "#[should_panic] is not supported on #[property] functions; property failures are reported by the runtime"
                            .to_string(),
                    );
                } else {
                    preserved_attrs.push(tokens[i].clone());
                    preserved_attrs.push(tokens[i + 1].clone());
                }
                i += 2;
            }
            _ => break,
        }
    }
    if matches!(tokens.get(i), Some(TokenTree::Ident(id)) if id.to_string() == "pub") {
        i += 1;
        if matches!(tokens.get(i), Some(TokenTree::Group(g)) if g.delimiter() == Delimiter::Parenthesis)
        {
            i += 1;
        }
    }
    if !matches!(tokens.get(i), Some(TokenTree::Ident(id)) if id.to_string() == "fn") {
        return Err("#[property] may only be applied to a function".to_string());
    }
    i += 1;
    let Some(name) = expect_ident(&tokens, i) else {
        return Err("expected a function name after `fn`".to_string());
    };
    i += 1;
    if matches!(tokens.get(i), Some(TokenTree::Punct(p)) if p.as_char() == '<') {
        return Err(format!(
            "#[property] does not support generic functions (`{name}`)"
        ));
    }
    let Some(TokenTree::Group(param_group)) = tokens.get(i) else {
        return Err(format!(
            "expected a parenthesized parameter list for `{name}`"
        ));
    };
    if param_group.delimiter() != Delimiter::Parenthesis {
        return Err(format!("expected a parameter list for `{name}`"));
    }
    let params = parse_params(param_group)?;
    i += 1;
    let rest = &tokens[i..];
    let Some(body_idx) = rest
        .iter()
        .position(|tt| matches!(tt, TokenTree::Group(g) if g.delimiter() == Delimiter::Brace))
    else {
        return Err(format!("expected a function body for `{name}`"));
    };
    if body_idx + 1 != rest.len() {
        return Err(format!(
            "unexpected tokens after the body of #[property] function `{name}`"
        ));
    }
    let prefix = &rest[..body_idx];
    if !prefix.is_empty() {
        if prefix.len() >= 2 && is_punct(&prefix[0], '-') && is_punct(&prefix[1], '>') {
            let ret = &prefix[2..];
            let is_unit = ret.len() == 1
                && matches!(&ret[0], TokenTree::Group(g) if g.delimiter() == Delimiter::Parenthesis && g.stream().is_empty());
            if !is_unit {
                return Err(format!("#[property] function `{name}` must return `()`"));
            }
        } else if matches!(prefix.first(), Some(TokenTree::Ident(id)) if id.to_string() == "where")
        {
            return Err(format!(
                "#[property] does not support where clauses (`{name}`)"
            ));
        } else {
            return Err(format!(
                "unsupported tokens in #[property] function signature `{name}`: `{}`",
                tokens_to_string(prefix)
            ));
        }
    }
    let TokenTree::Group(body_group) = &rest[body_idx] else {
        unreachable!();
    };
    let body_stream = body_group.stream();
    let mut code = String::new();
    code.push_str("#[test]\n");
    code.push_str(&format!("fn {name}() {{\n"));
    if args.max_len.is_some() || args.max_depth.is_some() {
        let max_vec_expr = args.max_len.map_or_else(
            || "::veritest::MAX_VEC_LEN".to_string(),
            |v| format!("{v}usize"),
        );
        let max_str_expr = args.max_len.map_or_else(
            || "::veritest::MAX_STRING_LEN".to_string(),
            |v| format!("{v}usize"),
        );
        let max_depth_expr = args.max_depth.map_or_else(
            || "::veritest::MAX_DEPTH".to_string(),
            |v| format!("{v}usize"),
        );
        code.push_str("    ::veritest::run_property_with_config(\n");
        code.push_str(
            "        ::core::concat!(::core::module_path!(), \"::\", ::core::stringify!(",
        );
        code.push_str(&name);
        code.push_str(")),\n");
        code.push_str(&format!(
            "        ::veritest::PropertyConfig {{ cases: {}u32, seed: {}u64, max_vec_len: {max_vec_expr}, max_string_len: {max_str_expr}, max_depth: {max_depth_expr} }},\n",
            args.cases, args.seed
        ));
    } else {
        code.push_str("    ::veritest::run_property(\n");
        code.push_str(
            "        ::core::concat!(::core::module_path!(), \"::\", ::core::stringify!(",
        );
        code.push_str(&name);
        code.push_str(")),\n");
        code.push_str(&format!("        {}u32,\n", args.cases));
        code.push_str(&format!("        {}u64,\n", args.seed));
    }
    match params.len() {
        0 => {
            code.push_str("        |(): ()| { __VERITEST_BODY__ },\n");
        }
        1 => {
            code.push_str(&format!(
                "        |{}: {}| {{ __VERITEST_BODY__ }},\n",
                params[0].pattern, params[0].ty
            ));
        }
        _ => {
            let patterns: Vec<&str> = params.iter().map(|p| p.pattern.as_str()).collect();
            let types: Vec<&str> = params.iter().map(|p| p.ty.as_str()).collect();
            code.push_str(&format!(
                "        |({}): ({})| {{ __VERITEST_BODY__ }},\n",
                patterns.join(", "),
                types.join(", ")
            ));
        }
    }
    code.push_str("    );\n}\n");
    let scaffold: TokenStream = code
        .parse()
        .map_err(|_| "failed to construct #[property] expansion".to_string())?;
    let spliced = splice_placeholder(scaffold, "__VERITEST_BODY__", &body_stream);
    let mut out: TokenStream = preserved_attrs.into_iter().collect();
    out.extend(spliced);
    Ok(out)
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
