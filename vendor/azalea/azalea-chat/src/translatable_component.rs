use std::{
    fmt::{self, Display, Write as _},
    mem,
};

use serde::{Deserialize, Serialize};
#[cfg(feature = "simdnbt")]
use simdnbt::{
    ToNbtTag,
    owned::{NbtList, NbtTag},
};

use crate::{
    FormattedText,
    base_component::BaseComponent,
    text_component::{LEGACY_FORMATTING_CODE_SYMBOL, TextComponent},
};

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(untagged)]
pub enum PrimitiveOrComponent {
    Boolean(bool),
    #[serde(skip_deserializing)]
    Byte(i8),
    Short(i16),
    Integer(i32),
    Long(i64),
    Float(f32),
    Double(f64),
    String(String),
    FormattedText(FormattedText),
}

#[cfg(feature = "simdnbt")]
impl simdnbt::ToNbtTag for PrimitiveOrComponent {
    fn to_nbt_tag(self) -> simdnbt::owned::NbtTag {
        match self {
            PrimitiveOrComponent::Boolean(value) => value.to_nbt_tag(),
            PrimitiveOrComponent::Byte(value) => value.to_nbt_tag(),
            PrimitiveOrComponent::Short(value) => value.to_nbt_tag(),
            PrimitiveOrComponent::Integer(value) => value.to_nbt_tag(),
            PrimitiveOrComponent::Long(value) => value.to_nbt_tag(),
            PrimitiveOrComponent::Float(value) => value.to_nbt_tag(),
            PrimitiveOrComponent::Double(value) => value.to_nbt_tag(),
            PrimitiveOrComponent::String(value) => value.to_nbt_tag(),
            PrimitiveOrComponent::FormattedText(value) => value.to_nbt_tag(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct TranslatableComponent {
    #[serde(flatten)]
    pub base: BaseComponent,
    #[serde(rename = "translate")]
    pub key: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fallback: Option<String>,
    #[serde(rename = "with", skip_serializing_if = "Vec::is_empty")]
    pub args: Vec<PrimitiveOrComponent>,
}

#[cfg(feature = "simdnbt")]
fn serialize_args_as_nbt(args: Vec<PrimitiveOrComponent>) -> NbtList {
    let tags = args
        .into_iter()
        .map(|arg| arg.to_nbt_tag())
        .collect::<Vec<NbtTag>>();
    NbtList::from(tags)
}

#[cfg(feature = "simdnbt")]
impl simdnbt::Serialize for TranslatableComponent {
    fn to_compound(self) -> simdnbt::owned::NbtCompound {
        let mut compound = simdnbt::owned::NbtCompound::new();
        compound.insert("translate", self.key);
        if let Some(fallback) = self.fallback {
            compound.insert("fallback", fallback);
        }
        if !self.args.is_empty() {
            compound.insert("with", serialize_args_as_nbt(self.args));
        }
        compound.extend(self.base.to_compound());
        compound
    }
}

impl TranslatableComponent {
    pub fn new(key: String, args: Vec<PrimitiveOrComponent>) -> Self {
        Self {
            base: BaseComponent::new(),
            key,
            fallback: None,
            args,
        }
    }

    pub fn with_fallback(
        key: String,
        fallback: Option<String>,
        args: Vec<PrimitiveOrComponent>,
    ) -> Self {
        Self {
            base: BaseComponent::new(),
            key,
            fallback,
            args,
        }
    }

    pub fn read(&self) -> Result<TextComponent, fmt::Error> {
        let translated = azalea_language::get(&self.key);
        let template = translated.as_deref().unwrap_or_else(|| {
            if let Some(fallback) = &self.fallback {
                fallback.as_str()
            } else {
                &self.key
            }
        });
        let raw = || Ok(TextComponent::new(template));

        let mut next_index = 0;
        let mut literal = String::new();
        let mut siblings: Vec<FormattedText> = Vec::new();

        let mut rest = template;
        while let Some(at) = rest.find('%') {
            literal.push_str(&rest[..at]);
            let spec = &rest[at + 1..];
            if let Some(after) = spec.strip_prefix('%') {
                literal.push('%');
                rest = after;
                continue;
            }
            let digits = spec.bytes().take_while(u8::is_ascii_digit).count();
            let (index, after) = if digits == 0 {
                let Some(after) = spec.strip_prefix('s') else {
                    return raw();
                };
                next_index += 1;
                (Some(next_index - 1), after)
            } else {
                let Some(after) = spec[digits..].strip_prefix("$s") else {
                    return raw();
                };
                let position = spec[..digits].parse::<usize>().ok();
                (position.and_then(|n| n.checked_sub(1)), after)
            };
            let Some(arg) = index.and_then(|index| self.args.get(index)) else {
                return raw();
            };
            rest = after;
            let own_part = digits == 0
                || match arg {
                    PrimitiveOrComponent::FormattedText(_) => true,
                    PrimitiveOrComponent::String(s) => s.contains(LEGACY_FORMATTING_CODE_SYMBOL),
                    _ => false,
                };
            if own_part {
                siblings.push(TextComponent::new(mem::take(&mut literal)).into());
                siblings.push(arg.clone().into());
            } else {
                write!(literal, "{arg}")?;
            }
        }
        literal.push_str(rest);

        if siblings.is_empty() {
            return Ok(TextComponent::new(literal));
        }

        siblings.push(TextComponent::new(literal).into());

        Ok(TextComponent {
            base: BaseComponent {
                siblings,
                style: Default::default(),
            },
            text: String::new(),
        })
    }
}

impl Display for TranslatableComponent {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for component in FormattedText::Translatable(self.clone()).into_iter() {
            let component_text = match &component {
                FormattedText::Text(c) => c.text.to_string(),
                FormattedText::Translatable(c) => match c.read() {
                    Ok(c) => c.to_string(),
                    Err(_) => c.key.to_string(),
                },
            };

            f.write_str(&component_text)?;
        }

        Ok(())
    }
}

impl Display for PrimitiveOrComponent {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> Result<(), fmt::Error> {
        match self {
            PrimitiveOrComponent::Boolean(value) => write!(f, "{value}"),
            PrimitiveOrComponent::Byte(value) => write!(f, "{value}"),
            PrimitiveOrComponent::Short(value) => write!(f, "{value}"),
            PrimitiveOrComponent::Integer(value) => write!(f, "{value}"),
            PrimitiveOrComponent::Long(value) => write!(f, "{value}"),
            PrimitiveOrComponent::Float(value) => java_decimal(f, *value),
            PrimitiveOrComponent::Double(value) => java_decimal(f, *value),
            PrimitiveOrComponent::String(value) => write!(f, "{value}"),
            PrimitiveOrComponent::FormattedText(value) => write!(f, "{value}"),
        }
    }
}

fn java_decimal<T>(f: &mut fmt::Formatter<'_>, value: T) -> fmt::Result
where
    T: Copy + Into<f64> + fmt::Debug + fmt::UpperExp,
{
    let number: f64 = value.into();
    if number.is_nan() {
        return f.write_str("NaN");
    }
    if number.is_infinite() {
        return f.write_str(if number > 0.0 { "Infinity" } else { "-Infinity" });
    }
    let size = number.abs();
    if size == 0.0 || (1e-3..1e7).contains(&size) {
        return write!(f, "{value:?}");
    }
    let text = format!("{value:E}");
    let (mantissa, exponent) = text.split_once('E').unwrap_or((text.as_str(), "0"));
    let point = if mantissa.contains('.') { "" } else { ".0" };
    write!(f, "{mantissa}{point}E{exponent}")
}

impl From<PrimitiveOrComponent> for TextComponent {
    fn from(soc: PrimitiveOrComponent) -> Self {
        match soc {
            PrimitiveOrComponent::String(value) => TextComponent::new(value),
            other => TextComponent::new(other.to_string()),
        }
    }
}
impl From<PrimitiveOrComponent> for FormattedText {
    fn from(soc: PrimitiveOrComponent) -> Self {
        match soc {
            PrimitiveOrComponent::FormattedText(value) => value,
            other => FormattedText::Text(other.into()),
        }
    }
}
impl From<&str> for TranslatableComponent {
    fn from(s: &str) -> Self {
        TranslatableComponent::new(s.to_owned(), vec![])
    }
}
impl From<TranslatableComponent> for FormattedText {
    fn from(c: TranslatableComponent) -> Self {
        FormattedText::Translatable(c)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_lookup(key: &str) -> Option<String> {
        let template = match key {
            "translation.test.complex" => {
                "Prefix, %s%2$s again %s and %1$s lastly %s and also %1$s again!"
            }
            "translation.test.escape" => "%%s %%%s %%%%s %%%%%s",
            "translation.test.invalid" => "hi %",
            "translation.test.invalid2" => "hi %  s",
            "translation.test.none" => "Hello, world!",
            "death.attack.player" => "%1$s was slain by %2$s",
            _ => return None,
        };
        Some(template.to_owned())
    }

    fn install_lookup() {
        azalea_language::set_lookup(test_lookup);
    }

    #[test]
    fn test_none() {
        install_lookup();
        let c = TranslatableComponent::new("translation.test.none".to_owned(), vec![]);
        assert_eq!(c.read().unwrap().to_string(), "Hello, world!".to_owned());
    }
    #[test]
    fn test_complex() {
        install_lookup();
        let c = TranslatableComponent::new(
            "translation.test.complex".to_owned(),
            vec![
                PrimitiveOrComponent::String("a".to_owned()),
                PrimitiveOrComponent::String("b".to_owned()),
                PrimitiveOrComponent::String("c".to_owned()),
                PrimitiveOrComponent::String("d".to_owned()),
            ],
        );
        assert_eq!(
            c.read().unwrap().to_string(),
            "Prefix, ab again b and a lastly c and also a again!".to_owned()
        );
    }
    #[test]
    fn test_escape() {
        install_lookup();
        let c = TranslatableComponent::new(
            "translation.test.escape".to_owned(),
            vec![
                PrimitiveOrComponent::String("a".to_owned()),
                PrimitiveOrComponent::String("b".to_owned()),
                PrimitiveOrComponent::String("c".to_owned()),
                PrimitiveOrComponent::String("d".to_owned()),
            ],
        );
        assert_eq!(c.read().unwrap().to_string(), "%s %a %%s %%b".to_owned());
    }
    #[test]
    fn test_invalid() {
        install_lookup();
        let c = TranslatableComponent::new(
            "translation.test.invalid".to_owned(),
            vec![
                PrimitiveOrComponent::String("a".to_owned()),
                PrimitiveOrComponent::String("b".to_owned()),
                PrimitiveOrComponent::String("c".to_owned()),
                PrimitiveOrComponent::String("d".to_owned()),
            ],
        );
        assert_eq!(c.read().unwrap().to_string(), "hi %".to_owned());
    }
    #[test]
    fn test_invalid2() {
        install_lookup();
        let c = TranslatableComponent::new(
            "translation.test.invalid2".to_owned(),
            vec![
                PrimitiveOrComponent::String("a".to_owned()),
                PrimitiveOrComponent::String("b".to_owned()),
                PrimitiveOrComponent::String("c".to_owned()),
                PrimitiveOrComponent::String("d".to_owned()),
            ],
        );
        assert_eq!(c.read().unwrap().to_string(), "hi %  s".to_owned());
    }

    #[test]
    fn indexed_arguments_keep_their_components() {
        install_lookup();
        let name = |text: &str, color: &str| {
            let color = crate::style::TextColor::parse(color);
            FormattedText::Text(
                TextComponent::new(text).with_style(crate::style::Style::new().color(color)),
            )
        };
        let c = TranslatableComponent::new(
            "death.attack.player".to_owned(),
            vec![
                PrimitiveOrComponent::FormattedText(name("Alex", "red")),
                PrimitiveOrComponent::FormattedText(name("Steve", "blue")),
            ],
        );
        let read = c.read().unwrap();
        assert_eq!(read.base.siblings[1], name("Alex", "red"));
        assert_eq!(read.base.siblings[3], name("Steve", "blue"));
        assert_eq!(read.to_string(), "Alex was slain by Steve");
    }
    #[test]
    fn a_missing_argument_leaves_the_template() {
        install_lookup();
        let c = TranslatableComponent::new(
            "death.attack.player".to_owned(),
            vec![PrimitiveOrComponent::String("Alex".to_owned())],
        );
        assert_eq!(c.read().unwrap().to_string(), "%1$s was slain by %2$s");
    }
    #[test]
    fn decimals_print_as_java_prints_them() {
        let text = |v: f64| PrimitiveOrComponent::Double(v).to_string();
        assert_eq!(PrimitiveOrComponent::Float(5.0).to_string(), "5.0");
        assert_eq!(PrimitiveOrComponent::Float(0.1).to_string(), "0.1");
        assert_eq!(text(1e7), "1.0E7");
        assert_eq!(text(1.5e-4), "1.5E-4");
    }

    #[test]
    fn test_undefined() {
        install_lookup();
        let c = TranslatableComponent::new(
            "translation.test.undefined".to_owned(),
            vec![PrimitiveOrComponent::String("a".to_owned())],
        );
        assert_eq!(
            c.read().unwrap().to_string(),
            "translation.test.undefined".to_owned()
        );
    }

    #[test]
    fn test_undefined_with_fallback() {
        install_lookup();
        let c = TranslatableComponent::with_fallback(
            "translation.test.undefined".to_owned(),
            Some("translation fallback: %s".to_owned()),
            vec![PrimitiveOrComponent::String("a".to_owned())],
        );
        assert_eq!(
            c.read().unwrap().to_string(),
            "translation fallback: a".to_owned()
        );
    }
}
