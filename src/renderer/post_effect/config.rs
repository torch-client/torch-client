use serde_json::Value;

const MAIN: &str = "minecraft:main";

#[derive(Clone, Debug, Default)]
pub(super) struct Config {
    pub(super) targets: Vec<Target>,
    pub(super) passes: Vec<Pass>,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Target {
    name: String,
    pub(super) width: Option<u32>,
    pub(super) height: Option<u32>,
    pub(super) persistent: bool,
    pub(super) clear: [f32; 4],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum TargetRef {
    Main,
    Own(usize),
}

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Source {
    Target(TargetRef),
    Depth,
    Texture(String),
}

#[derive(Clone, Debug)]
pub(super) struct Input {
    pub(super) sampler: String,
    pub(super) source: Source,
    pub(super) bilinear: bool,
}

#[derive(Clone, Debug)]
pub(super) struct Pass {
    pub(super) vertex: String,
    pub(super) fragment: String,
    pub(super) inputs: Vec<Input>,
    pub(super) output: TargetRef,
    pub(super) uniforms: Vec<(String, Vec<u8>)>,
}

pub(super) fn id(text: &str) -> String {
    if text.contains(':') {
        text.to_owned()
    } else {
        format!("minecraft:{text}")
    }
}

impl Config {
    pub(super) fn parse(text: &str) -> Result<Config, String> {
        let root: Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
        let mut config = Config::default();
        if let Some(targets) = root.get("targets") {
            for (name, value) in targets.as_object().ok_or("targets is not an object")? {
                config.targets.push(target(name, value)?);
            }
        }
        if let Some(passes) = root.get("passes") {
            for (index, value) in passes
                .as_array()
                .ok_or("passes is not a list")?
                .iter()
                .enumerate()
            {
                let pass =
                    pass(value, &config.targets).map_err(|e| format!("pass {index}: {e}"))?;
                config.passes.push(pass);
            }
        }
        Ok(config)
    }
}

fn target(name: &str, value: &Value) -> Result<Target, String> {
    let side = |key: &str| match value.get(key) {
        None => Ok(None),
        Some(v) => match v.as_u64().and_then(|n| u32::try_from(n).ok()) {
            Some(n) if n > 0 => Ok(Some(n)),
            _ => Err(format!("target {name}: {key} is not a positive integer")),
        },
    };
    Ok(Target {
        name: id(name),
        width: side("width")?,
        height: side("height")?,
        persistent: flag(value, "persistent")?,
        clear: match value.get("clear_color") {
            None => [0.0; 4],
            Some(v) => {
                color(v).ok_or_else(|| format!("target {name}: clear_color is not a colour"))?
            }
        },
    })
}

fn color(value: &Value) -> Option<[f32; 4]> {
    if let Some(packed) = value.as_i64() {
        let [a, r, g, b] = (packed as u32).to_be_bytes();
        return Some([r, g, b, a].map(|c| f32::from(c) / 255.0));
    }
    floats(value)
}

fn floats<const N: usize>(value: &Value) -> Option<[f32; N]> {
    let list = value.as_array().filter(|l| l.len() == N)?;
    let mut out = [0.0; N];
    for (slot, v) in out.iter_mut().zip(list) {
        *slot = v.as_f64()? as f32;
    }
    Some(out)
}

fn flag(value: &Value, key: &str) -> Result<bool, String> {
    match value.get(key) {
        None => Ok(false),
        Some(v) => v
            .as_bool()
            .ok_or_else(|| format!("{key} is not true or false")),
    }
}

fn text<'a>(value: &'a Value, key: &str) -> Result<&'a str, String> {
    value
        .get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| format!("{key} is missing"))
}

fn target_ref(name: &str, targets: &[Target]) -> Result<TargetRef, String> {
    let name = id(name);
    match targets.iter().position(|t| t.name == name) {
        Some(index) => Ok(TargetRef::Own(index)),
        None if name == MAIN => Ok(TargetRef::Main),
        None => Err(format!("target {name} is not available to a post effect")),
    }
}

fn pass(value: &Value, targets: &[Target]) -> Result<Pass, String> {
    let mut inputs: Vec<Input> = Vec::new();
    if let Some(list) = value.get("inputs") {
        for v in list.as_array().ok_or("inputs is not a list")? {
            let input = input(v, targets)?;
            if inputs.iter().any(|known| known.sampler == input.sampler) {
                return Err(format!("{} is given twice", input.sampler));
            }
            inputs.push(input);
        }
    }
    let mut uniforms = Vec::new();
    if let Some(blocks) = value.get("uniforms") {
        for (name, values) in blocks.as_object().ok_or("uniforms is not an object")? {
            let values = values
                .as_array()
                .ok_or_else(|| format!("{name} is not a list"))?;
            if values.is_empty() {
                continue;
            }
            let mut bytes = Vec::new();
            for v in values {
                uniform(v, &mut bytes).map_err(|e| format!("{name}: {e}"))?;
            }
            uniforms.push((name.clone(), bytes));
        }
    }
    Ok(Pass {
        vertex: id(text(value, "vertex_shader")?),
        fragment: id(text(value, "fragment_shader")?),
        inputs,
        output: target_ref(text(value, "output")?, targets)?,
        uniforms,
    })
}

fn input(value: &Value, targets: &[Target]) -> Result<Input, String> {
    let source = match (value.get("location"), value.get("target")) {
        (Some(_), None) => Source::Texture(id(text(value, "location")?)),
        (None, Some(_)) => {
            match (
                target_ref(text(value, "target")?, targets)?,
                flag(value, "use_depth_buffer")?,
            ) {
                (target, false) => Source::Target(target),
                (TargetRef::Main, true) => Source::Depth,
                (TargetRef::Own(_), true) => {
                    return Err("only the screen has a depth buffer".to_owned());
                }
            }
        }
        _ => return Err("an input is either a location or a target".to_owned()),
    };
    Ok(Input {
        sampler: format!("{}Sampler", text(value, "sampler_name")?),
        source,
        bilinear: flag(value, "bilinear")?,
    })
}

fn uniform(value: &Value, out: &mut Vec<u8>) -> Result<(), String> {
    let kind = text(value, "type")?;
    let data = value.get("value").ok_or("a value is missing")?;
    let bad = || format!("a value is not a {kind}");
    let int = |v: &Value| v.as_i64().and_then(|n| i32::try_from(n).ok());
    let mut put = |align: usize, words: &[[u8; 4]]| {
        out.resize(out.len().next_multiple_of(align), 0);
        out.extend(words.iter().flatten());
    };
    let words = |v: &[f32]| v.iter().map(|f| f.to_le_bytes()).collect::<Vec<_>>();
    match kind {
        "int" => put(4, &[int(data).ok_or_else(bad)?.to_le_bytes()]),
        "ivec3" => {
            let list = data.as_array().filter(|l| l.len() == 3).ok_or_else(bad)?;
            let ints: Option<Vec<[u8; 4]>> =
                list.iter().map(|v| int(v).map(i32::to_le_bytes)).collect();
            put(16, &ints.ok_or_else(bad)?);
        }
        "float" => put(4, &[(data.as_f64().ok_or_else(bad)? as f32).to_le_bytes()]),
        "vec2" => put(8, &words(&floats::<2>(data).ok_or_else(bad)?)),
        "vec3" => put(16, &words(&floats::<3>(data).ok_or_else(bad)?)),
        "vec4" => put(16, &words(&floats::<4>(data).ok_or_else(bad)?)),
        "matrix4x4" => {
            let rows = floats::<16>(data).ok_or_else(bad)?;
            let columns: [f32; 16] = std::array::from_fn(|i| rows[(i % 4) * 4 + i / 4]);
            put(16, &words(&columns));
        }
        _ => return Err(format!("{kind} is not a uniform type")),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn block(values: &str) -> Vec<f32> {
        let values: Value = serde_json::from_str(values).unwrap();
        let mut out = Vec::new();
        for v in values.as_array().unwrap() {
            uniform(v, &mut out).unwrap();
        }
        out.chunks(4)
            .map(|b| f32::from_le_bytes(b.try_into().unwrap()))
            .collect()
    }

    #[test]
    fn uniforms_are_laid_out_as_std140() {
        assert_eq!(
            block(
                r#"[{"type":"vec3","value":[1,2,3]},{"type":"float","value":4},{"type":"float","value":5},{"type":"vec3","value":[6,7,8]}]"#
            ),
            [1.0, 2.0, 3.0, 4.0, 5.0, 0.0, 0.0, 0.0, 6.0, 7.0, 8.0]
        );
        assert_eq!(
            block(r#"[{"type":"matrix4x4","value":[1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16]}]"#)
                [..5],
            [1.0, 5.0, 9.0, 13.0, 2.0]
        );
    }

    #[test]
    fn only_the_screen_has_depth() {
        let chain = |target: &str| {
            Config::parse(&format!(
                r#"{{"targets":{{"swap":{{}}}},"passes":[{{"vertex_shader":"a","fragment_shader":"b","inputs":[{{"sampler_name":"Depth","target":"{target}","use_depth_buffer":true}}],"output":"swap"}}]}}"#
            ))
        };
        assert_eq!(
            chain("main").unwrap().passes[0].inputs[0].source,
            Source::Depth
        );
        assert!(chain("swap").is_err());
    }

    #[test]
    fn only_main_and_declared_targets_are_allowed() {
        let chain = |target: &str| {
            Config::parse(&format!(
                r#"{{"targets":{{"swap":{{"clear_color":-65536}}}},"passes":[{{"vertex_shader":"core/screenquad","fragment_shader":"post/blit","inputs":[{{"sampler_name":"In","target":"{target}"}}],"output":"swap"}}]}}"#
            ))
        };
        let config = chain("minecraft:main").unwrap();
        assert_eq!(config.targets[0].clear, [1.0, 0.0, 0.0, 1.0]);
        assert_eq!(config.passes[0].output, TargetRef::Own(0));
        assert_eq!(config.passes[0].inputs[0].sampler, "InSampler");
        assert!(chain("minecraft:entity_outline").is_err());
    }
}
