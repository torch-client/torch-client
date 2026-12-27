#[cfg(all(feature = "azalea-buf", feature = "simdnbt"))]
use std::io::{self, Cursor, Write};
use std::{
    fmt::{self, Display},
    sync::LazyLock,
};

#[cfg(all(feature = "azalea-buf", feature = "simdnbt"))]
use azalea_buf::{AzBuf, BufReadError};
use serde::{Deserialize, Deserializer, Serialize, de};

use crate::{
    base_component::BaseComponent,
    style::{ChatFormatting, Style},
    text_component::TextComponent,
    translatable_component::{PrimitiveOrComponent, TranslatableComponent},
};

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(untagged)]
pub enum FormattedText {
    Text(TextComponent),
    Translatable(TranslatableComponent),
}

pub static DEFAULT_STYLE: LazyLock<Style> = LazyLock::new(|| Style {
    color: Some(ChatFormatting::White.try_into().unwrap()),
    ..Style::default()
});

impl FormattedText {
    pub fn get_base_mut(&mut self) -> &mut BaseComponent {
        match self {
            Self::Text(c) => &mut c.base,
            Self::Translatable(c) => &mut c.base,
        }
    }

    pub fn get_base(&self) -> &BaseComponent {
        match self {
            Self::Text(c) => &c.base,
            Self::Translatable(c) => &c.base,
        }
    }

    fn append(&mut self, sibling: FormattedText) {
        self.get_base_mut().siblings.push(sibling);
    }

    fn parse_separator(
        json: &serde_json::Value,
    ) -> Result<Option<FormattedText>, serde_json::Error> {
        if let Some(separator) = json.get("separator") {
            return Ok(Some(FormattedText::deserialize(separator)?));
        }
        Ok(None)
    }

    pub fn to_custom_format<F, S, C>(
        &self,
        mut style_formatter: F,
        mut text_formatter: S,
        mut cleanup_formatter: C,
        default_style: &Style,
    ) -> String
    where
        F: FnMut(&Style, &Style) -> (String, String),
        S: FnMut(&str) -> String,
        C: FnMut(&Style) -> String,
    {
        let mut output = String::new();

        let mut running_style = Style::default();
        self.to_custom_format_recursive(
            &mut output,
            &mut style_formatter,
            &mut text_formatter,
            &default_style.clone(),
            &mut running_style,
        );
        output.push_str(&cleanup_formatter(&running_style));

        output
    }

    fn to_custom_format_recursive<F, S>(
        &self,
        output: &mut String,
        style_formatter: &mut F,
        text_formatter: &mut S,
        parent_style: &Style,
        running_style: &mut Style,
    ) where
        F: FnMut(&Style, &Style) -> (String, String),
        S: FnMut(&str) -> String,
    {
        let component_style = &self.get_base().style;
        let new_style = parent_style.merged_with(component_style);

        let mut append_text = |text: &str| {
            if !text.is_empty() {
                let (formatted_style_prefix, formatted_style_suffix) =
                    style_formatter(running_style, &new_style);
                let formatted_text = text_formatter(text);

                output.push_str(&formatted_style_prefix);
                output.push_str(&formatted_text);
                output.push_str(&formatted_style_suffix);

                *running_style = new_style.clone();
            }
        };

        match &self {
            Self::Text(c) => {
                append_text(&c.text);
            }
            Self::Translatable(c) => match c.read() {
                Ok(c) => {
                    FormattedText::Text(c).to_custom_format_recursive(
                        output,
                        style_formatter,
                        text_formatter,
                        &new_style,
                        running_style,
                    );
                }
                Err(_) => {
                    append_text(&c.key);
                }
            },
        };

        for sibling in &self.get_base().siblings {
            sibling.to_custom_format_recursive(
                output,
                style_formatter,
                text_formatter,
                &new_style,
                running_style,
            );
        }
    }

    pub fn to_ansi_with_custom_style(&self, default_style: &Style) -> String {
        self.to_custom_format(
            |running, new| (running.compare_ansi(new), "".to_owned()),
            |text| text.to_owned(),
            |style| if !style.is_empty() { "\u{1b}[m" } else { "" }.to_owned(),
            default_style,
        )
    }

    pub fn to_ansi(&self) -> String {
        self.to_ansi_with_custom_style(&DEFAULT_STYLE)
    }

    pub fn to_html(&self) -> String {
        self.to_custom_format(
            |running, new| {
                (
                    format!(
                        "<span style=\"{}\">",
                        running.merged_with(new).get_html_style()
                    ),
                    "</span>".to_owned(),
                )
            },
            |text| {
                text.replace("&", "&amp;")
                    .replace("<", "&lt;")
                    .replace(">", "&gt;")
                    .replace("\n", "<br>")
            },
            |_| "".to_owned(),
            &DEFAULT_STYLE,
        )
    }
}

impl IntoIterator for FormattedText {
    type Item = FormattedText;
    type IntoIter = std::vec::IntoIter<Self::Item>;

    fn into_iter(self) -> Self::IntoIter {
        let base = self.get_base();
        let siblings = base.siblings.clone();
        let mut v: Vec<FormattedText> = Vec::with_capacity(siblings.len() + 1);
        v.push(self);
        for sibling in siblings {
            v.extend(sibling);
        }

        v.into_iter()
    }
}

impl<'de> Deserialize<'de> for FormattedText {
    fn deserialize<D>(de: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let json: serde_json::Value = serde::Deserialize::deserialize(de)?;

        let mut component: FormattedText;

        if !json.is_array() && !json.is_object() {
            return Ok(FormattedText::Text(TextComponent::new(
                json.as_str().unwrap_or("").to_owned(),
            )));
        }
        else if json.is_object() {
            if let Some(text) = json.get("text") {
                let text = text.as_str().unwrap_or("").to_owned();
                component = FormattedText::Text(TextComponent::new(text));
            } else if let Some(translate) = json.get("translate") {
                let translate = translate
                    .as_str()
                    .ok_or_else(|| de::Error::custom("\"translate\" must be a string"))?
                    .into();
                let fallback = if let Some(fallback) = json.get("fallback") {
                    Some(
                        fallback
                            .as_str()
                            .ok_or_else(|| de::Error::custom("\"fallback\" must be a string"))?
                            .to_owned(),
                    )
                } else {
                    None
                };
                if let Some(with) = json.get("with") {
                    let with_array = with
                        .as_array()
                        .ok_or_else(|| de::Error::custom("\"with\" must be an array"))?
                        .iter()
                        .map(|item| {
                            PrimitiveOrComponent::deserialize(item).map_err(de::Error::custom)
                        })
                        .collect::<Result<Vec<PrimitiveOrComponent>, _>>()?;

                    component = FormattedText::Translatable(TranslatableComponent::with_fallback(
                        translate, fallback, with_array,
                    ));
                } else {
                    component = FormattedText::Translatable(TranslatableComponent::with_fallback(
                        translate,
                        fallback,
                        Vec::new(),
                    ));
                }
            } else if let Some(score) = json.get("score") {
                if score.get("name").is_none() || score.get("objective").is_none() {
                    return Err(de::Error::missing_field(
                        "A score component needs at least a name and an objective",
                    ));
                }
                return Err(de::Error::custom(
                    "score text components aren't yet supported",
                ));
            } else if json.get("selector").is_some() {
                return Err(de::Error::custom(
                    "selector text components aren't yet supported",
                ));
            } else if json.get("keybind").is_some() {
                return Err(de::Error::custom(
                    "keybind text components aren't yet supported",
                ));
            } else if json.get("object").is_some() {
                return Err(de::Error::custom(
                    "object text components aren't yet supported",
                ));
            } else {
                let Some(_nbt) = json.get("nbt") else {
                    return Err(de::Error::custom(
                        format!("Don't know how to turn {json} into a FormattedText").as_str(),
                    ));
                };
                let _separator =
                    FormattedText::parse_separator(&json).map_err(de::Error::custom)?;

                let _interpret = match json.get("interpret") {
                    Some(v) => v.as_bool().ok_or(Some(false)).unwrap(),
                    None => false,
                };
                if let Some(_block) = json.get("block") {}
                return Err(de::Error::custom(
                    "nbt text components aren't yet supported",
                ));
            }
            if let Some(extra) = json.get("extra") {
                let Some(extra) = extra.as_array() else {
                    return Err(de::Error::custom("Extra isn't an array"));
                };
                if extra.is_empty() {
                    return Err(de::Error::custom("Unexpected empty array of components"));
                }
                for extra_component in extra {
                    let sibling =
                        FormattedText::deserialize(extra_component).map_err(de::Error::custom)?;
                    component.append(sibling);
                }
            }

            let style = Style::deserialize(&json);
            *component.get_base_mut().style = style;

            return Ok(component);
        }
        else if !json.is_array() {
            return Err(de::Error::custom(
                format!("Don't know how to turn {json} into a FormattedText").as_str(),
            ));
        }
        let json_array = json.as_array().unwrap();
        if json_array.is_empty() {
            return Ok(FormattedText::default());
        }
        let mut component =
            FormattedText::deserialize(&json_array[0]).map_err(de::Error::custom)?;
        for i in 1..json_array.len() {
            component.append(
                FormattedText::deserialize(json_array.get(i).unwrap())
                    .map_err(de::Error::custom)?,
            );
        }
        Ok(component)
    }
}

#[cfg(feature = "simdnbt")]
impl simdnbt::Serialize for FormattedText {
    fn to_compound(self) -> simdnbt::owned::NbtCompound {
        match self {
            FormattedText::Text(c) => c.to_compound(),
            FormattedText::Translatable(c) => c.to_compound(),
        }
    }
}

#[cfg(feature = "simdnbt")]
impl simdnbt::FromNbtTag for FormattedText {
    fn from_nbt_tag(tag: simdnbt::borrow::NbtTag) -> Option<Self> {
        if let Some(string) = tag.string() {
            Some(FormattedText::from_nbt_string(string))
        }
        else if let Some(compound) = tag.compound() {
            FormattedText::from_nbt_compound(compound)
        }
        else if let Some(list) = tag.list() {
            FormattedText::from_nbt_list(list)
        } else {
            Some(FormattedText::Text(TextComponent::new("".to_owned())))
        }
    }
}

#[cfg(feature = "simdnbt")]
impl FormattedText {
    fn from_nbt_string(s: &simdnbt::Mutf8Str) -> Self {
        FormattedText::from(s)
    }
    fn from_nbt_list(list: simdnbt::borrow::NbtList) -> Option<FormattedText> {
        use tracing::debug;

        let mut component;
        if let Some(compounds) = list.compounds() {
            component = FormattedText::from_nbt_compound(compounds.first()?)?;
            for compound in compounds.into_iter().skip(1) {
                component.append(FormattedText::from_nbt_compound(compound)?);
            }
        } else if let Some(strings) = list.strings() {
            component = FormattedText::from(*(strings.first()?));
            for &string in strings.iter().skip(1) {
                component.append(FormattedText::from(string));
            }
        } else if let Some(lists) = list.lists() {
            let mut lists = lists.into_iter();
            component = FormattedText::from_nbt_list(lists.next()?)?;
            for list in lists {
                component.append(FormattedText::from_nbt_list(list)?);
            }
        } else {
            debug!("couldn't parse {list:?} as FormattedText");
            return None;
        }
        Some(component)
    }

    pub fn from_nbt_compound(compound: simdnbt::borrow::NbtCompound) -> Option<Self> {
        use simdnbt::{Deserialize, FromNbtTag};
        use tracing::{trace, warn};

        let mut component: FormattedText;

        if let Some(text) = compound.get("text") {
            let text = text.string().unwrap_or_default().to_string();
            component = FormattedText::Text(TextComponent::new(text));
        } else if let Some(translate) = compound.get("translate") {
            let translate = translate.string()?.into();
            let fallback = compound.string("fallback").map(|s| s.to_string());
            if let Some(with) = compound.get("with") {
                let mut with_array = Vec::new();
                let with_list = with.list();
                if let Some(with) = with.int_array() {
                    with_array.extend(with.into_iter().map(PrimitiveOrComponent::Integer));
                } else if let Some(with) = with.long_array() {
                    with_array.extend(with.into_iter().map(PrimitiveOrComponent::Long));
                } else if let Some(with) = with.byte_array() {
                    with_array.extend(with.iter().map(|&b| PrimitiveOrComponent::Byte(b as i8)));
                } else if with_list.as_ref()?.empty() {
                } else if let Some(with) = with_list.as_ref()?.strings() {
                    for item in with {
                        with_array.push(PrimitiveOrComponent::String(item.to_string()));
                    }
                } else if let Some(with) = with_list.as_ref()?.ints() {
                    for item in with {
                        with_array.push(PrimitiveOrComponent::Integer(item));
                    }
                } else if let Some(with) = with_list.as_ref()?.longs() {
                    for item in with {
                        with_array.push(PrimitiveOrComponent::Long(item));
                    }
                } else if let Some(with) = with_list.as_ref()?.compounds() {
                    for item in with {
                        if let Some(primitive) = item.get("") {
                            if let Some(b) = primitive.byte() {
                                with_array.push(PrimitiveOrComponent::Byte(b));
                            } else if let Some(s) = primitive.short() {
                                with_array.push(PrimitiveOrComponent::Short(s));
                            } else if let Some(i) = primitive.int() {
                                with_array.push(PrimitiveOrComponent::Integer(i));
                            } else if let Some(l) = primitive.long() {
                                with_array.push(PrimitiveOrComponent::Long(l));
                            } else if let Some(f) = primitive.float() {
                                with_array.push(PrimitiveOrComponent::Float(f));
                            } else if let Some(d) = primitive.double() {
                                with_array.push(PrimitiveOrComponent::Double(d));
                            } else if let Some(s) = primitive.string() {
                                with_array.push(PrimitiveOrComponent::String(s.to_string()));
                            } else if let Some(c) = primitive
                                .list()
                                .and_then(|list| FormattedText::from_nbt_list(list))
                            {
                                with_array.push(PrimitiveOrComponent::FormattedText(c));
                            } else {
                                warn!(
                                    "couldn't parse {item:?} as FormattedText because it has a disallowed primitive"
                                );
                                with_array.push(PrimitiveOrComponent::String("?".to_owned()));
                            }
                        } else if let Some(c) = FormattedText::from_nbt_compound(item) {
                            with_array.push(match c {
                                FormattedText::Text(text)
                                    if text.base.siblings.is_empty()
                                        && *text.base.style == Style::default() =>
                                {
                                    PrimitiveOrComponent::String(text.text)
                                }
                                c => PrimitiveOrComponent::FormattedText(c),
                            });
                        } else {
                            warn!("couldn't parse {item:?} as FormattedText");
                            with_array.push(PrimitiveOrComponent::String("?".to_owned()));
                        }
                    }
                } else if let Some(with) = with_list.as_ref()?.floats() {
                    with_array.extend(with.into_iter().map(PrimitiveOrComponent::Float));
                } else if let Some(with) = with_list.as_ref()?.doubles() {
                    with_array.extend(with.into_iter().map(PrimitiveOrComponent::Double));
                } else if let Some(with) = with_list.as_ref()?.shorts() {
                    with_array.extend(with.into_iter().map(PrimitiveOrComponent::Short));
                } else if let Some(with) = with_list.as_ref()?.bytes() {
                    with_array.extend(with.iter().copied().map(PrimitiveOrComponent::Byte));
                } else if let Some(with) = with_list.as_ref()?.lists() {
                    for item in with {
                        with_array.push(PrimitiveOrComponent::FormattedText(
                            FormattedText::from_nbt_list(item)?,
                        ));
                    }
                } else {
                    warn!(
                        "couldn't parse {with:?} as FormattedText because its arguments are not text"
                    );
                    return None;
                }
                component = FormattedText::Translatable(TranslatableComponent::with_fallback(
                    translate, fallback, with_array,
                ));
            } else {
                component = FormattedText::Translatable(TranslatableComponent::with_fallback(
                    translate,
                    fallback,
                    Vec::new(),
                ));
            }
        } else if let Some(tag) = compound.get("") {
            return FormattedText::from_nbt_tag(tag);
        } else if let Some(id) = compound.get("keybind").and_then(|t| t.string()) {
            let id = id.to_string();
            component = match azalea_language::keybind(&id) {
                Some(name) => FormattedText::Text(TextComponent::new(name)),
                None => FormattedText::Translatable(TranslatableComponent::new(id, Vec::new())),
            };
        } else {
            let named = |key: &str| {
                compound
                    .get(key)
                    .and_then(|t| t.string())
                    .map(|s| s.to_string())
            };
            let text = named("selector").unwrap_or_default();
            trace!("unresolved text component kind, drawn as {text:?}");
            component = FormattedText::Text(TextComponent::new(text));
        }
        if let Some(extra) = compound.get("extra") {
            if let Some(items) = extra.list() {
                if let Some(items) = items.compounds() {
                    for item in items {
                        component.append(FormattedText::from_nbt_compound(item)?);
                    }
                } else if let Some(items) = items.strings() {
                    for item in items {
                        component.append(FormattedText::from_nbt_string(item));
                    }
                } else if let Some(items) = items.lists() {
                    for item in items {
                        component.append(FormattedText::from_nbt_list(item)?);
                    }
                } else {
                    warn!(
                        "couldn't parse {items:?} as FormattedText because it's not a list of compounds or strings"
                    );
                }
            } else {
                component.append(FormattedText::from_nbt_tag(extra)?);
            }
        }

        let base_style = Style::from_compound(compound).ok()?;
        let new_style = &mut component.get_base_mut().style;
        **new_style = new_style.merged_with(&base_style);

        Some(component)
    }
}

#[cfg(feature = "simdnbt")]
impl From<&simdnbt::Mutf8Str> for FormattedText {
    fn from(s: &simdnbt::Mutf8Str) -> Self {
        FormattedText::Text(TextComponent::new(s.to_string()))
    }
}

#[cfg(all(feature = "azalea-buf", feature = "simdnbt"))]
impl AzBuf for FormattedText {
    fn azalea_read(buf: &mut Cursor<&[u8]>) -> Result<Self, BufReadError> {
        use simdnbt::FromNbtTag;
        use tracing::trace;

        let nbt = simdnbt::borrow::read_optional_tag(buf)?;
        trace!(
            "Reading NBT for FormattedText: {:?}",
            nbt.as_ref().map(|n| n.as_tag().to_owned())
        );
        match nbt {
            Some(nbt) => Ok(FormattedText::from_nbt_tag(nbt.as_tag()).unwrap_or_else(|| {
                tracing::warn!(
                    "couldn't convert nbt to chat message, drawn empty: {:?}",
                    nbt.as_tag().to_owned()
                );
                FormattedText::default()
            })),
            _ => Ok(FormattedText::default()),
        }
    }
    fn azalea_write(&self, buf: &mut impl Write) -> io::Result<()> {
        use simdnbt::Serialize;

        let mut out = Vec::new();
        simdnbt::owned::BaseNbt::write_unnamed(&(self.clone().to_compound().into()), &mut out);
        buf.write_all(&out)
    }
}

impl From<String> for FormattedText {
    fn from(s: String) -> Self {
        FormattedText::Text(TextComponent {
            text: s,
            base: BaseComponent::default(),
        })
    }
}
impl From<&str> for FormattedText {
    fn from(s: &str) -> Self {
        Self::from(s.to_owned())
    }
}

impl Display for FormattedText {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            FormattedText::Text(c) => c.fmt(f),
            FormattedText::Translatable(c) => c.fmt(f),
        }
    }
}

impl Default for FormattedText {
    fn default() -> Self {
        FormattedText::Text(TextComponent::default())
    }
}

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::*;
    use crate::style::TextColor;

    #[test]
    fn deserialize_translation() {
        let j: Value =
            serde_json::from_str(r#"{"translate": "translation.test.args", "with": ["a", "b"]}"#)
                .unwrap();
        let component = FormattedText::deserialize(&j).unwrap();
        assert_eq!(
            component,
            FormattedText::Translatable(TranslatableComponent::new(
                "translation.test.args".to_owned(),
                vec![
                    PrimitiveOrComponent::String("a".to_owned()),
                    PrimitiveOrComponent::String("b".to_owned())
                ]
            ))
        );
    }

    #[test]
    fn deserialize_translation_invalid_arguments() {
        let j: Value =
            serde_json::from_str(r#"{"translate": "translation.test.args", "with": {}}"#).unwrap();
        assert!(FormattedText::deserialize(&j).is_err());
    }

    #[test]
    fn deserialize_translation_fallback() {
        let j: Value = serde_json::from_str(r#"{"translate": "translation.test.undefined", "fallback": "fallback: %s", "with": ["a"]}"#).unwrap();
        let component = FormattedText::deserialize(&j).unwrap();
        assert_eq!(
            component,
            FormattedText::Translatable(TranslatableComponent::with_fallback(
                "translation.test.undefined".to_owned(),
                Some("fallback: %s".to_owned()),
                vec![PrimitiveOrComponent::String("a".to_owned())]
            ))
        );
    }

    #[test]
    fn deserialize_translation_invalid_fallback() {
        let j: Value = serde_json::from_str(
            r#"{"translate": "translation.test.undefined", "fallback": {"text": "invalid"}}"#,
        )
        .unwrap();
        assert!(FormattedText::deserialize(&j).is_err());
    }
    #[test]
    fn deserialize_translation_primitive_args() {
        let j: Value = serde_json::from_str(
            r#"{"translate":"commands.list.players", "with": [1, 65536, "<players>", {"text": "unused", "color": "red"}]}"#,
        )
        .unwrap();
        assert_eq!(
            FormattedText::deserialize(&j).unwrap(),
            FormattedText::Translatable(TranslatableComponent::new(
                "commands.list.players".to_owned(),
                vec![
                    PrimitiveOrComponent::Short(1),
                    PrimitiveOrComponent::Integer(65536),
                    PrimitiveOrComponent::String("<players>".to_owned()),
                    PrimitiveOrComponent::FormattedText(FormattedText::Text(
                        TextComponent::new("unused")
                            .with_style(Style::new().color(Some(TextColor::parse("red").unwrap())))
                    ))
                ]
            ))
        );
    }

    #[cfg(all(feature = "azalea-buf", feature = "simdnbt"))]
    fn read_nbt(values: Vec<(simdnbt::Mutf8String, simdnbt::owned::NbtTag)>) -> FormattedText {
        use simdnbt::owned::{BaseNbt, NbtCompound};

        let mut bytes = Vec::new();
        BaseNbt::write_unnamed(&NbtCompound::from_values(values).into(), &mut bytes);
        FormattedText::azalea_read(&mut Cursor::new(&bytes)).unwrap()
    }

    #[cfg(all(feature = "azalea-buf", feature = "simdnbt"))]
    #[test]
    fn nbt_translation_keeps_its_fallback_and_float_arguments() {
        use simdnbt::owned::{NbtList, NbtTag};

        assert_eq!(
            read_nbt(vec![
                ("translate".into(), NbtTag::String("a.b".into())),
                ("fallback".into(), NbtTag::String("Hello %s".into())),
                ("with".into(), NbtTag::List(NbtList::Float(vec![1.5]))),
            ]),
            FormattedText::Translatable(TranslatableComponent::with_fallback(
                "a.b".to_owned(),
                Some("Hello %s".to_owned()),
                vec![PrimitiveOrComponent::Float(1.5)],
            ))
        );
    }

    #[cfg(all(feature = "azalea-buf", feature = "simdnbt"))]
    #[test]
    fn a_custom_click_needs_no_payload() {
        use simdnbt::{
            Serialize,
            owned::{NbtCompound, NbtTag},
        };

        use crate::click_event::ClickEvent;

        for payload in [None, Some(NbtTag::String("x".into())), Some(NbtTag::Int(3))] {
            let mut event = NbtCompound::from_values(vec![
                ("action".into(), NbtTag::String("custom".into())),
                ("id".into(), NbtTag::String("plugin:open".into())),
            ]);
            if let Some(payload) = &payload {
                event.insert("payload", payload.clone());
            }
            let read = read_nbt(vec![
                ("text".into(), NbtTag::String("[Open]".into())),
                ("click_event".into(), NbtTag::Compound(event.clone())),
            ]);
            let click = read.get_base().style.click_event.clone();
            assert_eq!(
                click,
                Some(ClickEvent::Custom {
                    id: "plugin:open".to_owned(),
                    payload,
                })
            );
            assert_eq!(click.unwrap().to_compound(), event);
        }
    }

    #[cfg(all(feature = "azalea-buf", feature = "simdnbt"))]
    #[test]
    fn a_translation_keeps_its_fallback_and_siblings_when_written() {
        let mut translatable = TranslatableComponent::with_fallback(
            "a.b".to_owned(),
            Some("Hello".to_owned()),
            Vec::new(),
        );
        translatable.base.siblings.push(FormattedText::from("tail"));
        let component = FormattedText::Translatable(translatable);

        let mut bytes = Vec::new();
        component.azalea_write(&mut bytes).unwrap();
        assert_eq!(
            FormattedText::azalea_read(&mut Cursor::new(&bytes)).unwrap(),
            component
        );
        assert_eq!(
            serde_json::to_value(&component).unwrap(),
            serde_json::json!({"translate": "a.b", "fallback": "Hello", "extra": ["tail"]})
        );
    }

    #[cfg(all(feature = "azalea-buf", feature = "simdnbt"))]
    #[test]
    fn a_byte_argument_is_a_number() {
        use simdnbt::owned::{NbtCompound, NbtList, NbtTag};

        let wrapped = |tag| NbtCompound::from_values(vec![("".into(), tag)]);
        let args = NbtList::Compound(vec![
            wrapped(NbtTag::Byte(1)),
            wrapped(NbtTag::String("a".into())),
        ]);
        let read = read_nbt(vec![
            ("translate".into(), NbtTag::String("a.b".into())),
            ("with".into(), NbtTag::List(args)),
        ]);
        let FormattedText::Translatable(read) = read else {
            panic!("{read:?}")
        };
        assert_eq!(read.args[0], PrimitiveOrComponent::Byte(1));
        assert_eq!(read.args[0].to_string(), "1");
    }

    #[cfg(all(feature = "azalea-buf", feature = "simdnbt"))]
    #[test]
    fn translation_args_as_an_int_array() {
        use simdnbt::owned::{BaseNbt, NbtCompound, NbtTag};

        let nbt = NbtCompound::from_values(vec![
            ("translate".into(), NbtTag::String("sleep.players_sleeping".into())),
            ("with".into(), NbtTag::IntArray(vec![1, 27])),
        ]);
        let mut bytes = Vec::new();
        BaseNbt::write_unnamed(&nbt.into(), &mut bytes);
        assert_eq!(
            FormattedText::azalea_read(&mut Cursor::new(&bytes)).unwrap(),
            FormattedText::Translatable(TranslatableComponent::new(
                "sleep.players_sleeping".to_owned(),
                vec![
                    PrimitiveOrComponent::Integer(1),
                    PrimitiveOrComponent::Integer(27),
                ]
            ))
        );
    }

    #[test]
    fn test_translatable_with_color_inheritance() {
        let json = serde_json::json!({
            "translate": "advancements.story.smelt_iron.title",
            "color": "green",
            "with": [{"text": "Acquire Hardware"}]
        });
        let component = FormattedText::deserialize(&json).unwrap();
        let ansi = component.to_ansi();
        assert!(ansi.contains("\u{1b}[38;2;85;255;85m"));
    }
}
