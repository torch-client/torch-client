use std::collections::HashSet;

use naga::valid::{FunctionInfo, ModuleInfo};
use naga::{
    Block, Expression, Function, Handle, ImageClass, ImageQuery, MathFunction, Module, SampleLevel,
    Statement, Type, TypeInner, UniqueArena,
};

use super::api::{self, ModuleKind, Resource};
use super::compose::Composed;
use super::problem::Problem;

const MATH: &[(MathFunction, &str)] = &[
    (MathFunction::Ldexp, "ldexp"),
    (MathFunction::CountOneBits, "countOneBits"),
    (MathFunction::ReverseBits, "reverseBits"),
    (MathFunction::ExtractBits, "extractBits"),
    (MathFunction::InsertBits, "insertBits"),
    (MathFunction::FirstTrailingBit, "firstTrailingBit"),
    (MathFunction::FirstLeadingBit, "firstLeadingBit"),
    (MathFunction::CountTrailingZeros, "countTrailingZeros"),
    (MathFunction::Dot4I8Packed, "dot4I8Packed"),
    (MathFunction::Dot4U8Packed, "dot4U8Packed"),
    (MathFunction::Pack4x8snorm, "pack4x8snorm"),
    (MathFunction::Pack4x8unorm, "pack4x8unorm"),
    (MathFunction::Unpack4xI8, "unpack4xI8"),
    (MathFunction::Unpack4xU8, "unpack4xU8"),
];

pub(super) fn problems(
    module: &Module,
    info: &ModuleInfo,
    composed: &Composed,
    kind: &ModuleKind,
) -> Vec<Problem> {
    let mut walk = Walk {
        module,
        info,
        composed,
        seen: HashSet::new(),
        found: Vec::new(),
    };
    if composed.entry_points().is_empty() {
        let called = kind.called();
        for (handle, function) in module.functions.iter() {
            if function
                .name
                .as_deref()
                .is_some_and(|name| called.contains(&name))
            {
                walk.function(handle, Vec::new());
            }
        }
    }
    let entries: Vec<usize> = (0..module.entry_points.len())
        .filter(|&index| {
            composed
                .entry_points()
                .contains(&module.entry_points[index].name)
        })
        .collect();
    for &index in &entries {
        walk.body(
            &module.entry_points[index].function,
            info.get_entry_point(index),
            &[],
        );
    }
    for &index in &entries {
        walk.samplers(info.get_entry_point(index));
    }
    walk.found
}

struct Walk<'a> {
    module: &'a Module,
    info: &'a ModuleInfo,
    composed: &'a Composed,
    seen: HashSet<(Handle<Function>, Vec<u32>)>,
    found: Vec<Problem>,
}

impl Walk<'_> {
    fn add(&mut self, span: naga::Span, message: String, hint: &str) {
        let problem = self.composed.span_problem(span, message).hint(hint);
        if !self.found.contains(&problem) {
            self.found.push(problem);
        }
    }

    fn function(&mut self, handle: Handle<Function>, depth_args: Vec<u32>) {
        if self.seen.insert((handle, depth_args.clone())) {
            let (module, info) = (self.module, self.info);
            self.body(&module.functions[handle], &info[handle], &depth_args);
        }
    }

    fn body(&mut self, function: &Function, info: &FunctionInfo, depth_args: &[u32]) {
        let mut nested = false;
        for (handle, expression) in function.expressions.iter() {
            let span = function.expressions.get_span(handle);
            if !self.composed.in_pack(span) {
                continue;
            }
            if let Some((message, hint)) = self.expression(function, info, depth_args, expression) {
                self.add(span, message, hint);
            }
            if !nested
                && nested_array(
                    &self.module.types,
                    info[handle].ty.inner_with(&self.module.types),
                )
            {
                nested = true;
                self.add(
                    span,
                    "an array of arrays is not in GLSL ES 3.00".to_owned(),
                    "use one array and compute the index into it",
                );
            }
        }
        self.calls(&function.body, function, depth_args);
    }

    fn calls(&mut self, block: &Block, function: &Function, depth_args: &[u32]) {
        for statement in block.iter() {
            match statement {
                Statement::Call {
                    function: callee,
                    arguments,
                    ..
                } => {
                    let passed = (0u32..)
                        .zip(arguments)
                        .filter(|(_, argument)| {
                            self.is_scene_depth(function, depth_args, **argument)
                        })
                        .map(|(index, _)| index)
                        .collect();
                    self.function(*callee, passed);
                }
                Statement::Block(inner) => self.calls(inner, function, depth_args),
                Statement::If { accept, reject, .. } => {
                    self.calls(accept, function, depth_args);
                    self.calls(reject, function, depth_args);
                }
                Statement::Switch { cases, .. } => {
                    for case in cases {
                        self.calls(&case.body, function, depth_args);
                    }
                }
                Statement::Loop {
                    body, continuing, ..
                } => {
                    self.calls(body, function, depth_args);
                    self.calls(continuing, function, depth_args);
                }
                _ => {}
            }
        }
    }

    fn expression(
        &self,
        function: &Function,
        info: &FunctionInfo,
        depth_args: &[u32],
        expression: &Expression,
    ) -> Option<(String, &'static str)> {
        let depth = |image: Handle<Expression>| match *info[image].ty.inner_with(&self.module.types)
        {
            TypeInner::Image {
                arrayed,
                class: ImageClass::Depth { .. },
                ..
            } => Some(arrayed),
            _ => None,
        };
        match *expression {
            Expression::ImageSample { gather: Some(_), depth_ref: Some(_), .. } => Some((
                "`textureGatherCompare` is not in GLSL ES 3.00".to_owned(),
                "sample each texel with textureSampleCompareLevel",
            )),
            Expression::ImageSample { gather: Some(_), .. } => Some((
                "`textureGather` is not in GLSL ES 3.00".to_owned(),
                "sample each texel with textureSampleLevel and nearest_clamp",
            )),
            Expression::ImageSample { image, depth_ref: None, .. } if depth(image).is_some() => Some((
                "a depth texture cannot be sampled without a comparison on WebGL2".to_owned(),
                "use textureSampleCompareLevel with shadow_compare",
            )),
            Expression::ImageSample { image, offset: Some(_), level: SampleLevel::Auto | SampleLevel::Bias(_), .. }
                if depth(image) == Some(true) =>
            {
                Some((
                    "a depth texture array sampled with an offset needs an extension WebGL2 does not have".to_owned(),
                    "use textureSampleCompareLevel",
                ))
            }
            Expression::ImageLoad { image, .. } if depth(image).is_some() => Some((
                "`textureLoad` cannot read a depth texture on WebGL2".to_owned(),
                "use textureSampleCompareLevel with shadow_compare",
            )),
            Expression::ImageLoad { image, .. } if self.is_scene_depth(function, depth_args, image) => Some((
                "`textureLoad` of `scene_depth` reads zero on WebGL2".to_owned(),
                "use textureSampleLevel with nearest_clamp",
            )),
            Expression::ImageQuery { query: ImageQuery::NumLevels, .. } => Some((
                "`textureNumLevels` is not in GLSL ES 3.00".to_owned(),
                "write the number of levels as a constant",
            )),
            Expression::Math { fun, .. } => {
                let (_, name) = MATH.iter().find(|(function, _)| *function == fun)?;
                Some((format!("`{name}` is not in GLSL ES 3.00"), "write it out with arithmetic, shifts and masks"))
            }
            _ => None,
        }
    }

    fn is_scene_depth(
        &self,
        function: &Function,
        depth_args: &[u32],
        expression: Handle<Expression>,
    ) -> bool {
        match function.expressions[expression] {
            Expression::FunctionArgument(index) => depth_args.contains(&index),
            Expression::GlobalVariable(global) => self.module.global_variables[global]
                .binding
                .as_ref()
                .is_some_and(|at| {
                    at.group == api::GLOBALS_GROUP
                        && self.composed.bindings().iter().any(|b| {
                            b.binding == at.binding && matches!(b.resource, Resource::SceneDepth)
                        })
                }),
            _ => false,
        }
    }

    fn samplers(&mut self, entry: &FunctionInfo) {
        let module = self.module;
        for (texture, global) in module.global_variables.iter() {
            let names: Vec<String> = module
                .global_variables
                .iter()
                .filter(|&(sampler, _)| {
                    entry
                        .sampling_set
                        .iter()
                        .any(|key| key.image == texture && key.sampler == sampler)
                })
                .map(|(_, sampler)| format!("`{}`", sampler.name.as_deref().unwrap_or("(unnamed)")))
                .collect();
            if names.len() < 2 {
                continue;
            }
            let message = format!(
                "`{}` is sampled through {} in one entry point, and WebGL2 has one sampler per texture",
                global.name.as_deref().unwrap_or("(unnamed)"),
                names.join(" and ")
            );
            let reached = module
                .functions
                .iter()
                .filter(|(handle, _)| self.seen.iter().any(|(seen, _)| seen == handle));
            let span = reached
                .flat_map(|(_, function)| {
                    function.expressions.iter().filter_map(move |(handle, expression)| {
                        let Expression::ImageSample { image, .. } = *expression else { return None };
                        matches!(function.expressions[image], Expression::GlobalVariable(g) if g == texture)
                            .then(|| function.expressions.get_span(handle))
                    })
                })
                .find(|&span| self.composed.in_pack(span))
                .unwrap_or_default();
            self.add(span, message, "sample it through one sampler");
        }
    }
}

fn nested_array(types: &UniqueArena<Type>, inner: &TypeInner) -> bool {
    match inner {
        TypeInner::Array { base, .. } => {
            matches!(types[*base].inner, TypeInner::Array { .. })
                || nested_array(types, &types[*base].inner)
        }
        TypeInner::Pointer { base, .. } => nested_array(types, &types[*base].inner),
        TypeInner::Struct { members, .. } => members
            .iter()
            .any(|m| nested_array(types, &types[m.ty].inner)),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use crate::shaderpack::native::caps::TierName;
    use crate::shaderpack::native::check::{Report, check};
    use crate::shaderpack::native::problem::Position;

    fn report(name: &str, files: &[(&str, &str)]) -> Report {
        let dir = std::env::temp_dir().join(format!("native_webgl_{name}_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let manifest = "format = 1\napi = \"1.0\"\nid = \"webgl\"\nname = \"WebGL\"\nversion = \"1\"\n\n\
                        [[pass]]\nid = \"show\"\nat = \"final\"\nfile = \"show.wgsl\"\n";
        for (file, text) in [("pack.toml", manifest)].iter().chain(files) {
            std::fs::write(dir.join(file), text).unwrap();
        }
        let report = check(&dir);
        let _ = std::fs::remove_dir_all(&dir);
        assert!(report.problems.is_empty(), "{report}");
        report
    }

    #[test]
    fn a_gather_in_an_import_is_reported_where_it_is() {
        let lib = "fn corners(uv: vec2<f32>) -> vec4<f32> {\n    return textureGather(0, scene_color, linear_clamp, uv);\n}\n";
        let show = "#import \"lib.wgsl\"\nfn show(in: ScreenInput) -> vec4<f32> {\n    return corners(in.uv);\n}\n";
        let report = report("gather", &[("lib.wgsl", lib), ("show.wgsl", show)]);
        assert_eq!(report.webgl2.len(), 1, "{report}");
        assert_eq!(report.webgl2[0].file, "lib.wgsl", "{report}");
        assert_eq!(
            report.webgl2[0].at,
            Some(Position::of(lib, lib.find("textureGather").unwrap())),
            "{report}"
        );
        assert_eq!(
            report.tiers,
            [TierName::Desktop, TierName::WebGpu, TierName::Android]
        );
        assert_eq!(report.json()["webgl2"][0]["line"], serde_json::json!(2));
        assert!(report.to_string().contains("not on webgl2"), "{report}");
    }

    #[test]
    fn a_function_nothing_calls_is_not_reported() {
        let show = "fn unused(x: u32) -> u32 {\n    return countOneBits(x);\n}\n\
                    fn show(in: ScreenInput) -> vec4<f32> {\n    \
                        let d = textureSampleLevel(scene_depth, nearest_clamp, in.uv, 0.0).x;\n    \
                        return textureLoad(scene_color, in.pixel, 0) * d;\n}\n";
        let report = report("uncalled", &[("show.wgsl", show)]);
        assert!(report.webgl2.is_empty(), "{report}");
        assert!(report.tiers.contains(&TierName::WebGl2), "{report}");
    }

    #[test]
    fn scene_depth_is_followed_into_a_helper() {
        let show = "fn load(map: texture_2d<f32>, p: vec2<u32>) -> vec4<f32> {\n    return textureLoad(map, p, 0);\n}\n\
                    fn plain(map: texture_2d<f32>, p: vec2<u32>) -> vec4<f32> {\n    return textureLoad(map, p, 0);\n}\n\
                    fn show(in: ScreenInput) -> vec4<f32> {\n    \
                        var c = plain(scene_color, in.pixel);\n    \
                        if c.x > 0.5 {\n        c += load(scene_depth, in.pixel);\n    }\n    \
                        return c;\n}\n";
        let report = report("depth", &[("show.wgsl", show)]);
        assert_eq!(report.webgl2.len(), 1, "{report}");
        assert_eq!(
            report.webgl2[0].at,
            Some(Position::of(show, show.find("textureLoad").unwrap())),
            "{report}"
        );
        assert!(report.webgl2[0].message.contains("scene_depth"), "{report}");
    }

    #[test]
    fn one_texture_through_two_samplers_is_reported() {
        let show = "fn show(in: ScreenInput) -> vec4<f32> {\n    \
                        let a = textureSampleLevel(scene_color, nearest_clamp, in.uv, 0.0);\n    \
                        return a + textureSampleLevel(scene_color, linear_clamp, in.uv, 0.0);\n}\n";
        let report = report("samplers", &[("show.wgsl", show)]);
        assert_eq!(report.webgl2.len(), 1, "{report}");
        assert_eq!(report.webgl2[0].at.map(|at| at.line), Some(2), "{report}");
        assert!(
            report.webgl2[0]
                .message
                .contains("`linear_clamp` and `nearest_clamp`"),
            "{report}"
        );
    }

    #[test]
    fn bit_functions_and_nested_arrays_are_reported() {
        let show = "fn show(in: ScreenInput) -> vec4<f32> {\n    \
                        var grid: array<array<f32, 2>, 2>;\n    \
                        grid[in.pixel.x % 2u][0] = f32(countOneBits(in.pixel.y));\n    \
                        return vec4<f32>(grid[0][0]);\n}\n";
        let report = report("bits", &[("show.wgsl", show)]);
        let messages: Vec<&str> = report.webgl2.iter().map(|p| p.message.as_str()).collect();
        assert_eq!(messages.len(), 2, "{report}");
        assert!(
            messages.iter().any(|m| m.contains("array of arrays")),
            "{report}"
        );
        assert!(
            messages.iter().any(|m| m.contains("countOneBits")),
            "{report}"
        );
    }
}
