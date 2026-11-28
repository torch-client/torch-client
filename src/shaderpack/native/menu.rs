use std::collections::HashMap;

use crate::shaderpack::lang::Lang as MenuLang;
use crate::shaderpack::options::{
    Kind as MenuKind, Opt, Options as MenuOptions, Values as MenuValues,
};
use crate::shaderpack::properties::{Element, Profile, Properties, ROOT_SCREEN};

use super::caps;
use super::manifest::{Lang, Manifest, ScreenItem};
use super::options::{Decl, Kind, Value};

const MAX_VALUES: usize = 1024;

const MAX_DECIMALS: usize = 6;

pub(crate) struct OptionsMenu {
    pub(crate) options: MenuOptions,
    pub(crate) values: MenuValues,
    pub(crate) defaults: MenuValues,
    pub(crate) props: Properties,
    pub(crate) lang: MenuLang,
}

pub(crate) fn options_menu(
    manifest: &Manifest,
    lang: &Lang,
    locale: &str,
    saved: Option<&str>,
) -> OptionsMenu {
    let decls: Vec<&Decl> = manifest.options.iter().collect();
    let options = MenuOptions::from_list(decls.iter().map(|decl| opt(decl, manifest)).collect());

    let tier = manifest.default_values(caps::running());
    let mut defaults = MenuValues::default();
    for decl in &decls {
        if let (Some(opt), Some(value)) = (options.get(&decl.id), tier.get(&decl.id)) {
            defaults.set(opt, &text(&decl.kind, value));
        }
    }
    let values = match saved {
        Some(text) => MenuValues::load(text, &options),
        None => defaults.clone(),
    };

    OptionsMenu {
        props: props(manifest),
        lang: labels(manifest, lang, locale),
        options,
        values,
        defaults,
    }
}

fn opt(decl: &Decl, manifest: &Manifest) -> Opt {
    let kind = match &decl.kind {
        Kind::Bool => MenuKind::Boolean {
            default: decl.default == Value::Bool(true),
        },
        kind => {
            let mut values = steps(kind);
            let presets = manifest
                .presets
                .iter()
                .flat_map(|p| p.set.iter())
                .filter(|(id, _)| *id == decl.id);
            for value in std::iter::once(decl.default).chain(presets.map(|(_, v)| *v)) {
                insert(&mut values, kind, text(kind, value));
            }
            let default = text(kind, decl.default);
            let at = values.iter().position(|v| *v == default).unwrap_or(0);
            MenuKind::Value {
                values,
                default: at,
            }
        }
    };
    Opt {
        name: decl.id.clone(),
        kind,
    }
}

fn steps(kind: &Kind) -> Vec<String> {
    match kind {
        Kind::Bool => vec!["false".to_owned(), "true".to_owned()],
        Kind::Choice { values } => values.clone(),
        Kind::Int { min, max } => {
            let count = i64::from(*max) - i64::from(*min) + 1;
            let stride = (count as u64).div_ceil(MAX_VALUES as u64).max(1) as usize;
            let mut out: Vec<String> = (*min..=*max)
                .step_by(stride)
                .map(|v| v.to_string())
                .collect();
            if out.last() != Some(&max.to_string()) {
                out.push(max.to_string());
            }
            out
        }
        Kind::Float { min, max, step } => {
            let places = decimals_for(kind);
            let mut step = *step;
            if (max - min) / step >= MAX_VALUES as f64 {
                step = (max - min) / (MAX_VALUES - 1) as f64;
            }
            let count = ((max - min) / step + 1e-9).floor() as usize;
            let mut out: Vec<String> = (0..=count)
                .map(|i| float_text(min + i as f64 * step, places))
                .collect();
            let last = float_text(*max, places);
            if out.last() != Some(&last) {
                out.push(last);
            }
            out.dedup();
            out
        }
    }
}

fn insert(values: &mut Vec<String>, kind: &Kind, value: String) {
    if values.contains(&value) {
        return;
    }
    let number = |v: &str| v.parse::<f64>().unwrap_or(f64::NAN);
    match kind {
        Kind::Int { .. } | Kind::Float { .. } => {
            let at = values
                .iter()
                .position(|v| number(v) > number(&value))
                .unwrap_or(values.len());
            values.insert(at, value);
        }
        Kind::Bool | Kind::Choice { .. } => values.push(value),
    }
}

fn text(kind: &Kind, value: Value) -> String {
    match (kind, value) {
        (Kind::Choice { values }, Value::Choice(i)) => {
            values.get(i as usize).cloned().unwrap_or_default()
        }
        (Kind::Float { .. }, Value::Float(f)) => float_text(f, decimals_for(kind).max(decimals(f))),
        (_, Value::Bool(b)) => b.to_string(),
        (_, Value::Int(i)) => i.to_string(),
        (_, Value::Float(f)) => f.to_string(),
        (_, Value::Choice(i)) => i.to_string(),
    }
}

fn decimals_for(kind: &Kind) -> usize {
    match kind {
        Kind::Float { min, max, step } => decimals(*min).max(decimals(*max)).max(decimals(*step)),
        _ => 0,
    }
}

fn decimals(x: f64) -> usize {
    (0..MAX_DECIMALS)
        .find(|&places| {
            let scaled = x * 10f64.powi(places as i32);
            (scaled - scaled.round()).abs() <= 1e-9 * scaled.abs().max(1.0)
        })
        .unwrap_or(MAX_DECIMALS)
}

fn float_text(x: f64, places: usize) -> String {
    let mut out = format!("{x:.places$}");
    if out.contains('.') {
        out.truncate(out.trim_end_matches('0').trim_end_matches('.').len());
    }
    if out == "-0" { "0".to_owned() } else { out }
}

fn props(manifest: &Manifest) -> Properties {
    let mut props = Properties::default();
    let root_id = manifest.screens.first().map(|s| s.id.as_str());
    let key = |id: &str| {
        if Some(id) == root_id {
            ROOT_SCREEN.to_owned()
        } else {
            id.to_owned()
        }
    };

    for screen in &manifest.screens {
        let items = screen.items.iter().map(|item| match item {
            ScreenItem::Option(named) => Element::Option(named.id.clone()),
            ScreenItem::Link(named) => Element::Link(key(&named.id)),
            ScreenItem::Gap => Element::Empty,
        });
        props.screens.insert(key(&screen.id), items.collect());
        props
            .columns
            .insert(key(&screen.id), u32::from(screen.columns));
    }
    if !manifest.presets.is_empty() {
        let columns = *props.columns.entry(ROOT_SCREEN.to_owned()).or_insert(2);
        let root = props
            .screens
            .entry(ROOT_SCREEN.to_owned())
            .or_insert_with(|| {
                manifest
                    .options
                    .iter()
                    .map(|d| Element::Option(d.id.clone()))
                    .collect()
            });
        let rest = std::mem::take(root);
        *root = std::iter::once(Element::Profile)
            .chain((1..columns).map(|_| Element::Empty))
            .chain(rest)
            .collect();
    }

    for decl in manifest.options.iter() {
        if matches!(decl.kind, Kind::Int { .. } | Kind::Float { .. }) {
            props.add_slider(&decl.id);
        }
    }
    props.profiles = manifest
        .presets
        .iter()
        .map(|preset| {
            let tokens = preset
                .set
                .iter()
                .filter_map(|(id, value)| {
                    let decl = manifest.options.get(id)?;
                    Some(format!("{id}={}", text(&decl.kind, *value)))
                })
                .collect();
            (preset.id.clone(), Profile { tokens })
        })
        .collect();
    props
}

fn labels(manifest: &Manifest, lang: &Lang, locale: &str) -> MenuLang {
    let mut entries = HashMap::new();
    for decl in manifest.options.iter() {
        entries.insert(
            format!("option.{}", decl.id),
            lang.option_name(locale, decl).to_owned(),
        );
        if let Some(help) = lang.option_help(locale, &decl.id) {
            entries.insert(format!("option.{}.comment", decl.id), help.to_owned());
        }
        if let Kind::Choice { values } = &decl.kind {
            for value in values {
                let name = lang.value_name(locale, &decl.id, value);
                if name != value {
                    entries.insert(format!("value.{}.{value}", decl.id), name.to_owned());
                }
            }
        }
    }
    let root_id = manifest.screens.first().map(|s| s.id.as_str());
    for screen in &manifest.screens {
        if Some(screen.id.as_str()) != root_id {
            entries.insert(
                format!("screen.{}", screen.id),
                lang.screen_name(locale, &screen.id).to_owned(),
            );
        }
    }
    for preset in &manifest.presets {
        entries.insert(
            format!("profile.{}", preset.id),
            lang.preset_name(locale, preset).to_owned(),
        );
    }
    MenuLang::from_entries(entries)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn floats_are_written_to_the_places_their_option_needs() {
        let kind = Kind::Float {
            min: 0.0,
            max: 1.0,
            step: 0.1,
        };
        let values = steps(&kind);
        assert_eq!(values.first().map(String::as_str), Some("0"));
        assert_eq!(values[3], "0.3");
        assert_eq!(values.last().map(String::as_str), Some("1"));
        assert_eq!(values.len(), 11);
    }

    #[test]
    fn a_range_that_is_not_whole_steps_still_ends_on_max() {
        let kind = Kind::Float {
            min: 32.0,
            max: 130.0,
            step: 16.0,
        };
        let values = steps(&kind);
        assert_eq!(values, ["32", "48", "64", "80", "96", "112", "128", "130"]);
    }

    #[test]
    fn a_wide_int_range_is_strided_and_keeps_its_ends() {
        let values = steps(&Kind::Int {
            min: 0,
            max: 100_000,
        });
        assert!(values.len() <= MAX_VALUES + 1);
        assert_eq!(values.first().map(String::as_str), Some("0"));
        assert_eq!(values.last().map(String::as_str), Some("100000"));
    }

    #[test]
    fn every_offered_value_parses_back_in_range() {
        let kinds = [
            Kind::Float {
                min: 0.05,
                max: 1.05,
                step: 0.1,
            },
            Kind::Float {
                min: -2.0,
                max: 2.0,
                step: 0.25,
            },
            Kind::Int {
                min: 256,
                max: 2048,
            },
        ];
        for kind in kinds {
            for value in steps(&kind) {
                assert!(
                    kind.parse(&value).is_some(),
                    "{kind:?} offers {value}, which does not parse back"
                );
            }
        }
    }

    #[test]
    fn an_off_grid_value_sorts_into_place() {
        let kind = Kind::Float {
            min: 0.0,
            max: 1.0,
            step: 0.5,
        };
        let mut values = steps(&kind);
        insert(&mut values, &kind, text(&kind, Value::Float(0.75)));
        assert_eq!(values, ["0", "0.5", "0.75", "1"]);
    }
}
