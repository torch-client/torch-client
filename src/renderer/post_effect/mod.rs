mod compile;
mod config;
mod plan;
mod run;

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use azalea_registry::builtin::EntityKind;
use bevy::prelude::*;
use bevy::render::extract_resource::{ExtractResource, ExtractResourcePlugin};
use bevy::render::render_resource::{ShaderStages, TextureUsages};
use bevy::shader::Shader;

use super::frame_view::FrameViewSystems;
use super::input::CameraView;
use super::{AppState, FrameView};
use crate::client::tracking;
use crate::gui::keybinds::Action;

const END_OF_FRAME: &str = "minecraft:end_of_frame";

const CLOUD_DEPTH_FAR: f32 = 2048.0;

#[derive(Debug, Default)]
struct Effect {
    id: String,
    config: config::Config,
    copies: Vec<bool>,
    pass_programs: Vec<usize>,
    programs: Vec<Program>,
    image_ids: Vec<String>,
    images: Vec<Handle<Image>>,
}

#[derive(Debug, Default)]
struct Program {
    vertex: Handle<Shader>,
    fragment: Handle<Shader>,
    bindings: Vec<Binding>,
    discards: bool,
}

#[derive(Debug)]
struct Binding {
    binding: u32,
    stages: ShaderStages,
    kind: Kind,
}

#[derive(Debug)]
enum Kind {
    Texture(String),
    Sampler(String),
    Block { name: String, size: u32 },
}

#[derive(Resource, Clone, Default, ExtractResource)]
pub(crate) struct PostChain {
    serial: u32,
    effects: Vec<Arc<Effect>>,
}

impl PostChain {
    pub(crate) fn active(&self) -> bool {
        !self.effects.is_empty()
    }

    pub(crate) fn reads_depth(&self) -> bool {
        self.effects.iter().any(|e| e.reads_depth())
    }
}

impl Effect {
    fn reads_depth(&self) -> bool {
        self.config
            .passes
            .iter()
            .flat_map(|p| &p.inputs)
            .any(|i| i.source == config::Source::Depth)
    }
}

#[derive(Resource, Clone, Copy, Default, PartialEq, ExtractResource)]
struct PostGlobals {
    camera_block: IVec3,
    camera_offset: Vec3,
    game_time: f32,
    depth_far: f32,
}

enum Slot {
    Pending,
    Ready(Arc<Effect>),
    Failed,
}

#[derive(Clone, Copy, Default, PartialEq)]
struct Asked {
    on: bool,
    server: u32,
    mob: Option<&'static str>,
    pack: bool,
}

#[derive(Resource, Default)]
struct PostEffects {
    generation: Option<u32>,
    cache: HashMap<String, Slot>,
    pending: usize,
    end_of_frame: bool,
    asked: Asked,
    spectated: Option<(i32, &'static str)>,
    spectated_on: bool,
}

type Finished = (u32, String, Result<compile::Compiled, String>);

static FINISHED: Mutex<Vec<Finished>> = Mutex::new(Vec::new());

pub(crate) fn mob_effect(kind: EntityKind) -> Option<&'static str> {
    match kind {
        EntityKind::Creeper => Some("minecraft:creeper"),
        EntityKind::Spider | EntityKind::CaveSpider => Some("minecraft:spider"),
        EntityKind::Enderman => Some("minecraft:invert"),
        _ => None,
    }
}

#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct ChoosePostEffects;

pub(crate) struct PostEffectPlugin;

impl Plugin for PostEffectPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<PostEffects>()
            .init_resource::<PostChain>()
            .init_resource::<PostGlobals>()
            .add_plugins(ExtractResourcePlugin::<PostChain>::default())
            .add_plugins(ExtractResourcePlugin::<PostGlobals>::default())
            .add_systems(
                Update,
                (
                    choose_effects
                        .in_set(ChoosePostEffects)
                        .after(FrameViewSystems),
                    keep_depth.after(ChoosePostEffects),
                ),
            );
        run::build(app);
    }
}

#[allow(clippy::too_many_arguments, reason = "one system, flat arguments")]
fn choose_effects(
    mut state: ResMut<PostEffects>,
    mut chain: ResMut<PostChain>,
    mut globals: ResMut<PostGlobals>,
    mut shaders: ResMut<Assets<Shader>>,
    mut images: ResMut<Assets<Image>>,
    gui: Res<crate::gui::GuiState>,
    camera: Res<CameraView>,
    view: Res<FrameView>,
    environment: Res<super::environment::Environment>,
    app_state: Res<State<AppState>>,
    keys: Res<ButtonInput<KeyCode>>,
    buttons: Res<ButtonInput<MouseButton>>,
) {
    let in_game = *app_state.get() == AppState::InGame;
    let state = &mut *state;
    let mut changed = false;

    let generation = super::reload::generation();
    if state.generation != Some(generation) {
        state.generation = Some(generation);
        state.cache.clear();
        state.pending = 0;
        state.end_of_frame = compile::exists(END_OF_FRAME);
        changed = true;
    }
    if state.pending > 0 {
        for (built_for, id, result) in std::mem::take(&mut *FINISHED.lock().unwrap()) {
            if built_for != generation {
                continue;
            }
            state.pending -= 1;
            changed = true;
            let slot = match result {
                Ok(compiled) => Slot::Ready(Arc::new(adopt(compiled, &mut shaders, &mut images))),
                Err(e) => {
                    crate::log_warn!("render", "post effect {id} is not drawn: {e}");
                    Slot::Failed
                }
            };
            state.cache.insert(id, slot);
        }
    }

    let spectated = view
        .spectated_effect
        .filter(|_| in_game && camera.first_person());
    if state.spectated != spectated {
        state.spectated = spectated;
        state.spectated_on = spectated.is_some();
    }
    if in_game
        && !gui.screen.is_open()
        && gui.keybinds.just(Action::SpectatorEffects, &keys, &buttons)
        && !gui.keybinds.down(Action::DebugModifier, &keys, &buttons)
    {
        state.spectated_on = !state.spectated_on;
    }

    let asked = Asked {
        on: in_game && gui.options.post_effects,
        server: tracking::post_effects_version(),
        mob: state
            .spectated
            .filter(|_| state.spectated_on)
            .map(|(_, effect)| effect),
        pack: super::terrain::pack_drawing(),
    };
    if changed || state.asked != asked {
        state.asked = asked;
        let effects = collect(state, asked, generation);
        let same = effects.len() == chain.effects.len()
            && effects
                .iter()
                .zip(&chain.effects)
                .all(|(a, b)| Arc::ptr_eq(a, b));
        if !same {
            chain.effects = effects;
            chain.serial = chain.serial.wrapping_add(1);
        }
    }

    if chain.active() {
        let block = view.camera_world.floor();
        globals.set_if_neq(PostGlobals {
            camera_block: block.as_ivec3(),
            camera_offset: (block - view.camera_world).as_vec3(),
            game_time: ((view.game_time % 24000) as f32 + view.world_partial) / 24000.0,
            depth_far: (environment.render_distance as f32 * 64.0).max(CLOUD_DEPTH_FAR),
        });
    }
}

fn keep_depth(
    chain: Res<PostChain>,
    mut cameras: Query<&mut Camera3d, With<super::hand::HandCamera>>,
) {
    let bit = TextureUsages::TEXTURE_BINDING.bits();
    let wanted = chain.reads_depth();
    for mut camera in &mut cameras {
        if (camera.depth_texture_usages.0 & bit != 0) != wanted {
            camera.depth_texture_usages.0 ^= bit;
        }
    }
}

fn collect(state: &mut PostEffects, asked: Asked, generation: u32) -> Vec<Arc<Effect>> {
    if !asked.on {
        return Vec::new();
    }
    let mut ids: Vec<String> = Vec::new();
    ids.extend(state.end_of_frame.then(|| END_OF_FRAME.to_owned()));
    ids.extend(tracking::post_effects());
    ids.extend(asked.mob.map(str::to_owned));

    let mut effects = Vec::with_capacity(ids.len());
    for id in ids {
        match state.cache.get(&id) {
            Some(Slot::Ready(effect)) if asked.pack && effect.reads_depth() => {
                crate::log_warn_once!(
                    "render",
                    "post effect {id} reads depth, which a shader pack leaves none of"
                );
            }
            Some(Slot::Ready(effect)) => effects.push(effect.clone()),
            Some(Slot::Pending | Slot::Failed) => {}
            None => {
                let slot = if start(id.clone(), generation) {
                    state.pending += 1;
                    Slot::Pending
                } else {
                    Slot::Failed
                };
                state.cache.insert(id, slot);
            }
        }
    }
    effects
}

fn start(id: String, generation: u32) -> bool {
    let work = move || {
        let result = compile::effect(&id);
        FINISHED.lock().unwrap().push((generation, id, result));
    };
    #[cfg(target_arch = "wasm32")]
    {
        work();
        true
    }
    #[cfg(not(target_arch = "wasm32"))]
    match std::thread::Builder::new()
        .name("post-effect".into())
        .spawn(work)
    {
        Ok(_) => true,
        Err(e) => {
            crate::log_error!("render", "could not start compiling a post effect: {e}");
            false
        }
    }
}

fn adopt(
    compiled: compile::Compiled,
    shaders: &mut Assets<Shader>,
    images: &mut Assets<Image>,
) -> Effect {
    let mut effect = compiled.effect;
    for (program, (vertex, fragment)) in effect.programs.iter_mut().zip(compiled.shaders) {
        program.vertex = shaders.add(vertex);
        program.fragment = shaders.add(fragment);
    }
    effect.images = compiled
        .images
        .into_iter()
        .map(|image| images.add(image))
        .collect();
    effect
}
