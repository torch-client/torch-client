use bevy::asset::RenderAssetUsages;
use bevy::image::Image;
use bevy::render::render_resource::{Extent3d, ShaderStages, TextureDimension, TextureFormat};
use bevy::shader::Shader;

use super::config::{Config, Pass, Source, id};
use super::{Binding, Effect, Kind, Program, plan};
use crate::platform::assets;
use crate::shaderpack::backend::{self, ShaderStage};
use crate::shaderpack::preprocess::{Defines, preprocess};
use crate::shaderpack::transform::lexer::{self, Token};
use crate::shaderpack::transform::{Shared, Stage, Target, Transformed, transform};

pub(super) struct Compiled {
    pub(super) effect: Effect,
    pub(super) shaders: Vec<(Shader, Shader)>,
    pub(super) images: Vec<Image>,
}

const BLOCK_BINDING: u32 = 64;
const MAX_SAMPLERS: usize = 16;

const INCLUDE_DEPTH: u32 = 16;

const SCREENQUAD: &str = "minecraft:core/screenquad";
const BLIT: &str = "minecraft:post/blit";

fn stand_in(relative: &str) -> Option<&'static str> {
    Some(match relative {
        "shaders/core/screenquad.vsh" => {
            "#version 450\nlayout(location = 0) out vec2 texCoord;\nvoid main() {\n    \
             texCoord = vec2((gl_VertexIndex << 1) & 2, gl_VertexIndex & 2);\n    \
             gl_Position = vec4(texCoord * 2.0 - 1.0, 0.0, 1.0);\n}\n"
        }
        "shaders/post/blit.fsh" => {
            "#version 450\nuniform sampler2D InSampler;\n\
             layout(std140) uniform BlitConfig { vec4 ColorModulate; };\n\
             layout(location = 0) in vec2 texCoord;\nlayout(location = 0) out vec4 fragColor;\n\
             void main() { fragColor = texture(InSampler, texCoord) * ColorModulate; }\n"
        }
        "shaders/include/globals.glsl" => {
            "#ifndef MINECRAFT_GLOBALS_GLSL\n#define MINECRAFT_GLOBALS_GLSL\n\
             layout(std140) uniform Globals {\n    ivec3 CameraBlockPos;\n    float GlintAlpha;\n    \
             vec3 CameraOffset;\n    float GameTime;\n    vec2 ScreenSize;\n    int MenuBlurRadius;\n    \
             int UseRgss;\n};\n#endif\n"
        }
        _ => return None,
    })
}

fn split(id: &str) -> Option<(&str, &str)> {
    let (namespace, path) = id.split_once(':').unwrap_or(("minecraft", id));
    let plain = |s: &str| !s.split('/').any(|part| part.is_empty() || part == "..");
    (plain(namespace) && !namespace.contains('/') && plain(path)).then_some((namespace, path))
}

fn read_text(id: &str, folder: &str, extension: &str) -> Option<String> {
    let (namespace, path) = split(id)?;
    let relative = format!("{folder}/{path}{extension}");
    if namespace != "minecraft" {
        return assets::read_namespaced_to_string(namespace, &relative).map(|t| t.into_owned());
    }
    assets::read_to_string(crate::assets_root().join(&relative))
        .map(|t| t.into_owned())
        .or_else(|| stand_in(&relative).map(str::to_owned))
}

pub(super) fn exists(id: &str) -> bool {
    read_text(id, "post_effect", ".json").is_some()
}

pub(super) fn effect(id: &str) -> Result<Compiled, String> {
    let json = read_text(id, "post_effect", ".json").ok_or("there is no such post effect")?;
    let config = Config::parse(&json)?;

    let mut sources: Vec<(&str, &str)> = Vec::new();
    let mut pass_programs = Vec::with_capacity(config.passes.len());
    for pass in &config.passes {
        let key = (pass.vertex.as_str(), pass.fragment.as_str());
        let known = sources.iter().position(|s| *s == key);
        pass_programs.push(known.unwrap_or(sources.len()));
        if known.is_none() {
            sources.push(key);
        }
    }
    let mut programs = Vec::with_capacity(sources.len());
    let mut shaders = Vec::with_capacity(sources.len());
    for (vertex, fragment) in sources {
        let (built, pair) =
            program(vertex, fragment).map_err(|e| format!("{vertex} + {fragment}: {e}"))?;
        programs.push(built);
        shaders.push(pair);
    }
    for (pass, program) in config.passes.iter().zip(&pass_programs) {
        for binding in &programs[*program].bindings {
            check(&binding.kind, pass).map_err(|e| format!("{}: {e}", pass.fragment))?;
        }
    }

    let mut image_ids: Vec<String> = Vec::new();
    for input in config.passes.iter().flat_map(|p| &p.inputs) {
        if let Source::Texture(location) = &input.source
            && !image_ids.contains(location)
        {
            image_ids.push(location.clone());
        }
    }
    let images = image_ids
        .iter()
        .map(|i| image(i))
        .collect::<Result<_, _>>()?;

    let vanilla = |id: &str, extension: &str| {
        let relative = format!("shaders/{}{extension}", id.trim_start_matches("minecraft:"));
        let base = assets::read_to_string_base(crate::assets_root().join(&relative));
        read_text(id, "shaders", extension).as_deref()
            == base.as_deref().or_else(|| stand_in(&relative))
    };
    let plain = vanilla(SCREENQUAD, ".vsh") && vanilla(BLIT, ".fsh");
    let effect = Effect {
        id: id.to_owned(),
        copies: config
            .passes
            .iter()
            .map(|p| plain && is_identity_blit(p))
            .collect(),
        pass_programs,
        programs,
        images: vec![Default::default(); image_ids.len()],
        image_ids,
        config,
    };
    plan::plan(std::iter::once(&effect), (1, 1), u32::MAX)?;
    Ok(Compiled {
        effect,
        shaders,
        images,
    })
}

pub(super) fn is_identity_blit(pass: &Pass) -> bool {
    pass.vertex == SCREENQUAD
        && pass.fragment == BLIT
        && matches!(&pass.inputs[..], [input] if matches!(input.source, Source::Target(_)))
        && matches!(&pass.uniforms[..], [(name, bytes)]
            if name == "BlitConfig" && *bytes == 1.0f32.to_le_bytes().repeat(4))
}

fn check(kind: &Kind, pass: &Pass) -> Result<(), String> {
    let (what, found) = match kind {
        Kind::Texture(name) | Kind::Sampler(name) => {
            (name, pass.inputs.iter().any(|i| i.sampler == *name))
        }
        Kind::Block { name, .. } => (
            name,
            matches!(name.as_str(), "SamplerInfo" | "Globals")
                || pass.uniforms.iter().any(|(n, _)| n == name),
        ),
    };
    if found {
        Ok(())
    } else {
        Err(format!("nothing is given for {what}"))
    }
}

fn image(location: &str) -> Result<Image, String> {
    let missing = || format!("textures/effect/{location}.png is missing");
    let (namespace, path) = split(location).ok_or_else(missing)?;
    let relative = format!("textures/effect/{path}.png");
    let bytes = if namespace == "minecraft" {
        assets::read(crate::assets_root().join(&relative)).map(|b| b.into_owned())
    } else {
        assets::read_namespaced(namespace, &relative)
    };
    let pixels = image::load_from_memory(&bytes.ok_or_else(missing)?)
        .map_err(|e| format!("{location}: {e}"))?;
    let pixels = pixels.into_rgba8();
    Ok(Image::new(
        Extent3d {
            width: pixels.width(),
            height: pixels.height(),
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        pixels.into_raw(),
        TextureFormat::Rgba8Unorm,
        RenderAssetUsages::RENDER_WORLD,
    ))
}

fn program(vertex: &str, fragment: &str) -> Result<(Program, (Shader, Shader)), String> {
    let read = |id: &str, extension: &str| {
        read_text(id, "shaders", extension)
            .ok_or_else(|| format!("shaders/{id}{extension} is missing"))
    };
    let (program, vertex_wgsl, fragment_wgsl) =
        translate(&read(vertex, ".vsh")?, &read(fragment, ".fsh")?)?;
    let shaders = (
        Shader::from_wgsl(vertex_wgsl, format!("post_effect/{vertex}.vsh")),
        Shader::from_wgsl(fragment_wgsl, format!("post_effect/{fragment}.fsh")),
    );
    Ok((program, shaders))
}

fn translate(vertex: &str, fragment: &str) -> Result<(Program, String, String), String> {
    let mut blocks = Vec::new();
    let (vertex, _) = prepare(vertex, Stage::Vertex, &mut blocks)?;
    let (fragment, discards) = prepare(fragment, Stage::Fragment, &mut blocks)?;
    let shared = Shared::of(&vertex, &fragment);
    if let Some(problem) = shared.problems.first() {
        return Err(problem.clone());
    }
    if let Some(uniform) = shared.uniforms.first() {
        return Err(format!("uniform {} is not in a block", uniform.name));
    }
    if shared.samplers.len() > MAX_SAMPLERS {
        return Err(format!(
            "{} samplers, over the {MAX_SAMPLERS} there is room for",
            shared.samplers.len()
        ));
    }
    let target = Target {
        outputs: Some(1),
        gl_clip: true,
        base_level: true,
        ..Target::default()
    };
    let vertex = transform(&vertex, Stage::Vertex, &shared, &target);
    let fragment = transform(&fragment, Stage::Fragment, &shared, &target);
    if !vertex.interface.attributes.is_empty() {
        return Err(
            "the vertex shader reads vertex attributes, which a post pass has none of".to_owned(),
        );
    }

    let mut bindings: Vec<Binding> = Vec::new();
    let mut wgsl =
        |stage: &Transformed, kind: ShaderStage, visible: ShaderStages| -> Result<String, String> {
            let (text, used) = backend::to_wgsl_sized(&stage.source, kind, target.set)?;
            for (binding, size) in used {
                if let Some(known) = bindings.iter_mut().find(|b| b.binding == binding) {
                    known.stages |= visible;
                    if let Kind::Block { size: largest, .. } = &mut known.kind {
                        *largest = size.max(*largest);
                    }
                    continue;
                }
                let sampler = stage.interface.samplers.iter().find_map(|s| {
                    (s.texture_binding == binding)
                        .then(|| Kind::Texture(s.name.clone()))
                        .or_else(|| {
                            (s.sampler_binding == binding).then(|| Kind::Sampler(s.name.clone()))
                        })
                });
                if let Some(s) = stage
                    .interface
                    .samplers
                    .iter()
                    .find(|s| s.texture_binding == binding)
                    && s.ty != "sampler2D"
                {
                    return Err(format!("{} is a {}", s.name, s.ty));
                }
                let block = binding
                    .checked_sub(BLOCK_BINDING)
                    .and_then(|i| blocks.get(i as usize));
                let kind = sampler
                    .or_else(|| {
                        block.map(|name| Kind::Block {
                            name: name.clone(),
                            size,
                        })
                    })
                    .ok_or("it binds something a post pass cannot give it")?;
                bindings.push(Binding {
                    binding,
                    stages: visible,
                    kind,
                });
            }
            Ok(text)
        };
    let vertex = wgsl(&vertex, ShaderStage::Vertex, ShaderStages::VERTEX)?;
    let fragment = wgsl(&fragment, ShaderStage::Fragment, ShaderStages::FRAGMENT)?;
    Ok((
        Program {
            bindings,
            discards,
            ..Program::default()
        },
        vertex,
        fragment,
    ))
}

fn prepare(source: &str, stage: Stage, blocks: &mut Vec<String>) -> Result<(String, bool), String> {
    let source = include(source, 0)?;
    let source = preprocess(&source, &mut Defines::new()).map_err(|e| e.to_string())?;
    let mut tokens = lexer::lex(&source);
    for token in &mut tokens {
        if token.is_word("gl_VertexIndex") || token.is_word("gl_VertexID") {
            token.text = "int(gl_VertexIndex)".to_owned();
        }
    }
    bind_blocks(&mut tokens, blocks);
    name_varyings(&mut tokens, stage);
    let discards = tokens.iter().any(|t| t.is_word("discard"));
    Ok((lexer::render(&tokens), discards))
}

fn include(source: &str, depth: u32) -> Result<String, String> {
    if depth > INCLUDE_DEPTH {
        return Err("includes nest too deep".to_owned());
    }
    let mut out = String::with_capacity(source.len());
    for line in source.lines() {
        let directive = line.trim_start().strip_prefix('#').map(str::trim_start);
        match directive.and_then(|d| d.strip_prefix("include")) {
            Some(rest) => {
                let name = rest.trim().trim_matches(['<', '>', '"']);
                let text = read_text(&id(name), "shaders/include", "")
                    .ok_or_else(|| format!("shaders/include/{name} is missing"))?;
                out.push_str(&include(&text, depth + 1)?);
            }
            None => out.push_str(line),
        }
        out.push('\n');
    }
    Ok(out)
}

fn bind_blocks(tokens: &mut [Token], blocks: &mut Vec<String>) {
    let depths = lexer::brace_depths(tokens);
    for at in 0..tokens.len() {
        if depths[at] != 0 || !tokens[at].is_word("uniform") {
            continue;
        }
        let Some([name, brace]) = lexer::solid_run::<2>(tokens, at + 1) else {
            continue;
        };
        if !tokens[brace].is_punct('{') {
            continue;
        }
        if let Some(close) = lexer::prev_solid(tokens, at).filter(|c| tokens[*c].is_punct(')'))
            && let Some(layout) = (0..close).rev().find(|i| tokens[*i].is_word("layout"))
        {
            tokens[layout..=close]
                .iter_mut()
                .for_each(|t| t.text.clear());
        }
        let known = blocks.iter().position(|b| *b == tokens[name].text);
        let index = known.unwrap_or_else(|| {
            blocks.push(tokens[name].text.clone());
            blocks.len() - 1
        });
        tokens[at].text = format!(
            "layout(std140, set = 0, binding = {}) uniform",
            BLOCK_BINDING + index as u32
        );
    }
}

fn name_varyings(tokens: &mut [Token], stage: Stage) {
    let keyword = if stage == Stage::Vertex { "out" } else { "in" };
    let depths = lexer::brace_depths(tokens);
    let mut renamed: Vec<(String, String)> = Vec::new();
    for at in 0..tokens.len() {
        if depths[at] != 0 || !tokens[at].is_word("layout") {
            continue;
        }
        let Some([open, key, equals, number, close]) = lexer::solid_run::<5>(tokens, at + 1) else {
            continue;
        };
        if !(tokens[open].is_punct('(')
            && tokens[key].is_word("location")
            && tokens[equals].is_punct('=')
            && tokens[close].is_punct(')'))
        {
            continue;
        }
        let interpolation = |i: usize| {
            matches!(
                tokens[i].text.as_str(),
                "flat" | "smooth" | "noperspective" | "centroid"
            )
        };
        let mut word = lexer::next_solid(tokens, close + 1);
        while let Some(i) = word.filter(|i| interpolation(*i)) {
            word = lexer::next_solid(tokens, i + 1);
        }
        let Some(word) = word.filter(|i| tokens[*i].is_word(keyword)) else {
            continue;
        };
        let Some([_, name]) = lexer::solid_run::<2>(tokens, word + 1) else {
            continue;
        };
        renamed.push((
            tokens[name].text.clone(),
            format!("post_varying_{}", tokens[number].text),
        ));
        tokens[at..=close].iter_mut().for_each(|t| t.text.clear());
    }
    let rename = |word: &mut Token| {
        if let Some((_, to)) = renamed.iter().find(|(from, _)| *from == word.text) {
            word.text = to.clone();
        }
    };
    for at in 0..tokens.len() {
        let member = lexer::prev_solid(tokens, at).is_some_and(|p| tokens[p].is_punct('.'));
        match tokens[at].kind {
            lexer::Kind::Word if !member => rename(&mut tokens[at]),
            lexer::Kind::Directive => lexer::in_define(&mut tokens[at], rename),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const VERTEX: &str = "#version 330\n#extension GL_ARB_separate_shader_objects : require\n\
        layout(std140) uniform Turn { vec2 Scale; float Angle; };\n\
        layout(location = 0) out vec2 texCoord;\nlayout(location = 1) out vec2 turned;\n\
        void main() {\n    vec2 uv = vec2((gl_VertexIndex << 1) & 2, gl_VertexIndex & 2);\n    \
        gl_Position = vec4(uv * vec2(2, 2) + vec2(-1, -1), 0, 1);\n    texCoord = uv;\n    turned = uv * Scale * Angle;\n}\n";

    #[test]
    fn a_vanilla_program_reaches_wgsl() {
        let fragment = "#version 330\n#extension GL_ARB_separate_shader_objects : require\n\
            #include <minecraft:globals.glsl>\nuniform sampler2D InSampler;\n\
            layout(std140) uniform SamplerInfo { vec2 OutSize; vec2 InSize; };\n\
            layout(std140) uniform Blur { vec2 Dir; float Radius; };\n\
            layout(location = 1) in vec2 where;\nlayout(location = 0) out vec4 fragColor;\n\
            void main() {\n    vec4 sum = vec4(0.0);\n    \
            float r = Radius >= 0.5 ? round(Radius) : float(MenuBlurRadius);\n    \
            for (float a = -r + 0.5; a <= r; a += 2.0) { sum += texture(InSampler, where + Dir / InSize * a); }\n    \
            fragColor = sum / (r + 0.5);\n}\n";
        let (program, vertex, fragment) =
            translate(VERTEX, fragment).unwrap_or_else(|e| panic!("{e}"));
        assert!(!program.discards);
        assert!(vertex.contains("@location(1)"), "{vertex}");
        assert!(fragment.contains("@location(1)"), "{fragment}");
        assert!(fragment.contains("textureSampleLevel"), "{fragment}");
        let size = |wanted: &str| {
            program.bindings.iter().find_map(|b| match &b.kind {
                Kind::Block { name, size } if name == wanted => Some((*size, b.stages)),
                _ => None,
            })
        };
        assert_eq!(size("SamplerInfo"), Some((16, ShaderStages::FRAGMENT)));
        assert_eq!(size("Globals").map(|s| s.0), Some(48));
        assert_eq!(size("Turn").map(|s| s.1), Some(ShaderStages::VERTEX));
        assert_eq!(
            program
                .bindings
                .iter()
                .filter(|b| matches!(b.kind, Kind::Texture(_)))
                .count(),
            1
        );
    }

    #[test]
    fn what_a_post_pass_cannot_give_is_refused() {
        let attribute = "#version 330\nlayout(location = 0) in vec3 Position;\nvoid main() { gl_Position = vec4(Position, 1.0); }\n";
        let white =
            "#version 330\nlayout(location = 0) out vec4 c;\nvoid main() { c = vec4(1.0); }\n";
        assert!(translate(attribute, white).is_err());
        let loose = "#version 330\nuniform float k;\nlayout(location = 0) out vec4 c;\nvoid main() { c = vec4(k); }\n";
        assert!(translate(VERTEX, loose).is_err());
        assert!(split("minecraft:../../secret").is_none());
    }

    #[test]
    fn the_vanilla_effects_compile() {
        for (name, steps) in [("invert", 1), ("creeper", 2), ("spider", 10)] {
            if !exists(name) {
                continue;
            }
            let built = effect(name).unwrap_or_else(|e| panic!("{name}: {e}"));
            let plan = plan::plan(std::iter::once(&built.effect), (854, 480), 8192).unwrap();
            assert_eq!(plan.steps.len(), steps, "{name}");
        }
    }
}
