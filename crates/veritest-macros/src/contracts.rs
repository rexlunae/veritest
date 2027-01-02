use proc_macro::{Delimiter, Group, Ident, Literal, Spacing, TokenStream, TokenTree};

use crate::parse::{is_punct, splice_placeholder, tokens_to_string};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ContractKind {
    Requires,
    Ensures,
    Invariant,
}

impl ContractKind {
    fn label(self) -> &'static str {
        match self {
            Self::Requires => "requires",
            Self::Ensures => "ensures",
            Self::Invariant => "invariant",
        }
    }
}

#[derive(Clone)]
struct EnsuresSpec {
    binding: Option<TokenStream>,
    cond: TokenStream,
    raw_text: String,
}

#[derive(Clone)]
struct ContractSpec {
    expr: TokenStream,
    raw_text: String,
}

#[derive(Default)]
struct CollectedContracts {
    requires: Vec<ContractSpec>,
    ensures: Vec<EnsuresSpec>,
    invariants: Vec<ContractSpec>,
}

impl CollectedContracts {
    fn push(&mut self, kind: ContractKind, attr: TokenStream) -> Result<(), String> {
        let tokens: Vec<TokenTree> = attr.into_iter().collect();
        if tokens.is_empty() {
            return Err(format!("#[{}] requires a boolean expression", kind.label()));
        }
        match kind {
            ContractKind::Requires => {
                let raw_text = tokens_to_string(&tokens);
                self.requires.push(ContractSpec {
                    expr: tokens.into_iter().collect(),
                    raw_text,
                });
            }
            ContractKind::Invariant => {
                let raw_text = tokens_to_string(&tokens);
                self.invariants.push(ContractSpec {
                    expr: tokens.into_iter().collect(),
                    raw_text,
                });
            }
            ContractKind::Ensures => {
                self.ensures.push(parse_ensures(&tokens)?);
            }
        }
        Ok(())
    }

    fn push_raw_invariant(&mut self, spec: ContractSpec) {
        self.invariants.push(spec);
    }

    fn has_exit_checks(&self) -> bool {
        !self.ensures.is_empty() || !self.invariants.is_empty()
    }
}

struct OldSnapshot {
    name: String,
    expr: TokenStream,
}

fn is_double_colon(tokens: &[TokenTree], idx: usize) -> bool {
    matches!(tokens.get(idx), Some(TokenTree::Punct(p)) if p.as_char() == ':' && p.spacing() == Spacing::Joint)
        && matches!(tokens.get(idx + 1), Some(TokenTree::Punct(p)) if p.as_char() == ':')
}

fn is_double_pipe(tokens: &[TokenTree], idx: usize) -> bool {
    matches!(tokens.get(idx), Some(TokenTree::Punct(p)) if p.as_char() == '|' && p.spacing() == Spacing::Joint)
        && matches!(tokens.get(idx + 1), Some(TokenTree::Punct(p)) if p.as_char() == '|')
}

fn parse_ensures(tokens: &[TokenTree]) -> Result<EnsuresSpec, String> {
    if is_punct(&tokens[0], '|') && !is_double_pipe(tokens, 0) {
        let mut close = None;
        let mut depth = 0i32;
        for (idx, tt) in tokens.iter().enumerate().skip(1) {
            if is_punct(tt, '<') {
                depth += 1;
            } else if is_punct(tt, '>') {
                if depth > 0 {
                    depth -= 1;
                }
            } else if is_punct(tt, '|') && depth == 0 {
                close = Some(idx);
                break;
            }
        }
        let close = close.ok_or_else(|| {
            "unclosed return-value binding `|...|` in #[ensures(...)]".to_string()
        })?;
        let binding_tokens = &tokens[1..close];
        if binding_tokens.is_empty() {
            return Err("empty return-value binding `||` in #[ensures(...)]".to_string());
        }
        let cond_tokens = &tokens[close + 1..];
        if cond_tokens.is_empty() {
            return Err("missing postcondition expression after `|...|` in #[ensures]".to_string());
        }
        Ok(EnsuresSpec {
            binding: Some(binding_tokens.iter().cloned().collect()),
            cond: cond_tokens.iter().cloned().collect(),
            raw_text: tokens_to_string(tokens),
        })
    } else {
        Ok(EnsuresSpec {
            binding: None,
            cond: tokens.iter().cloned().collect(),
            raw_text: tokens_to_string(tokens),
        })
    }
}

/// Matches bare `requires`/`ensures`/`invariant`, `veritest::...`, or `::veritest::...`.
fn parse_contract_attr(group: &Group) -> Result<Option<(ContractKind, TokenStream)>, String> {
    if group.delimiter() != Delimiter::Bracket {
        return Ok(None);
    }
    let tokens: Vec<TokenTree> = group.stream().into_iter().collect();
    if tokens.is_empty() {
        return Ok(None);
    }
    let mut i = 0;
    let mut segments: Vec<String> = Vec::new();
    if is_double_colon(&tokens, i) {
        i += 2;
    }
    loop {
        let Some(TokenTree::Ident(id)) = tokens.get(i) else {
            return Ok(None);
        };
        segments.push(id.to_string());
        i += 1;
        if is_double_colon(&tokens, i) {
            i += 2;
            continue;
        }
        break;
    }
    let kind = match segments
        .iter()
        .map(String::as_str)
        .collect::<Vec<_>>()
        .as_slice()
    {
        ["requires"] | ["veritest", "requires"] => ContractKind::Requires,
        ["ensures"] | ["veritest", "ensures"] => ContractKind::Ensures,
        ["invariant"] | ["veritest", "invariant"] => ContractKind::Invariant,
        _ => return Ok(None),
    };
    let Some(TokenTree::Group(arg_group)) = tokens.get(i) else {
        return Ok(None);
    };
    if arg_group.delimiter() != Delimiter::Parenthesis || i + 1 != tokens.len() {
        return Err(format!(
            "expected `#[{}(...)]` attribute syntax",
            kind.label()
        ));
    }
    Ok(Some((kind, arg_group.stream())))
}

fn split_outer_attrs(tokens: &[TokenTree]) -> (Vec<(TokenTree, TokenTree)>, usize) {
    let mut attrs = Vec::new();
    let mut i = 0;
    while i + 1 < tokens.len() && is_punct(&tokens[i], '#') {
        if let TokenTree::Group(g) = &tokens[i + 1] {
            if g.delimiter() == Delimiter::Bracket {
                attrs.push((tokens[i].clone(), tokens[i + 1].clone()));
                i += 2;
                continue;
            }
        }
        break;
    }
    (attrs, i)
}

fn is_impl_item(tokens: &[TokenTree], start: usize) -> bool {
    let mut i = start;
    while let Some(tt) = tokens.get(i) {
        match tt {
            TokenTree::Ident(id) => {
                let s = id.to_string();
                if s == "impl" {
                    return true;
                }
                if s == "unsafe" || s == "default" {
                    i += 1;
                    continue;
                }
                return false;
            }
            _ => return false,
        }
    }
    false
}

/// Checks qualifiers strictly before the `fn` keyword and returns
/// `(fn_keyword_index, is_const, is_async)` if this item is a function.
fn scan_fn_header(tokens: &[TokenTree], start: usize) -> Option<(usize, bool, bool)> {
    let mut i = start;
    let mut is_const = false;
    let mut is_async = false;
    while let Some(tt) = tokens.get(i) {
        match tt {
            TokenTree::Ident(id) => match id.to_string().as_str() {
                "pub" => {
                    i += 1;
                    if matches!(tokens.get(i), Some(TokenTree::Group(g)) if g.delimiter() == Delimiter::Parenthesis)
                    {
                        i += 1;
                    }
                }
                "default" | "unsafe" => {
                    i += 1;
                }
                "const" => {
                    is_const = true;
                    i += 1;
                }
                "async" => {
                    is_async = true;
                    i += 1;
                }
                "extern" => {
                    i += 1;
                    if matches!(tokens.get(i), Some(TokenTree::Literal(_))) {
                        i += 1;
                    }
                }
                "fn" => return Some((i, is_const, is_async)),
                _ => return None,
            },
            _ => return None,
        }
    }
    None
}

fn has_ref_self_receiver(tokens: &[TokenTree], fn_idx: usize) -> bool {
    let mut i = fn_idx + 2; // skip `fn` and function name
                            // Skip optional generic parameter list `<...>`.
    if matches!(tokens.get(i), Some(tt) if is_punct(tt, '<')) {
        let mut depth = 0i32;
        while let Some(tt) = tokens.get(i) {
            if is_punct(tt, '<') {
                depth += 1;
            } else if is_punct(tt, '>') {
                depth -= 1;
                if depth == 0 {
                    i += 1;
                    break;
                }
            }
            i += 1;
        }
    }
    let Some(TokenTree::Group(params_group)) = tokens.get(i) else {
        return false;
    };
    if params_group.delimiter() != Delimiter::Parenthesis {
        return false;
    }
    let params: Vec<TokenTree> = params_group.stream().into_iter().collect();
    if params.is_empty() || !is_punct(&params[0], '&') {
        return false;
    }
    let mut p = 1;
    // Optional lifetime `'a`.
    if matches!(params.get(p), Some(tt) if is_punct(tt, '\'')) {
        p += 1;
        if !matches!(params.get(p), Some(TokenTree::Ident(_))) {
            return false;
        }
        p += 1;
    }
    // Optional `mut`.
    if matches!(params.get(p), Some(TokenTree::Ident(id)) if id.to_string() == "mut") {
        p += 1;
    }
    if !matches!(params.get(p), Some(TokenTree::Ident(id)) if id.to_string() == "self") {
        return false;
    }
    p += 1;
    p == params.len() || is_punct(&params[p], ',')
}

fn rewrite_old_exprs(
    stream: TokenStream,
    snapshots: &mut Vec<OldSnapshot>,
) -> Result<TokenStream, String> {
    let tokens: Vec<TokenTree> = stream.into_iter().collect();
    let mut out: Vec<TokenTree> = Vec::with_capacity(tokens.len());
    let mut i = 0;
    while i < tokens.len() {
        let preceded_by_dot_or_colon =
            i > 0 && (is_punct(&tokens[i - 1], '.') || is_punct(&tokens[i - 1], ':'));
        if !preceded_by_dot_or_colon {
            if let TokenTree::Ident(id) = &tokens[i] {
                if id.to_string() == "old" {
                    if let Some(TokenTree::Group(arg_group)) = tokens.get(i + 1) {
                        if arg_group.delimiter() == Delimiter::Parenthesis {
                            let inner = arg_group.stream();
                            if inner.is_empty() {
                                return Err(
                                    "`old()` requires a non-empty expression inside parentheses"
                                        .to_string(),
                                );
                            }
                            let name = format!("__veritest_old_{}", snapshots.len());
                            let ident = Ident::new(&name, id.span());
                            snapshots.push(OldSnapshot { name, expr: inner });
                            out.push(TokenTree::Ident(ident));
                            i += 2;
                            continue;
                        }
                    }
                }
            }
        }
        match &tokens[i] {
            TokenTree::Group(group) => {
                let inner = rewrite_old_exprs(group.stream(), snapshots)?;
                let mut rebuilt = Group::new(group.delimiter(), inner);
                rebuilt.set_span(group.span());
                out.push(TokenTree::Group(rebuilt));
            }
            other => out.push(other.clone()),
        }
        i += 1;
    }
    Ok(out.into_iter().collect())
}

fn can_precede_closure(tokens: &[TokenTree], idx: usize) -> bool {
    if idx == 0 {
        return true;
    }
    match &tokens[idx - 1] {
        TokenTree::Punct(p) => {
            matches!(
                p.as_char(),
                '=' | '(' | '[' | '{' | ',' | ';' | ':' | '>' | '?' | '!' | '&' | '*' | '+' | '-'
            )
        }
        TokenTree::Ident(id) => matches!(
            id.to_string().as_str(),
            "return"
                | "break"
                | "move"
                | "const"
                | "match"
                | "if"
                | "else"
                | "in"
                | "while"
                | "for"
                | "let"
                | "ref"
                | "mut"
        ),
        _ => false,
    }
}

/// Finds the matching closing `|` for a closure header starting at `open`,
/// returning the index immediately after the closing `|` if it looks like a
/// closure with a braced body (`|...| { ... }` or `|...| -> T { ... }`).
fn skip_braced_closure(tokens: &[TokenTree], open: usize) -> Option<usize> {
    if !can_precede_closure(tokens, open) {
        return None;
    }
    let mut i = open + 1;
    let mut angle = 0i32;
    while i < tokens.len() {
        match &tokens[i] {
            TokenTree::Punct(p) if p.as_char() == '<' => angle += 1,
            TokenTree::Punct(p) if p.as_char() == '>' && angle > 0 => angle -= 1,
            TokenTree::Punct(p) if p.as_char() == ';' => return None,
            TokenTree::Punct(p)
                if p.as_char() == '='
                    && p.spacing() == Spacing::Joint
                    && matches!(tokens.get(i + 1), Some(tt) if is_punct(tt, '>')) =>
            {
                return None;
            }
            TokenTree::Punct(p) if p.as_char() == '|' && angle == 0 => {
                let mut after = i + 1;
                if matches!(tokens.get(after), Some(TokenTree::Group(g)) if g.delimiter() == Delimiter::Brace)
                {
                    return Some(after + 1);
                }
                if tokens.get(after).is_some_and(|t| is_punct(t, '-'))
                    && tokens.get(after + 1).is_some_and(|t| is_punct(t, '>'))
                {
                    after += 2;
                    while let Some(tt) = tokens.get(after) {
                        if matches!(tt, TokenTree::Group(g) if g.delimiter() == Delimiter::Brace) {
                            return Some(after + 1);
                        }
                        if is_punct(tt, ';') || is_punct(tt, ',') {
                            return None;
                        }
                        after += 1;
                    }
                }
                return None;
            }
            _ => {}
        }
        i += 1;
    }
    None
}

/// Rewrites top-level `return` tokens to `break '__veritest_ret`, skipping
/// nested `fn`/`impl`/`trait` items, `async` blocks, and braced closures.
fn rewrite_returns_for_const(stream: TokenStream) -> (TokenStream, bool) {
    let tokens: Vec<TokenTree> = stream.into_iter().collect();
    let mut out: Vec<TokenTree> = Vec::with_capacity(tokens.len());
    let mut changed = false;
    let mut i = 0;
    while i < tokens.len() {
        // Skip nested `fn`, `impl`, or `trait` bodies verbatim.
        if let TokenTree::Ident(id) = &tokens[i] {
            let s = id.to_string();
            if s == "fn" || s == "impl" || s == "trait" {
                out.push(tokens[i].clone());
                i += 1;
                while i < tokens.len() {
                    let tt = tokens[i].clone();
                    let is_brace = matches!(
                        &tt,
                        TokenTree::Group(g) if g.delimiter() == Delimiter::Brace
                    );
                    let is_semi = is_punct(&tt, ';');
                    out.push(tt);
                    i += 1;
                    if is_brace || is_semi {
                        break;
                    }
                }
                continue;
            }
            // Skip `async { ... }` and `async move { ... }` blocks verbatim.
            if s == "async" {
                let next_brace = if matches!(
                    tokens.get(i + 1),
                    Some(TokenTree::Ident(m)) if m.to_string() == "move"
                ) {
                    i + 2
                } else {
                    i + 1
                };
                if matches!(
                    tokens.get(next_brace),
                    Some(TokenTree::Group(g)) if g.delimiter() == Delimiter::Brace
                ) {
                    for tt in &tokens[i..=next_brace] {
                        out.push(tt.clone());
                    }
                    i = next_brace + 1;
                    continue;
                }
            }
            // Rewrite `return` to `break '__veritest_ret`.
            if s == "return" {
                let replacement: TokenStream = "break '__veritest_ret"
                    .parse()
                    .expect("valid break label tokens");
                for mut tt in replacement {
                    tt.set_span(id.span());
                    out.push(tt);
                }
                changed = true;
                i += 1;
                continue;
            }
        }
        // Skip `|| { ... }` closures verbatim.
        if is_double_pipe(&tokens, i)
            && matches!(
                tokens.get(i + 2),
                Some(TokenTree::Group(g)) if g.delimiter() == Delimiter::Brace
            )
        {
            out.push(tokens[i].clone());
            out.push(tokens[i + 1].clone());
            out.push(tokens[i + 2].clone());
            i += 3;
            continue;
        }
        // Skip `|...| { ... }` and `|...| -> T { ... }` closures verbatim.
        if is_punct(&tokens[i], '|') && !is_double_pipe(&tokens, i) {
            if let Some(end) = skip_braced_closure(&tokens, i) {
                for tt in &tokens[i..end] {
                    out.push(tt.clone());
                }
                i = end;
                continue;
            }
        }
        match &tokens[i] {
            TokenTree::Group(group) => {
                let (inner, inner_changed) = rewrite_returns_for_const(group.stream());
                changed |= inner_changed;
                let mut rebuilt = Group::new(group.delimiter(), inner);
                rebuilt.set_span(group.span());
                out.push(TokenTree::Group(rebuilt));
            }
            other => out.push(other.clone()),
        }
        i += 1;
    }
    (out.into_iter().collect(), changed)
}

fn emit_assert(message: &str, expr: &TokenStream) -> TokenStream {
    let msg_lit = Literal::string(message);
    let scaffold: TokenStream = format!("::core::assert!(__VERITEST_EXPR__, \"{{}}\", {msg_lit});")
        .parse()
        .expect("assert scaffold tokens");
    splice_placeholder(scaffold, "__VERITEST_EXPR__", expr)
}

fn build_checked_block(
    fn_name: &str,
    is_const: bool,
    is_async: bool,
    body_stream: &TokenStream,
    collected: &CollectedContracts,
) -> Result<TokenStream, String> {
    let mut out = TokenStream::new();

    // 1. Preconditions run first, before invariants and `old(...)` snapshots.
    for req in &collected.requires {
        let msg = format!(
            "veritest precondition failed in `{fn_name}`: {}",
            req.raw_text
        );
        out.extend(emit_assert(&msg, &req.expr));
    }

    // 2. Entry invariants.
    for inv in &collected.invariants {
        let msg = format!(
            "veritest entry invariant failed in `{fn_name}`: {}",
            inv.raw_text
        );
        out.extend(emit_assert(&msg, &inv.expr));
    }

    // 3. Rewrite `old(...)` expressions inside postconditions and bind snapshots.
    let mut snapshots: Vec<OldSnapshot> = Vec::new();
    let mut rewritten_ensures: Vec<(Option<TokenStream>, TokenStream, String)> =
        Vec::with_capacity(collected.ensures.len());
    for ens in &collected.ensures {
        let cond = rewrite_old_exprs(ens.cond.clone(), &mut snapshots)?;
        rewritten_ensures.push((ens.binding.clone(), cond, ens.raw_text.clone()));
    }
    for (idx, snap) in snapshots.iter().enumerate() {
        let placeholder = format!("__VERITEST_OLD_{idx}__");
        let scaffold: TokenStream = format!("let {} = {placeholder};", snap.name)
            .parse()
            .expect("old snapshot binding tokens");
        out.extend(splice_placeholder(scaffold, &placeholder, &snap.expr));
    }

    // 4. Execute the function body and capture its return value.
    let exec_scaffold: TokenStream;
    let body_to_splice: TokenStream;
    if is_const {
        let (rewritten, rewrote_return) = rewrite_returns_for_const(body_stream.clone());
        if rewrote_return {
            exec_scaffold = "#[allow(clippy::let_unit_value)] let __veritest_result = '__veritest_ret: { __VERITEST_BODY__ };"
                .parse()
                .expect("const labeled block scaffold");
            body_to_splice = rewritten;
        } else {
            exec_scaffold =
                "#[allow(clippy::let_unit_value)] let __veritest_result = { __VERITEST_BODY__ };"
                    .parse()
                    .expect("const block scaffold");
            body_to_splice = body_stream.clone();
        }
    } else if is_async {
        exec_scaffold = "#[allow(clippy::let_unit_value)] let __veritest_result = async { __VERITEST_BODY__ }.await;"
            .parse()
            .expect("async block scaffold");
        body_to_splice = body_stream.clone();
    } else {
        exec_scaffold = "#[allow(clippy::let_unit_value, clippy::redundant_closure_call)] let __veritest_result = (|| { __VERITEST_BODY__ })();"
            .parse()
            .expect("closure wrapper scaffold");
        body_to_splice = body_stream.clone();
    }
    out.extend(splice_placeholder(
        exec_scaffold,
        "__VERITEST_BODY__",
        &body_to_splice,
    ));

    // 5. Exit invariants.
    for inv in &collected.invariants {
        let msg = format!(
            "veritest exit invariant failed in `{fn_name}`: {}",
            inv.raw_text
        );
        out.extend(emit_assert(&msg, &inv.expr));
    }

    // 6. Postconditions, each in its own block so bindings never collide.
    for (binding, cond, raw_text) in &rewritten_ensures {
        let msg = format!("veritest postcondition failed in `{fn_name}`: {raw_text}");
        let assert_ts = emit_assert(&msg, cond);
        let mut block = TokenStream::new();
        if let Some(pat) = binding {
            let bind_scaffold: TokenStream = "let __VERITEST_PAT__ = &__veritest_result;"
                .parse()
                .expect("ensures binding scaffold");
            block.extend(splice_placeholder(bind_scaffold, "__VERITEST_PAT__", pat));
        }
        block.extend(assert_ts);
        out.extend([TokenTree::Group(Group::new(Delimiter::Brace, block))]);
    }

    // 7. Return the captured result.
    let ret: TokenStream = "__veritest_result".parse().expect("result ident tokens");
    out.extend(ret);
    Ok(out)
}

fn expand_fn_tokens(
    tokens: &[TokenTree],
    mut collected: CollectedContracts,
) -> Result<TokenStream, String> {
    let (attrs, after_attrs) = split_outer_attrs(tokens);
    let mut preserved_attrs = Vec::new();
    for (hash, bracket) in attrs {
        if let TokenTree::Group(g) = &bracket {
            if let Some((kind, attr_args)) = parse_contract_attr(g)? {
                collected.push(kind, attr_args)?;
                continue;
            }
        }
        preserved_attrs.push(hash);
        preserved_attrs.push(bracket);
    }

    let Some((fn_idx, is_const, is_async)) = scan_fn_header(tokens, after_attrs) else {
        return Err("contract attributes may only be applied to functions (or `impl` blocks for #[invariant])".to_string());
    };
    let Some(TokenTree::Ident(fn_name_ident)) = tokens.get(fn_idx + 1) else {
        return Err("expected a function name after `fn`".to_string());
    };
    let fn_name = fn_name_ident.to_string();

    let Some(body_idx) = tokens.len().checked_sub(1) else {
        return Err(format!("expected a body for function `{fn_name}`"));
    };
    let TokenTree::Group(body_group) = &tokens[body_idx] else {
        return Err(format!(
            "contract attributes require a function body on `{fn_name}`"
        ));
    };
    if body_group.delimiter() != Delimiter::Brace {
        return Err(format!(
            "contract attributes require a braced function body on `{fn_name}`"
        ));
    }

    let body_stream = body_group.stream();
    let new_body_stream = if !collected.has_exit_checks() {
        let mut req_checks = TokenStream::new();
        for req in &collected.requires {
            let msg = format!(
                "veritest precondition failed in `{fn_name}`: {}",
                req.raw_text
            );
            req_checks.extend(emit_assert(&msg, &req.expr));
        }
        let mut body = TokenStream::new();
        if !cfg!(feature = "always-check-contracts") {
            let cfg_attr: TokenStream = "#[cfg(any(test, debug_assertions))]"
                .parse()
                .expect("cfg attr tokens");
            body.extend(cfg_attr);
        }
        body.extend([TokenTree::Group(Group::new(Delimiter::Brace, req_checks))]);
        body.extend(body_stream);
        body
    } else {
        let checked = build_checked_block(&fn_name, is_const, is_async, &body_stream, &collected)?;
        if cfg!(feature = "always-check-contracts") {
            checked
        } else {
            let mut body = TokenStream::new();
            let off_cfg: TokenStream = "#[cfg(not(any(test, debug_assertions)))]"
                .parse()
                .expect("off cfg attr tokens");
            body.extend(off_cfg);
            body.extend([TokenTree::Group(Group::new(Delimiter::Brace, body_stream))]);
            let on_cfg: TokenStream = "#[cfg(any(test, debug_assertions))]"
                .parse()
                .expect("on cfg attr tokens");
            body.extend(on_cfg);
            body.extend([TokenTree::Group(Group::new(Delimiter::Brace, checked))]);
            body
        }
    };

    let mut out = TokenStream::new();
    out.extend(preserved_attrs);
    out.extend(tokens[after_attrs..body_idx].iter().cloned());
    let mut new_body = Group::new(Delimiter::Brace, new_body_stream);
    new_body.set_span(body_group.span());
    out.extend([TokenTree::Group(new_body)]);
    Ok(out)
}

fn expand_impl_tokens(
    tokens: &[TokenTree],
    after_attrs: usize,
    inv_spec: &ContractSpec,
) -> Result<TokenStream, String> {
    let Some(body_idx) = tokens.len().checked_sub(1) else {
        return Err("expected a body for `impl` block".to_string());
    };
    let TokenTree::Group(body_group) = &tokens[body_idx] else {
        return Err("expected a braced body for `impl` block".to_string());
    };
    if body_group.delimiter() != Delimiter::Brace {
        return Err("expected a braced body for `impl` block".to_string());
    }

    let inner_tokens: Vec<TokenTree> = body_group.stream().into_iter().collect();
    let mut new_inner = TokenStream::new();
    let mut current: Vec<TokenTree> = Vec::new();
    for tt in inner_tokens {
        let is_semi = is_punct(&tt, ';');
        let is_brace = matches!(
            &tt,
            TokenTree::Group(g) if g.delimiter() == Delimiter::Brace
        );
        current.push(tt);
        if is_semi {
            new_inner.extend(current.drain(..));
        } else if is_brace {
            let item = std::mem::take(&mut current);
            let (_, item_after_attrs) = split_outer_attrs(&item);
            if let Some((fn_idx, _, _)) = scan_fn_header(&item, item_after_attrs) {
                if has_ref_self_receiver(&item, fn_idx) {
                    let mut collected = CollectedContracts::default();
                    collected.push_raw_invariant(inv_spec.clone());
                    new_inner.extend(expand_fn_tokens(&item, collected)?);
                    continue;
                }
            }
            new_inner.extend(item);
        }
    }
    if !current.is_empty() {
        new_inner.extend(current);
    }

    let mut out = TokenStream::new();
    out.extend(tokens[..after_attrs].iter().cloned());
    out.extend(tokens[after_attrs..body_idx].iter().cloned());
    let mut new_body = Group::new(Delimiter::Brace, new_inner);
    new_body.set_span(body_group.span());
    out.extend([TokenTree::Group(new_body)]);
    Ok(out)
}

pub fn expand_contract(
    kind: ContractKind,
    attr: TokenStream,
    item: TokenStream,
) -> Result<TokenStream, String> {
    let tokens: Vec<TokenTree> = item.into_iter().collect();
    let (_, after_attrs) = split_outer_attrs(&tokens);
    if kind == ContractKind::Invariant && is_impl_item(&tokens, after_attrs) {
        let attr_tokens: Vec<TokenTree> = attr.into_iter().collect();
        if attr_tokens.is_empty() {
            return Err("#[invariant] requires a boolean expression".to_string());
        }
        let inv_spec = ContractSpec {
            raw_text: tokens_to_string(&attr_tokens),
            expr: attr_tokens.into_iter().collect(),
        };
        return expand_impl_tokens(&tokens, after_attrs, &inv_spec);
    }

    let mut collected = CollectedContracts::default();
    collected.push(kind, attr)?;
    expand_fn_tokens(&tokens, collected)
}
