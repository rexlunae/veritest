use proc_macro::{Delimiter, Group, TokenStream, TokenTree};

use crate::parse::{is_punct, split_commas, tokens_to_string, validate_type};

struct Field {
    name: Option<String>,
    ty: String,
    refs_self: bool,
}

enum Shape {
    Unit,
    Tuple(Vec<Field>),
    Named(Vec<Field>),
}

impl Shape {
    fn refs_self(&self) -> bool {
        match self {
            Shape::Unit => false,
            Shape::Tuple(fields) | Shape::Named(fields) => fields.iter().any(|f| f.refs_self),
        }
    }
}

struct Variant {
    name: String,
    shape: Shape,
}

enum GenericParam {
    Type {
        name: String,
        bounds: Option<String>,
    },
    Const {
        name: String,
        decl: String,
    },
}

struct Generics {
    params: Vec<GenericParam>,
    where_clause: String,
}

impl Generics {
    fn empty() -> Self {
        Self {
            params: Vec::new(),
            where_clause: String::new(),
        }
    }

    fn impl_generics(&self) -> String {
        if self.params.is_empty() {
            return String::new();
        }
        let parts: Vec<String> = self
            .params
            .iter()
            .map(|p| match p {
                GenericParam::Type { name, bounds } => match bounds {
                    Some(b) if !b.is_empty() => format!("{name}: {ARB} + {b}"),
                    _ => format!("{name}: {ARB}"),
                },
                GenericParam::Const { decl, .. } => decl.clone(),
            })
            .collect();
        format!("<{}>", parts.join(", "))
    }

    fn ty_generics(&self) -> String {
        if self.params.is_empty() {
            return String::new();
        }
        let parts: Vec<&str> = self
            .params
            .iter()
            .map(|p| match p {
                GenericParam::Type { name, .. } | GenericParam::Const { name, .. } => name.as_str(),
            })
            .collect();
        format!("<{}>", parts.join(", "))
    }
}

fn contains_ident(tokens: &[TokenTree], target: &str) -> bool {
    for tt in tokens {
        match tt {
            TokenTree::Ident(id) if id.to_string() == target => return true,
            TokenTree::Group(g) => {
                let inner: Vec<TokenTree> = g.stream().into_iter().collect();
                if contains_ident(&inner, target) {
                    return true;
                }
            }
            _ => {}
        }
    }
    false
}

fn skip_attrs(tokens: &[TokenTree], i: &mut usize) {
    while *i + 1 < tokens.len()
        && is_punct(&tokens[*i], '#')
        && matches!(&tokens[*i + 1], TokenTree::Group(g) if g.delimiter() == Delimiter::Bracket)
    {
        *i += 2;
    }
}

fn skip_visibility(tokens: &[TokenTree], i: &mut usize) {
    if matches!(tokens.get(*i), Some(TokenTree::Ident(id)) if id.to_string() == "pub") {
        *i += 1;
        if matches!(tokens.get(*i), Some(TokenTree::Group(g)) if g.delimiter() == Delimiter::Parenthesis)
        {
            *i += 1;
        }
    }
}

fn parse_generics(tokens: &[TokenTree], i: &mut usize) -> Result<Vec<GenericParam>, String> {
    if !matches!(tokens.get(*i), Some(tt) if is_punct(tt, '<')) {
        return Ok(Vec::new());
    }
    let start = *i + 1;
    let mut depth = 0i32;
    let mut close = None;
    for (idx, tt) in tokens.iter().enumerate().skip(*i) {
        if is_punct(tt, '<') {
            depth += 1;
        } else if is_punct(tt, '>') {
            depth -= 1;
            if depth == 0 {
                close = Some(idx);
                break;
            }
        }
    }
    let close = close.ok_or_else(|| "unbalanced `<...>` in generic parameters".to_string())?;
    let mut params = Vec::new();
    for part in split_commas(&tokens[start..close]) {
        if part.is_empty() {
            continue;
        }
        if matches!(part.first(), Some(TokenTree::Punct(p)) if p.as_char() == '\'') {
            return Err("#[derive(Arbitrary)] does not support lifetime parameters".to_string());
        }
        if matches!(part.first(), Some(TokenTree::Ident(id)) if id.to_string() == "const") {
            let Some(TokenTree::Ident(id)) = part.get(1) else {
                return Err(format!(
                    "expected const generic name, found `{}`",
                    tokens_to_string(&part)
                ));
            };
            params.push(GenericParam::Const {
                name: id.to_string(),
                decl: tokens_to_string(&part),
            });
            continue;
        }
        let Some(TokenTree::Ident(id)) = part.first() else {
            return Err(format!(
                "expected generic parameter name, found `{}`",
                tokens_to_string(&part)
            ));
        };
        let bounds = if matches!(part.get(1), Some(tt) if is_punct(tt, ':')) {
            Some(tokens_to_string(&part[2..]))
        } else if part.len() == 1 {
            None
        } else {
            return Err(format!(
                "unsupported generic parameter `{}`",
                tokens_to_string(&part)
            ));
        };
        params.push(GenericParam::Type {
            name: id.to_string(),
            bounds,
        });
    }
    *i = close + 1;
    Ok(params)
}

fn parse_where_clause(tokens: &[TokenTree], i: &mut usize) -> String {
    if !matches!(tokens.get(*i), Some(TokenTree::Ident(id)) if id.to_string() == "where") {
        return String::new();
    }
    let start = *i;
    while *i < tokens.len() {
        let stop = matches!(&tokens[*i], TokenTree::Group(g) if g.delimiter() == Delimiter::Brace)
            || is_punct(&tokens[*i], ';');
        if stop {
            break;
        }
        *i += 1;
    }
    format!(" {}", tokens_to_string(&tokens[start..*i]))
}

fn parse_named_fields(group: &Group, self_name: &str) -> Result<Vec<Field>, String> {
    let tokens: Vec<TokenTree> = group.stream().into_iter().collect();
    let mut fields = Vec::new();
    for part in split_commas(&tokens) {
        if part.is_empty() {
            continue;
        }
        let mut i = 0;
        skip_attrs(&part, &mut i);
        skip_visibility(&part, &mut i);
        let name = match part.get(i) {
            Some(TokenTree::Ident(id)) => id.to_string(),
            _ => {
                return Err(format!(
                    "expected struct field name, found `{}`",
                    tokens_to_string(&part[i..])
                ))
            }
        };
        i += 1;
        if !matches!(part.get(i), Some(tt) if is_punct(tt, ':')) {
            return Err(format!("expected `:` after field `{name}`"));
        }
        i += 1;
        let ty_tokens = &part[i..];
        validate_type(ty_tokens).map_err(|err| format!("field `{name}`: {err}"))?;
        fields.push(Field {
            name: Some(name),
            ty: tokens_to_string(ty_tokens),
            refs_self: contains_ident(ty_tokens, self_name),
        });
    }
    Ok(fields)
}

fn parse_tuple_fields(group: &Group, self_name: &str) -> Result<Vec<Field>, String> {
    let tokens: Vec<TokenTree> = group.stream().into_iter().collect();
    let mut fields = Vec::new();
    for part in split_commas(&tokens) {
        if part.is_empty() {
            continue;
        }
        let mut i = 0;
        skip_attrs(&part, &mut i);
        skip_visibility(&part, &mut i);
        let ty_tokens = &part[i..];
        validate_type(ty_tokens).map_err(|err| format!("tuple field: {err}"))?;
        fields.push(Field {
            name: None,
            ty: tokens_to_string(ty_tokens),
            refs_self: contains_ident(ty_tokens, self_name),
        });
    }
    Ok(fields)
}

fn parse_variants(group: &Group, self_name: &str) -> Result<Vec<Variant>, String> {
    let tokens: Vec<TokenTree> = group.stream().into_iter().collect();
    let mut variants = Vec::new();
    for part in split_commas(&tokens) {
        if part.is_empty() {
            continue;
        }
        let mut i = 0;
        skip_attrs(&part, &mut i);
        let name = match part.get(i) {
            Some(TokenTree::Ident(id)) => id.to_string(),
            _ => {
                return Err(format!(
                    "expected enum variant name, found `{}`",
                    tokens_to_string(&part[i..])
                ))
            }
        };
        i += 1;
        let shape = match part.get(i) {
            None => Shape::Unit,
            Some(TokenTree::Group(g)) if g.delimiter() == Delimiter::Parenthesis => {
                let fields = parse_tuple_fields(g, self_name)?;
                i += 1;
                Shape::Tuple(fields)
            }
            Some(TokenTree::Group(g)) if g.delimiter() == Delimiter::Brace => {
                let fields = parse_named_fields(g, self_name)?;
                i += 1;
                Shape::Named(fields)
            }
            Some(other) => {
                return Err(format!(
                    "unsupported syntax in enum variant `{name}`: `{}`",
                    tokens_to_string(std::slice::from_ref(other))
                ))
            }
        };
        if i != part.len() {
            return Err(format!(
                "unsupported syntax in enum variant `{name}`: `{}`",
                tokens_to_string(&part[i..])
            ));
        }
        variants.push(Variant { name, shape });
    }
    Ok(variants)
}

enum ItemKind {
    Struct(Shape),
    Enum(Vec<Variant>),
}

fn parse_item(tokens: &[TokenTree]) -> Result<(String, Generics, ItemKind), String> {
    let mut i = 0;
    skip_attrs(tokens, &mut i);
    skip_visibility(tokens, &mut i);
    let kind = match tokens.get(i) {
        Some(TokenTree::Ident(id)) => id.to_string(),
        _ => {
            return Err("#[derive(Arbitrary)] may only be applied to a struct or enum".to_string())
        }
    };
    if kind != "struct" && kind != "enum" {
        return Err("#[derive(Arbitrary)] supports only structs and enums".to_string());
    }
    i += 1;
    let name = match tokens.get(i) {
        Some(TokenTree::Ident(id)) => id.to_string(),
        _ => return Err("expected a type name".to_string()),
    };
    i += 1;
    let params = parse_generics(tokens, &mut i)?;
    let mut generics = Generics::empty();
    generics.params = params;

    let item = if kind == "struct" {
        match tokens.get(i) {
            Some(TokenTree::Group(g)) if g.delimiter() == Delimiter::Parenthesis => {
                let fields = parse_tuple_fields(g, &name)?;
                i += 1;
                generics.where_clause = parse_where_clause(tokens, &mut i);
                if matches!(tokens.get(i), Some(tt) if is_punct(tt, ';')) {
                    i += 1;
                }
                ItemKind::Struct(Shape::Tuple(fields))
            }
            _ => {
                generics.where_clause = parse_where_clause(tokens, &mut i);
                match tokens.get(i) {
                    Some(TokenTree::Group(g)) if g.delimiter() == Delimiter::Brace => {
                        i += 1;
                        ItemKind::Struct(Shape::Named(parse_named_fields(g, &name)?))
                    }
                    Some(tt) if is_punct(tt, ';') => {
                        i += 1;
                        ItemKind::Struct(Shape::Unit)
                    }
                    None => ItemKind::Struct(Shape::Unit),
                    _ => return Err(format!("unsupported struct syntax for `{name}`")),
                }
            }
        }
    } else {
        generics.where_clause = parse_where_clause(tokens, &mut i);
        let Some(TokenTree::Group(g)) = tokens.get(i) else {
            return Err(format!("expected a body for enum `{name}`"));
        };
        if g.delimiter() != Delimiter::Brace {
            return Err(format!("expected `{{ ... }}` for enum `{name}`"));
        }
        i += 1;
        let variants = parse_variants(g, &name)?;
        if variants.is_empty() {
            return Err(format!(
                "#[derive(Arbitrary)] does not support empty enum `{name}`"
            ));
        }
        ItemKind::Enum(variants)
    };
    if i != tokens.len() {
        return Err(format!(
            "unsupported tokens after type `{name}`: `{}`",
            tokens_to_string(&tokens[i..])
        ));
    }
    Ok((name, generics, item))
}

const ARB: &str = "::veritest::Arbitrary";
const RNG: &str = "::veritest::Rng";

fn arbitrary_expr(prefix: &str, shape: &Shape) -> String {
    match shape {
        Shape::Unit => prefix.to_string(),
        Shape::Tuple(fields) => {
            let args: Vec<String> = fields
                .iter()
                .map(|f| {
                    format!(
                        "<{} as {ARB}>::arbitrary_at_depth(rng, depth.saturating_sub(1))",
                        f.ty
                    )
                })
                .collect();
            format!("{prefix}({})", args.join(", "))
        }
        Shape::Named(fields) => {
            if fields.is_empty() {
                format!("{prefix} {{}}")
            } else {
                let args: Vec<String> = fields
                    .iter()
                    .map(|f| {
                        format!(
                            "{}: <{} as {ARB}>::arbitrary_at_depth(rng, depth.saturating_sub(1))",
                            f.name.as_deref().expect("named field"),
                            f.ty
                        )
                    })
                    .collect();
                format!("{prefix} {{ {} }}", args.join(", "))
            }
        }
    }
}

fn construct_expr(shape: &Shape, target: Option<usize>, replacement: &str) -> String {
    match shape {
        Shape::Unit => "Self".to_string(),
        Shape::Tuple(fields) => {
            let args: Vec<String> = fields
                .iter()
                .enumerate()
                .map(|(j, _)| {
                    if Some(j) == target {
                        replacement.to_string()
                    } else {
                        format!("self.{j}.clone()")
                    }
                })
                .collect();
            format!("Self({})", args.join(", "))
        }
        Shape::Named(fields) => {
            if fields.is_empty() {
                "Self {}".to_string()
            } else {
                let args: Vec<String> = fields
                    .iter()
                    .enumerate()
                    .map(|(j, f)| {
                        let name = f.name.as_deref().expect("named field");
                        if Some(j) == target {
                            format!("{name}: {replacement}")
                        } else {
                            format!("{name}: self.{name}.clone()")
                        }
                    })
                    .collect();
                format!("Self {{ {} }}", args.join(", "))
            }
        }
    }
}

fn value_expr(shape: &Shape, target: usize, replacement: &str) -> String {
    match shape {
        Shape::Unit => replacement.to_string(),
        Shape::Tuple(fields) => {
            let args: Vec<String> = fields
                .iter()
                .enumerate()
                .map(|(j, _)| {
                    if j == target {
                        replacement.to_string()
                    } else {
                        format!("(*__f{j}).clone()")
                    }
                })
                .collect();
            format!("({})", args.join(", "))
        }
        Shape::Named(fields) => {
            let args: Vec<String> = fields
                .iter()
                .enumerate()
                .map(|(j, f)| {
                    let name = f.name.as_deref().expect("named field");
                    if j == target {
                        format!("{name}: {replacement}")
                    } else {
                        format!("{name}: (*__f{j}).clone()")
                    }
                })
                .collect();
            format!("{{ {} }}", args.join(", "))
        }
    }
}

fn pattern_expr(prefix: &str, shape: &Shape) -> String {
    match shape {
        Shape::Unit => prefix.to_string(),
        Shape::Tuple(fields) => {
            let binds: Vec<String> = (0..fields.len()).map(|j| format!("__f{j}")).collect();
            format!("{prefix}({})", binds.join(", "))
        }
        Shape::Named(fields) => {
            if fields.is_empty() {
                format!("{prefix} {{}}")
            } else {
                let binds: Vec<String> = fields
                    .iter()
                    .enumerate()
                    .map(|(j, f)| format!("{}: __f{j}", f.name.as_deref().expect("named field")))
                    .collect();
                format!("{prefix} {{ {} }}", binds.join(", "))
            }
        }
    }
}

fn generate_struct(name: &str, generics: &Generics, shape: &Shape) -> String {
    let impl_g = generics.impl_generics();
    let ty_g = generics.ty_generics();
    let where_c = &generics.where_clause;
    let shrink_body = match shape {
        Shape::Unit => "::std::vec::Vec::new()".to_string(),
        Shape::Tuple(fields) | Shape::Named(fields) if fields.is_empty() => {
            "::std::vec::Vec::new()".to_string()
        }
        Shape::Tuple(fields) | Shape::Named(fields) => {
            let mut body =
                String::from("let mut out: ::std::vec::Vec<Self> = ::std::vec::Vec::new();\n");
            for (j, field) in fields.iter().enumerate() {
                let access = match shape {
                    Shape::Tuple(_) => format!("self.{j}"),
                    Shape::Named(_) => {
                        format!("self.{}", field.name.as_deref().expect("named field"))
                    }
                    Shape::Unit => unreachable!(),
                };
                body.push_str(&format!(
                    "for __cand in <{} as {ARB}>::shrink_candidates(&{access}) {{\n",
                    field.ty
                ));
                body.push_str(&format!(
                    "    out.push({});\n",
                    construct_expr(shape, Some(j), "__cand")
                ));
                body.push_str("}\n");
            }
            body.push_str("out");
            body
        }
    };
    format!(
        "impl{impl_g} {ARB} for {name}{ty_g}{where_c} {{\n    #[allow(unused_variables)]\n    fn arbitrary_at_depth(rng: &mut {RNG}, depth: usize) -> Self {{\n        {}\n    }}\n    fn shrink_candidates(&self) -> ::std::vec::Vec<Self> {{\n        {}\n    }}\n}}\n",
        arbitrary_expr("Self", shape),
        shrink_body
    )
}

fn enum_variant_arm(variant: &Variant, default_unit: Option<&str>) -> String {
    let prefix = format!("Self::{}", variant.name);
    let seed_default = default_unit.filter(|&u| u != variant.name);
    match &variant.shape {
        Shape::Unit => match seed_default {
            Some(u) => format!("{prefix} => ::std::vec![Self::{u}],\n"),
            None => format!("{prefix} => ::std::vec::Vec::new(),\n"),
        },
        Shape::Tuple(fields) if fields.is_empty() => match seed_default {
            Some(u) => format!("{prefix}() => ::std::vec![Self::{u}],\n"),
            None => format!("{prefix}() => ::std::vec::Vec::new(),\n"),
        },
        Shape::Named(fields) if fields.is_empty() => match seed_default {
            Some(u) => format!("{prefix} {{}} => ::std::vec![Self::{u}],\n"),
            None => format!("{prefix} {{}} => ::std::vec::Vec::new(),\n"),
        },
        Shape::Tuple(fields) | Shape::Named(fields) => {
            let pattern = pattern_expr(&prefix, &variant.shape);
            let mut body =
                String::from("let mut out: ::std::vec::Vec<Self> = ::std::vec::Vec::new();\n");
            if let Some(u) = seed_default {
                body.push_str(&format!("out.push(Self::{u});\n"));
            }
            for (j, field) in fields.iter().enumerate() {
                body.push_str(&format!(
                    "for __cand in <{} as {ARB}>::shrink_candidates(__f{j}) {{\n",
                    field.ty
                ));
                let value = value_expr(&variant.shape, j, "__cand");
                let reconstructed = match variant.shape {
                    Shape::Tuple(_) => format!("{prefix}{value}"),
                    Shape::Named(_) => format!("{prefix} {value}"),
                    Shape::Unit => unreachable!(),
                };
                body.push_str(&format!("    out.push({reconstructed});\n"));
                body.push_str("}\n");
            }
            body.push_str("out");
            format!("{pattern} => {{\n{body}\n}},\n")
        }
    }
}

fn generate_enum(name: &str, generics: &Generics, variants: &[Variant]) -> String {
    let impl_g = generics.impl_generics();
    let ty_g = generics.ty_generics();
    let where_c = &generics.where_clause;
    let leaf_indices: Vec<usize> = variants
        .iter()
        .enumerate()
        .filter(|(_, v)| !v.shape.refs_self())
        .map(|(idx, _)| idx)
        .collect();

    let picker = if !leaf_indices.is_empty() && leaf_indices.len() < variants.len() {
        let mut s = format!(
            "let __variant_idx = if depth == 0 {{\n    match rng.below({}u64) {{\n",
            leaf_indices.len()
        );
        for (pos, &real_idx) in leaf_indices.iter().enumerate() {
            s.push_str(&format!("        {pos} => {real_idx}usize,\n"));
        }
        s.push_str(&format!(
            "        _ => ::core::unreachable!(),\n    }}\n}} else {{\n    rng.below({}u64) as usize\n}};\nmatch __variant_idx {{\n",
            variants.len()
        ));
        s
    } else {
        format!("match rng.below({}u64) as usize {{\n", variants.len())
    };

    let mut arbitrary = picker;
    for (idx, variant) in variants.iter().enumerate() {
        let prefix = format!("Self::{}", variant.name);
        arbitrary.push_str(&format!(
            "    {idx} => {},\n",
            arbitrary_expr(&prefix, &variant.shape)
        ));
    }
    arbitrary.push_str("    _ => ::core::unreachable!(),\n}");

    let default_unit = match variants[0].shape {
        Shape::Unit => Some(variants[0].name.as_str()),
        _ => None,
    };
    let mut shrink = String::from("match self {\n");
    for variant in variants {
        shrink.push_str("    ");
        shrink.push_str(&enum_variant_arm(variant, default_unit));
    }
    shrink.push('}');
    format!(
        "impl{impl_g} {ARB} for {name}{ty_g}{where_c} {{\n    #[allow(unused_variables)]\n    fn arbitrary_at_depth(rng: &mut {RNG}, depth: usize) -> Self {{\n        {arbitrary}\n    }}\n    fn shrink_candidates(&self) -> ::std::vec::Vec<Self> {{\n        {shrink}\n    }}\n}}\n"
    )
}

pub fn expand_derive(item: TokenStream) -> Result<String, String> {
    let tokens: Vec<TokenTree> = item.into_iter().collect();
    let (name, generics, kind) = parse_item(&tokens)?;
    Ok(match kind {
        ItemKind::Struct(shape) => generate_struct(&name, &generics, &shape),
        ItemKind::Enum(variants) => generate_enum(&name, &generics, &variants),
    })
}
