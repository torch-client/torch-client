use super::Effect;
use super::config::{Source, Target, TargetRef};

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Texture {
    pub(super) size: (u32, u32),
    pub(super) persistent: Option<[f32; 4]>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Load {
    Clear([f32; 4]),
    Keep,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Slot {
    Target(usize),
    Depth,
    Image(usize),
}

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Step {
    Clear {
        texture: usize,
        color: [f32; 4],
    },
    Draw {
        effect: usize,
        pass: usize,
        inputs: Vec<Slot>,
        output: usize,
        load: Load,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Plan {
    pub(super) textures: Vec<Texture>,
    pub(super) steps: Vec<Step>,
    pub(super) result: usize,
}

fn size_of(target: &Target, screen: (u32, u32)) -> (u32, u32) {
    (
        target.width.unwrap_or(screen.0),
        target.height.unwrap_or(screen.1),
    )
}

pub(super) fn plan<'a>(
    effects: impl Iterator<Item = &'a Effect>,
    screen: (u32, u32),
    max_side: u32,
) -> Result<Plan, String> {
    let mut textures = vec![Texture {
        size: screen,
        persistent: None,
    }];
    let mut steps = Vec::new();
    let mut main = 0;

    for (e, effect) in effects.enumerate() {
        let targets = &effect.config.targets;
        for target in targets {
            let (width, height) = size_of(target, screen);
            if width.max(height) > max_side {
                return Err(format!(
                    "{}: a {width}x{height} target is over this GPU's {max_side}",
                    effect.id
                ));
            }
        }
        let mut names: Vec<Option<usize>> = targets
            .iter()
            .map(|target| {
                target.persistent.then(|| {
                    textures.push(Texture {
                        size: size_of(target, screen),
                        persistent: Some(target.clear),
                    });
                    textures.len() - 1
                })
            })
            .collect();
        let discards = effect.programs.iter().any(|p| p.discards);

        for (p, pass) in effect.config.passes.iter().enumerate() {
            let mut reads = Vec::new();
            let mut inputs = Vec::new();
            for input in &pass.inputs {
                let texture = match &input.source {
                    Source::Texture(location) => {
                        let image = effect.image_ids.iter().position(|i| i == location);
                        inputs.push(Slot::Image(
                            image.ok_or_else(|| format!("{location} is not loaded"))?,
                        ));
                        continue;
                    }
                    Source::Depth => {
                        inputs.push(Slot::Depth);
                        continue;
                    }
                    Source::Target(TargetRef::Main) => main,
                    Source::Target(TargetRef::Own(t)) => match names[*t] {
                        Some(texture) => texture,
                        None => {
                            let texture = free(
                                &mut textures,
                                size_of(&targets[*t], screen),
                                main,
                                &names,
                                &reads,
                            );
                            steps.push(Step::Clear {
                                texture,
                                color: targets[*t].clear,
                            });
                            names[*t] = Some(texture);
                            texture
                        }
                    },
                };
                reads.push(texture);
                inputs.push(Slot::Target(texture));
            }

            let (current, size, clear, persistent) = match pass.output {
                TargetRef::Main => (Some(main), screen, [0.0; 4], false),
                TargetRef::Own(t) => (
                    names[t],
                    size_of(&targets[t], screen),
                    targets[t].clear,
                    targets[t].persistent,
                ),
            };

            let output = if effect.copies[p]
                && !discards
                && !persistent
                && let [from] = reads[..]
                && textures[from].size == size
                && textures[from].persistent.is_none()
            {
                from
            } else {
                let shared = |texture: usize| {
                    let own = matches!(pass.output, TargetRef::Main);
                    (main == texture && !own)
                        || names.iter().enumerate().any(|(n, name)| {
                            *name == Some(texture) && pass.output != TargetRef::Own(n)
                        })
                };
                let output = match current {
                    Some(texture) if !reads.contains(&texture) && !shared(texture) => texture,
                    _ if persistent => {
                        return Err(format!(
                            "{}: pass {p} reads the persistent target it writes",
                            effect.id
                        ));
                    }
                    Some(_) if effect.programs[effect.pass_programs[p]].discards => {
                        return Err(format!(
                            "{}: pass {p} discards over the target it reads",
                            effect.id
                        ));
                    }
                    _ => free(&mut textures, size, main, &names, &reads),
                };
                let load = match current {
                    Some(_) if effect.programs[effect.pass_programs[p]].discards => Load::Keep,
                    Some(_) => Load::Clear([0.0; 4]),
                    None => Load::Clear(clear),
                };
                steps.push(Step::Draw {
                    effect: e,
                    pass: p,
                    inputs,
                    output,
                    load,
                });
                output
            };
            match pass.output {
                TargetRef::Main => main = output,
                TargetRef::Own(t) => names[t] = Some(output),
            }
        }
    }
    Ok(Plan {
        textures,
        steps,
        result: main,
    })
}

fn free(
    textures: &mut Vec<Texture>,
    size: (u32, u32),
    main: usize,
    names: &[Option<usize>],
    reads: &[usize],
) -> usize {
    let wanted = Texture {
        size,
        persistent: None,
    };
    let found = (0..textures.len()).find(|i| {
        textures[*i] == wanted && *i != main && !names.contains(&Some(*i)) && !reads.contains(i)
    });
    found.unwrap_or_else(|| {
        textures.push(wanted);
        textures.len() - 1
    })
}

#[cfg(test)]
mod tests {
    use super::super::config::Config;
    use super::super::{Program, compile};
    use super::*;

    fn effect(json: &str, discards: bool) -> Effect {
        let config = Config::parse(json).unwrap();
        Effect {
            id: "test".to_owned(),
            copies: config
                .passes
                .iter()
                .map(compile::is_identity_blit)
                .collect(),
            pass_programs: vec![0; config.passes.len()],
            programs: vec![Program {
                discards,
                ..Program::default()
            }],
            image_ids: Vec::new(),
            images: Vec::new(),
            config,
        }
    }

    fn pass(fragment: &str, from: &str, to: &str) -> String {
        format!(
            r#"{{"vertex_shader":"core/screenquad","fragment_shader":"{fragment}","inputs":[{{"sampler_name":"In","target":"{from}"}}],"output":"{to}","uniforms":{{"BlitConfig":[{{"type":"vec4","value":[1,1,1,1]}}]}}}}"#
        )
    }

    fn chain(targets: &str, passes: &[String]) -> String {
        format!(r#"{{"targets":{targets},"passes":[{}]}}"#, passes.join(","))
    }

    fn run(effects: &[Effect]) -> Result<Plan, String> {
        plan(effects.iter(), (640, 480), 4096)
    }

    #[test]
    fn an_identity_blit_draws_nothing() {
        let json = chain(
            r#"{"swap":{}}"#,
            &[
                pass("post/invert", "main", "swap"),
                pass("post/blit", "swap", "main"),
            ],
        );
        let plan = run(&[effect(&json, false)]).unwrap();
        assert_eq!(
            (plan.steps.len(), plan.textures.len(), plan.result),
            (1, 2, 1)
        );
        let plan = run(&[effect(&json, false), effect(&json, false)]).unwrap();
        assert_eq!(
            (plan.steps.len(), plan.textures.len(), plan.result),
            (2, 2, 0)
        );
    }

    #[test]
    fn a_pass_never_writes_what_it_reads() {
        let json = chain("{}", &[pass("post/invert", "main", "main")]);
        let plan = run(&[effect(&json, false)]).unwrap();
        assert_eq!((plan.textures.len(), plan.result), (2, 1));
        assert!(run(&[effect(&json, true)]).is_err());
        let json = chain(
            r#"{"old":{"persistent":true}}"#,
            &[pass("post/invert", "old", "old")],
        );
        assert!(run(&[effect(&json, false)]).is_err());
    }

    #[test]
    fn a_persistent_target_keeps_its_own_texture() {
        let json = chain(
            r#"{"old":{"persistent":true},"swap":{}}"#,
            &[
                pass("post/mix", "old", "swap"),
                pass("post/blit", "swap", "old"),
                pass("post/blit", "swap", "main"),
            ],
        );
        let plan = run(&[effect(&json, false)]).unwrap();
        assert_eq!(plan.steps.len(), 2);
        let Step::Draw { output, .. } = plan.steps[1] else {
            panic!("{plan:?}")
        };
        assert!(plan.textures[output].persistent.is_some());
        assert_ne!(plan.result, output);
    }

    #[test]
    fn a_target_read_first_is_cleared() {
        let json = chain(r#"{"swap":{}}"#, &[pass("post/invert", "swap", "main")]);
        let plan = run(&[effect(&json, false)]).unwrap();
        assert!(matches!(plan.steps[0], Step::Clear { .. }), "{plan:?}");
        let json = chain(
            r#"{"swap":{"width":9000}}"#,
            &[pass("post/invert", "main", "swap")],
        );
        assert!(run(&[effect(&json, false)]).is_err());
    }
}
