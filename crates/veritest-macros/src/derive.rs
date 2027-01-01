use proc_macro::{Delimiter, Group, TokenStream, TokenTree};

use crate::parse::{is_punct, split_commas, tokens_to_string, validate_type};

struct Field {
    name: Option<String>,
    ty: String,
}

enum Shape {
    Unit,
    Tuple(Vec<Field>),
    Named(Vec<Field>),
}

struct Variant {
    name: String,
    shape: Shape,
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

fn parse_named_fields(group: &Group) -> Result<Vec<Field>, String> {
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
        });
    }
    Ok(fields)
}

fn parse_tuple_fields(group: &Group) -> Result<Vec<Field>, String> {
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
        });
    }
    Ok(fields)
}
fn parse_variants(group: &Group) -> Result<Vec<Variant>, String> {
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
                let fields = parse_tuple_fields(g)?;
                i += 1;
                Shape::Tuple(fields)
            }
            Some(TokenTree::Group(g)) if g.delimiter() == Delimiter::Brace => {
                let fields = parse_named_fields(g)?;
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

fn parse_item(tokens: &[TokenTree]) -> Result<(String, ItemKind), String> {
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
    if matches!(tokens.get(i), Some(TokenTree::Punct(p)) if p.as_char() == '<') {
        return Err(format!(
            "#[derive(Arbitrary)] does not support generic types (`{name}`)"
        ));
    }
    let item = if kind == "struct" {
        match tokens.get(i) {
            Some(TokenTree::Group(g)) if g.delimiter() == Delimiter::Brace => {
                i += 1;
                ItemKind::Struct(Shape::Named(parse_named_fields(g)?))
            }
            Some(TokenTree::Group(g)) if g.delimiter() == Delimiter::Parenthesis => {
                let fields = parse_tuple_fields(g)?;
                i += 1;
                if matches!(tokens.get(i), Some(tt) if is_punct(tt, ';')) {
                    i += 1;
                }
                ItemKind::Struct(Shape::Tuple(fields))
            }
            Some(tt) if is_punct(tt, ';') => {
                i += 1;
                ItemKind::Struct(Shape::Unit)
            }
            None => ItemKind::Struct(Shape::Unit),
            _ => return Err(format!("unsupported struct syntax for `{name}`")),
        }
    } else {
        let Some(TokenTree::Group(g)) = tokens.get(i) else {
            return Err(format!("expected a body for enum `{name}`"));
        };
        if g.delimiter() != Delimiter::Brace {
            return Err(format!("expected `{{ ... }}` for enum `{name}`"));
        }
        i += 1;
        let variants = parse_variants(g)?;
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
    Ok((name, item))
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
    // Like construct_expr but for enum variants rooted at `Self::V`.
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

fn generate_struct(name: &str, shape: &Shape) -> String {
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
        "impl {ARB} for {name} {{\n    #[allow(unused_variables)]\n    fn arbitrary_at_depth(rng: &mut {RNG}, depth: usize) -> Self {{\n        {}\n    }}\n    fn shrink_candidates(&self) -> ::std::vec::Vec<Self> {{\n        {}\n    }}\n}}\n",
        arbitrary_expr("Self", shape),
        shrink_body
    )
}

fn enum_variant_arm(variant: &Variant) -> String {
    let prefix = format!("Self::{}", variant.name);
    match &variant.shape {
        Shape::Unit => format!("{prefix} => ::std::vec::Vec::new(),\n"),
        Shape::Tuple(fields) if fields.is_empty() => {
            format!("{prefix}() => ::std::vec::Vec::new(),\n")
        }
        Shape::Named(fields) if fields.is_empty() => {
            format!("{prefix} {{}} => ::std::vec::Vec::new(),\n")
        }
        Shape::Tuple(fields) | Shape::Named(fields) => {
            let pattern = pattern_expr(&prefix, &variant.shape);
            let mut body =
                String::from("let mut out: ::std::vec::Vec<Self> = ::std::vec::Vec::new();\n");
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

fn generate_enum(name: &str, variants: &[Variant]) -> String {
    let mut arbitrary = String::from("match rng.below(");
    arbitrary.push_str(&format!("{}u64) {{\n", variants.len()));
    for (idx, variant) in variants.iter().enumerate() {
        let prefix = format!("Self::{}", variant.name);
        arbitrary.push_str(&format!(
            "    {idx} => {},\n",
            arbitrary_expr(&prefix, &variant.shape)
        ));
    }
    arbitrary.push_str("    _ => ::core::unreachable!(),\n}");
    let mut shrink = String::from("match self {\n");
    for variant in variants {
        shrink.push_str("    ");
        shrink.push_str(&enum_variant_arm(variant));
    }
    shrink.push('}');
    format!(
        "impl {ARB} for {name} {{\n    #[allow(unused_variables)]\n    fn arbitrary_at_depth(rng: &mut {RNG}, depth: usize) -> Self {{\n        {arbitrary}\n    }}\n    fn shrink_candidates(&self) -> ::std::vec::Vec<Self> {{\n        {shrink}\n    }}\n}}\n"
    )
}

pub fn expand_derive(item: TokenStream) -> Result<String, String> {
    let tokens: Vec<TokenTree> = item.into_iter().collect();
    let (name, kind) = parse_item(&tokens)?;
    Ok(match kind {
        ItemKind::Struct(shape) => generate_struct(&name, &shape),
        ItemKind::Enum(variants) => generate_enum(&name, &variants),
    })
}
