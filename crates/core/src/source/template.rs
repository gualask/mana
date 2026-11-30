//! Templates: text with references to the values a step reads.

/// A text with references to values, `{step.field.0}` style: a reference
/// starts at a `{` followed by a letter or `_`, and may hold another, as in
/// `{pool.{order.0}}`; a field whose name has other characters is quoted,
/// `{config."common:web:client"}`; `|component` percent-encodes the value
/// as one component of a URL. Any other brace is text.
#[derive(Clone, Debug, PartialEq)]
pub struct Template {
    pub parts: Vec<Part>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Part {
    Text(String),
    Reference(Reference),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Reference {
    pub path: Vec<Segment>,
    /// Percent-encoded as one component.
    pub component: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Segment {
    Name(String),
    /// A segment whose name is another reference's value.
    Reference(Reference),
}

impl Template {
    pub fn parse(text: &str) -> Result<Self, String> {
        let mut parts = Vec::new();
        let mut rest = text;
        while let Some(open) = rest.find('{') {
            if !rest[open + 1..].starts_with(|c: char| c.is_ascii_alphabetic() || c == '_') {
                push_text(&mut parts, &rest[..=open]);
                rest = &rest[open + 1..];
                continue;
            }
            push_text(&mut parts, &rest[..open]);
            let (reference, after) = Reference::parse(&rest[open + 1..])?;
            parts.push(Part::Reference(reference));
            rest = after;
        }
        push_text(&mut parts, rest);
        Ok(Self { parts })
    }

    /// The reference this template is made of, alone: its value keeps its
    /// kind (bytes, a list…) instead of becoming text.
    pub fn whole(&self) -> Option<&Reference> {
        match self.parts.as_slice() {
            [Part::Reference(reference)] if !reference.component => Some(reference),
            _ => None,
        }
    }

    pub fn references(&self) -> impl Iterator<Item = &Reference> {
        self.parts.iter().filter_map(|part| match part {
            Part::Reference(reference) => Some(reference),
            Part::Text(_) => None,
        })
    }
}

fn push_text(parts: &mut Vec<Part>, text: &str) {
    if text.is_empty() {
        return;
    }
    match parts.last_mut() {
        Some(Part::Text(last)) => last.push_str(text),
        _ => parts.push(Part::Text(text.to_string())),
    }
}

impl Reference {
    /// The reference that starts `text`, just after its `{`, and the text
    /// after its `}`.
    fn parse(text: &str) -> Result<(Self, &str), String> {
        let mut path = Vec::new();
        let mut rest = text;
        loop {
            let (segment, after) = Self::segment(rest, text)?;
            path.push(segment);
            rest = after;
            match rest.chars().next() {
                Some('.') => rest = &rest[1..],
                Some('|') => return Ok((Self { path, component: true }, component(&rest[1..])?)),
                Some('}') => return Ok((Self { path, component: false }, &rest[1..])),
                _ => return Err(format!("reference without its `}}` near `{}`", preview(text))),
            }
        }
    }

    /// The segment of the path that starts `rest`, in the reference that
    /// starts `text`: another reference, a quoted name or a name; and the
    /// text after it.
    fn segment<'t>(rest: &'t str, text: &str) -> Result<(Segment, &'t str), String> {
        if let Some(inner) = rest.strip_prefix('{') {
            let (reference, after) = Self::parse(inner)?;
            return Ok((Segment::Reference(reference), after));
        }
        if let Some(quoted) = rest.strip_prefix('"') {
            let end = quoted.find('"').ok_or_else(|| format!("quoted name without its closing `\"` near `{}`", preview(text)))?;
            return Ok((Segment::Name(quoted[..end].to_string()), &quoted[end + 1..]));
        }
        let end = rest.find(|c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == '-')).unwrap_or(rest.len());
        if end == 0 {
            return Err(format!("reference with an empty name near `{}`", preview(text)));
        }
        Ok((Segment::Name(rest[..end].to_string()), &rest[end..]))
    }
}

impl std::fmt::Display for Reference {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str("{")?;
        for (n, segment) in self.path.iter().enumerate() {
            if n > 0 {
                f.write_str(".")?;
            }
            match segment {
                Segment::Name(name) if is_name(name) => f.write_str(name)?,
                Segment::Name(name) => write!(f, "\"{name}\"")?,
                Segment::Reference(reference) => write!(f, "{reference}")?,
            }
        }
        f.write_str(if self.component { "|component}" } else { "}" })
    }
}

/// The filter after a reference's `|`, which can only be `component`; the
/// text after the reference's `}`.
fn component(rest: &str) -> Result<&str, String> {
    let filter = rest.split('}').next().unwrap_or("");
    if filter != "component" {
        return Err(format!("unknown filter `{filter}`: only `component`"));
    }
    rest[filter.len()..].strip_prefix('}').ok_or_else(|| "reference without its `}`".to_string())
}

fn preview(text: &str) -> String {
    text.chars().take(24).collect()
}

/// Whether `text` can name a step, a source or a field of a reference.
pub(super) fn is_name(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}
