use proc_macro::{Delimiter, Group, Ident, Punct, Spacing, Span, TokenStream, TokenTree};

use crate::parse::{expect_ident, is_punct, parse_int_literal, split_commas, tokens_to_string};
use crate::property::splice_placeholder;

struct ModelCheckArgs {
    max_states: usize,
    max_depth: usize,
    seed: u64,
}

fn parse_args(input: TokenStream) -> Result<ModelCheckArgs, String> {
    let tokens: Vec<TokenTree> = input.into_iter().collect();
    let mut max_states: Option<usize> = None;
    let mut max_depth: Option<usize> = None;
    let mut seed: Option<u64> = None;
    for part in split_commas(&tokens) {
        if part.len() != 3 {
            return Err(format!(
                "expected `key = value` in #[model_check(...)], found `{}`",
                tokens_to_string(&part)
            ));
        }
        let key = match &part[0] {
            TokenTree::Ident(id) => id.to_string(),
            other => {
                return Err(format!(
                    "expected #[model_check] argument name, found `{}`",
                    tokens_to_string(std::slice::from_ref(other))
                ))
            }
        };
        if !is_punct(&part[1], '=') {
            return Err(format!("expected `=` after `{key}` in #[model_check(...)]"));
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
            "max_states" => {
                if max_states.is_some() {
                    return Err("duplicate `max_states` argument".to_string());
                }
                let v: usize = value
                    .try_into()
                    .map_err(|_| "`max_states` must fit in usize".to_string())?;
                if v == 0 {
                    return Err("`max_states` must be greater than zero".to_string());
                }
                max_states = Some(v);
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
            "seed" => {
                if seed.is_some() {
                    return Err("duplicate `seed` argument".to_string());
                }
                let v: u64 = value
                    .try_into()
                    .map_err(|_| "`seed` must fit in u64".to_string())?;
                seed = Some(v);
            }
            other => {
                return Err(format!(
                    "unknown #[model_check] argument `{other}`; supported keys are `max_states`, `max_depth`, and `seed`"
                ))
            }
        }
    }
    Ok(ModelCheckArgs {
        max_states: max_states.unwrap_or(50_000),
        max_depth: max_depth.unwrap_or(32),
        seed: seed.unwrap_or(0),
    })
}

struct ModelSpec {
    init: TokenStream,
    actions: TokenStream,
    step: TokenStream,
    invariant: TokenStream,
    invariant_span: Span,
}

fn parse_spec(body: TokenStream) -> Result<ModelSpec, String> {
    let tokens: Vec<TokenTree> = body.into_iter().collect();
    let mut init: Option<TokenStream> = None;
    let mut actions: Option<TokenStream> = None;
    let mut step: Option<TokenStream> = None;
    let mut invariant: Option<TokenStream> = None;
    let mut invariant_span: Option<Span> = None;
    let mut i = 0;
    while i < tokens.len() {
        if is_punct(&tokens[i], ';') {
            i += 1;
            continue;
        }
        let name = match &tokens[i] {
            TokenTree::Ident(id) => id.to_string(),
            other => {
                return Err(format!(
                    "expected spec item `init`, `actions`, `step`, or `invariant`, found `{}`",
                    tokens_to_string(std::slice::from_ref(other))
                ))
            }
        };
        i += 1;
        if !matches!(tokens.get(i), Some(tt) if is_punct(tt, '!')) {
            return Err(format!(
                "expected `{name}! {{ ... }}` in #[model_check] spec"
            ));
        }
        i += 1;
        let group = match tokens.get(i) {
            Some(TokenTree::Group(g)) if g.delimiter() == Delimiter::Brace => g,
            Some(other) => {
                return Err(format!(
                    "expected `{name}! {{ ... }}` in #[model_check] spec, found `{}`",
                    tokens_to_string(std::slice::from_ref(other))
                ))
            }
            None => {
                return Err(format!(
                    "expected `{name}! {{ ... }}` in #[model_check] spec"
                ))
            }
        };
        let stream = group.stream();
        let first_span = stream
            .clone()
            .into_iter()
            .next()
            .map(|tt| tt.span())
            .unwrap_or_else(|| group.span());
        match name.as_str() {
            "init" => {
                if init.replace(stream).is_some() {
                    return Err("duplicate `init` item in #[model_check] spec".to_string());
                }
            }
            "actions" => {
                if stream.clone().into_iter().next().is_none() {
                    return Err(
                        "`actions` block in #[model_check] spec must list at least one action"
                            .to_string(),
                    );
                }
                if actions.replace(stream).is_some() {
                    return Err("duplicate `actions` item in #[model_check] spec".to_string());
                }
            }
            "step" => {
                if step.replace(stream).is_some() {
                    return Err("duplicate `step` item in #[model_check] spec".to_string());
                }
            }
            "invariant" => {
                if invariant.replace(stream).is_some() {
                    return Err("duplicate `invariant` item in #[model_check] spec".to_string());
                }
                invariant_span = Some(first_span);
            }
            other => {
                return Err(format!(
                    "unknown #[model_check] spec item `{other}`; expected `init`, `actions`, `step`, or `invariant`"
                ))
            }
        }
        i += 1;
        if matches!(tokens.get(i), Some(tt) if is_punct(tt, ';')) {
            i += 1;
        }
    }
    Ok(ModelSpec {
        init: init.ok_or_else(|| "missing `init` item in #[model_check] spec".to_string())?,
        actions: actions
            .ok_or_else(|| "missing `actions` item in #[model_check] spec".to_string())?,
        step: step.ok_or_else(|| "missing `step` item in #[model_check] spec".to_string())?,
        invariant: invariant
            .ok_or_else(|| "missing `invariant` item in #[model_check] spec".to_string())?,
        invariant_span: invariant_span.expect("invariant span is set with invariant stream"),
    })
}

fn location_macro(name: &str, span: Span) -> TokenStream {
    let ident = TokenTree::Ident(Ident::new(name, span));
    let mut bang = Punct::new('!', Spacing::Alone);
    bang.set_span(span);
    let mut group = Group::new(Delimiter::Parenthesis, TokenStream::new());
    group.set_span(span);
    [ident, TokenTree::Punct(bang), TokenTree::Group(group)]
        .into_iter()
        .collect()
}

pub fn expand_model_check(args: TokenStream, item: TokenStream) -> Result<TokenStream, String> {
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
                if attr_name == "test" || attr_name == "model_check" {
                    // We add #[test] ourselves; skip duplicates.
                } else if attr_name == "should_panic" {
                    return Err(
                        "#[should_panic] is not supported on #[model_check] functions; failures are reported by the runtime"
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
        return Err("#[model_check] may only be applied to a function".to_string());
    }
    i += 1;
    let Some(name) = expect_ident(&tokens, i) else {
        return Err("expected a function name after `fn`".to_string());
    };
    i += 1;
    if matches!(tokens.get(i), Some(TokenTree::Punct(p)) if p.as_char() == '<') {
        return Err(format!(
            "#[model_check] does not support generic functions (`{name}`)"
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
    if !param_group.stream().is_empty() {
        return Err(format!(
            "#[model_check] spec function `{name}` must take no parameters"
        ));
    }
    i += 1;
    let rest = &tokens[i..];
    let Some(body_idx) = rest
        .iter()
        .position(|tt| matches!(tt, TokenTree::Group(g) if g.delimiter() == Delimiter::Brace))
    else {
        return Err(format!("expected a spec body for `{name}`"));
    };
    if body_idx + 1 != rest.len() {
        return Err(format!(
            "unexpected tokens after the body of #[model_check] function `{name}`"
        ));
    }
    let prefix = &rest[..body_idx];
    if !prefix.is_empty() {
        if prefix.len() >= 2 && is_punct(&prefix[0], '-') && is_punct(&prefix[1], '>') {
            let ret = &prefix[2..];
            let is_unit = ret.len() == 1
                && matches!(&ret[0], TokenTree::Group(g) if g.delimiter() == Delimiter::Parenthesis && g.stream().is_empty());
            if !is_unit {
                return Err(format!(
                    "#[model_check] spec function `{name}` must return `()`"
                ));
            }
        } else if matches!(prefix.first(), Some(TokenTree::Ident(id)) if id.to_string() == "where")
        {
            return Err(format!(
                "#[model_check] does not support where clauses (`{name}`)"
            ));
        } else {
            return Err(format!(
                "unsupported tokens in #[model_check] function signature `{name}`: `{}`",
                tokens_to_string(prefix)
            ));
        }
    }
    let TokenTree::Group(body_group) = &rest[body_idx] else {
        unreachable!();
    };
    let spec = parse_spec(body_group.stream())?;
    let mut code = String::new();
    code.push_str("#[test]\n");
    code.push_str(&format!("fn {name}() {{\n"));
    code.push_str("    ::veritest::run_model_check(\n");
    code.push_str("        ::veritest::ModelCheckConfig {\n");
    code.push_str(
        "            name: ::core::concat!(::core::module_path!(), \"::\", ::core::stringify!(",
    );
    code.push_str(&name);
    code.push_str(")),\n");
    code.push_str(&format!(
        "            max_states: {}usize,\n",
        args.max_states
    ));
    code.push_str(&format!(
        "            max_depth: {}usize,\n",
        args.max_depth
    ));
    code.push_str(&format!("            seed: {}u64,\n", args.seed));
    code.push_str("            invariant_expr: ::core::stringify!(__RUST_LAB_INVARIANT__),\n");
    code.push_str("            invariant_file: __RUST_LAB_MODEL_FILE__,\n");
    code.push_str("            invariant_line: __RUST_LAB_MODEL_LINE__,\n");
    code.push_str("            invariant_column: __RUST_LAB_MODEL_COLUMN__,\n");
    code.push_str("        },\n");
    code.push_str("        || { __RUST_LAB_INIT__ },\n");
    code.push_str("        || ::std::vec![__RUST_LAB_ACTIONS__],\n");
    code.push_str("        __RUST_LAB_STEP__,\n");
    code.push_str("        __RUST_LAB_INVARIANT__,\n");
    code.push_str("    );\n}\n");
    let scaffold: TokenStream = code
        .parse()
        .map_err(|_| "failed to construct #[model_check] expansion".to_string())?;
    // Splice each original token stream directly so spans survive; the
    // invariant location then points at the original source line.
    let mut spliced = splice_placeholder(scaffold, "__RUST_LAB_INIT__", &spec.init);
    spliced = splice_placeholder(spliced, "__RUST_LAB_ACTIONS__", &spec.actions);
    spliced = splice_placeholder(spliced, "__RUST_LAB_STEP__", &spec.step);
    spliced = splice_placeholder(spliced, "__RUST_LAB_INVARIANT__", &spec.invariant);
    spliced = splice_placeholder(
        spliced,
        "__RUST_LAB_MODEL_FILE__",
        &location_macro("file", spec.invariant_span),
    );
    spliced = splice_placeholder(
        spliced,
        "__RUST_LAB_MODEL_LINE__",
        &location_macro("line", spec.invariant_span),
    );
    spliced = splice_placeholder(
        spliced,
        "__RUST_LAB_MODEL_COLUMN__",
        &location_macro("column", spec.invariant_span),
    );
    let mut out: TokenStream = preserved_attrs.into_iter().collect();
    out.extend(spliced);
    Ok(out)
}
