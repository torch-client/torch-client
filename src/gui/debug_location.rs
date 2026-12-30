use azalea::block::fluid_state::{FluidKind, FluidState};
use azalea::block::{BlockState, BlockTrait};
use azalea::physics::clip::{BlockShapeType, ClipContext, FluidPickType, clip};
use azalea_core::heightmap_kind::HeightmapKind;
use azalea_core::position::{BlockPos, Vec3};
use azalea_registry::DataRegistry;
use azalea_registry::builtin::{BlockKind, Fluid, ItemKind};
use azalea_world::World;

use crate::gui::ScreenCtx;
use crate::gui::hud::{facing_from_bevy_yaw, facing_towards};
use crate::gui::painter::Painter;
use crate::modules::sent::{Look, view_vector};
use crate::session::{SessionState, WorldRun};
use crate::text::{LINE_HEIGHT, Span, Style, parse_formatted_from};
use crate::util::mth::wrap_degrees;

const PLATE: u32 = 0x9050_5050;
const TEXT: u32 = 0xE0_E0E0;
const RANGE: f64 = 20.0;
const DAY_TICKS: f64 = 24_000.0;
const TAG_ROWS: usize = 8;

const HEIGHTMAPS: [(&str, HeightmapKind); 3] = [
    ("S", HeightmapKind::WorldSurface),
    ("M", HeightmapKind::MotionBlocking),
    ("ML", HeightmapKind::MotionBlockingNoLeaves),
];

pub struct FromSession {
    brand: Option<String>,
    dimension: Option<String>,
    pub zoom_seed: Option<i64>,
    tick_rate: f32,
    speed: f64,
    entity: Option<&'static str>,
}

impl FromSession {
    pub fn read(s: &SessionState) -> FromSession {
        let moved = |i: usize| (s.player_pos[i] - s.player_pos_prev[i]).powi(2);
        FromSession {
            brand: s.server_info.brand.clone(),
            dimension: s.server_info.dimension.clone(),
            zoom_seed: s.server_info.hashed_seed,
            tick_rate: s.tick_rate.0,
            speed: (moved(0) + moved(1) + moved(2)).sqrt(),
            entity: s.crosshair_entity_type,
        }
    }
}

struct Target {
    pos: BlockPos,
    id: String,
    properties: Vec<(&'static str, String)>,
    tags: Vec<String>,
}

#[derive(Default)]
pub struct FromWorld {
    biome: Option<String>,
    light: Option<(u8, u8)>,
    heights: [Option<i32>; 3],
    block: Option<Target>,
    fluid: Option<Target>,
}

impl FromWorld {
    pub fn read(
        feet: [f64; 3],
        eye: [f64; 3],
        look: Look,
        zoom_seed: Option<i64>,
    ) -> Option<FromWorld> {
        let world = crate::client::tracking::current_world()
            .lock()
            .unwrap()
            .clone()?;
        let world = world.try_read()?;
        let at = block_pos(feet);
        Some(FromWorld {
            biome: biome(&world, at, zoom_seed),
            light: crate::client::worldsync::light_at(at.x, at.y, at.z),
            heights: HEIGHTMAPS.map(|(_, kind)| {
                crate::renderer::particles::column_height(&world, [at.x, at.y, at.z], kind)
                    .map(|y| y - 1)
            }),
            block: hit(&world, eye, look, FluidPickType::None)
                .and_then(|pos| block_target(&world, pos)),
            fluid: hit(&world, eye, look, FluidPickType::Any)
                .and_then(|pos| fluid_target(&world, pos)),
        })
    }
}

fn block_pos(p: [f64; 3]) -> BlockPos {
    let [x, y, z] = p.map(|v| v.floor() as i32);
    BlockPos { x, y, z }
}

fn biome(world: &World, at: BlockPos, zoom_seed: Option<i64>) -> Option<String> {
    let (min, top) = (
        world.chunks.min_y(),
        world.chunks.min_y() + world.chunks.height() as i32,
    );
    if !(min..top).contains(&at.y) {
        return None;
    }
    let cell = match zoom_seed {
        Some(seed) => {
            let [x, y, z] = crate::util::biome_zoom::zoomed_quart(seed, at.x, at.y, at.z);
            BlockPos {
                x: x << 2,
                y: (y << 2).clamp(min, top - 1),
                z: z << 2,
            }
        }
        None => at,
    };
    let biome = world.chunks.get_biome(cell)?;
    world
        .registries
        .protocol_id_to_identifier(
            azalea::Identifier::from("worldgen/biome"),
            biome.protocol_id(),
        )
        .map(ToString::to_string)
}

fn hit(
    world: &World,
    eye: [f64; 3],
    look: Look,
    fluid_pick_type: FluidPickType,
) -> Option<BlockPos> {
    let dir = view_vector(look);
    let to: [f64; 3] = std::array::from_fn(|i| eye[i] + dir[i] * RANGE);
    let hit = clip(
        &world.chunks,
        ClipContext {
            from: Vec3::new(eye[0], eye[1], eye[2]),
            to: Vec3::new(to[0], to[1], to[2]),
            block_shape_type: BlockShapeType::Outline,
            fluid_pick_type,
            held_item: ItemKind::Air,
            entity: None,
        },
    );
    (!hit.miss).then_some(hit.block_pos)
}

fn block_target(world: &World, pos: BlockPos) -> Option<Target> {
    let state: BlockState = world.chunks.get_block_state(pos)?;
    let kind = BlockKind::from(state);
    let mut properties: Vec<(&'static str, String)> = Box::<dyn BlockTrait>::from(state)
        .property_map()
        .into_iter()
        .map(|(name, value)| (name, value.to_owned()))
        .collect();
    properties.sort_unstable();
    Some(Target {
        pos,
        id: kind.to_str().to_owned(),
        properties,
        tags: crate::client::block_tags::of_block(kind),
    })
}

fn fluid_target(world: &World, pos: BlockPos) -> Option<Target> {
    let state = FluidState::from(world.chunks.get_block_state(pos)?);
    let source = state.is_source();
    let kind = match (state.kind, source) {
        (FluidKind::Empty, _) => return None,
        (FluidKind::Water, true) => Fluid::Water,
        (FluidKind::Water, false) => Fluid::FlowingWater,
        (FluidKind::Lava, true) => Fluid::Lava,
        (FluidKind::Lava, false) => Fluid::FlowingLava,
    };
    let mut properties = vec![("falling", state.falling.to_string())];
    if !source {
        properties.push(("level", state.amount.to_string()));
    }
    Some(Target {
        pos,
        id: kind.to_str().to_owned(),
        properties,
        tags: crate::client::block_tags::of_fluid(kind),
    })
}

pub struct DebugLocation {
    pub pos: [f64; 3],
    pub yaw: f32,
    pub pitch: f32,
    pub day_ticks: f64,
    pub run: WorldRun,
    pub session: FromSession,
    pub world: FromWorld,
}

type Line = Vec<Span>;

fn line(text: impl Into<String>) -> Line {
    vec![Span::colored(text, TEXT)]
}

fn heading(text: String) -> Line {
    vec![Span {
        text,
        style: Style {
            underline: true,
            ..Style::colored(TEXT)
        },
    }]
}

pub fn draw(p: &mut Painter, ctx: &ScreenCtx, camera_yaw: f32, location: Option<&DebugLocation>) {
    let Some(l) = location else {
        draw_lines(
            p,
            ctx,
            &[
                line("Position and target: N/A outside a world"),
                line("F3+0 for shortcuts"),
            ],
            false,
        );
        return;
    };
    let rows = ((ctx.vh - 2.0) / LINE_HEIGHT).max(0.0) as usize;
    draw_lines(p, ctx, &left_lines(l, camera_yaw), true);
    draw_lines(p, ctx, &right_lines(l, rows), false);
}

fn left_lines(l: &DebugLocation, camera_yaw: f32) -> Vec<Line> {
    let [x, y, z] = l.pos;
    let feet = block_pos(l.pos);
    let (cx, cy, cz) = (feet.x >> 4, feet.y >> 4, feet.z >> 4);
    let facing = facing_from_bevy_yaw(camera_yaw);
    let (s, w) = (&l.session, &l.world);
    let unknown = || "??".to_owned();

    let mut lines = vec![
        line(format!("XYZ: {x:.3} / {y:.5} / {z:.3}")),
        line(format!("Block: {} {} {}", feet.x, feet.y, feet.z)),
        line(format!(
            "Chunk: {cx} {cy} {cz} [{} {} in r.{}.{}.mca]",
            cx & 31,
            cz & 31,
            cx >> 5,
            cz >> 5
        )),
        line(format!(
            "Facing: {} ({}) ({:.1} / {:.1})",
            facing.name(),
            facing_towards(facing),
            wrap_degrees(l.yaw),
            wrap_degrees(l.pitch)
        )),
        line(format!("Speed: {:.3} blocks/tick", s.speed)),
        Line::new(),
        line(format!(
            "Dimension: {}",
            s.dimension.clone().unwrap_or_else(unknown)
        )),
        line(format!(
            "Biome: {}",
            w.biome.clone().unwrap_or_else(unknown)
        )),
        line(match w.light {
            Some((block, sky)) => format!(
                "Client Light: {} ({sky} sky, {block} block)",
                block.max(sky)
            ),
            None => "Client Light: ?? (?? sky, ?? block)".to_owned(),
        }),
    ];
    let mut heights = "CH".to_owned();
    for ((name, _), height) in HEIGHTMAPS.iter().zip(w.heights) {
        heights += &format!(
            " {name}: {}",
            height.map_or_else(unknown, |y| y.to_string())
        );
    }
    lines.push(line(heights));
    lines.push(line(format!("Day #{}", (l.day_ticks / DAY_TICKS) as i64)));
    lines.push(Line::new());

    let status = match (l.run.frozen, l.run.runs) {
        (true, true) => " (frozen - stepping)",
        (true, false) => " (frozen)",
        (false, _) => "",
    };
    let mut server = line("\"");
    server.extend(parse_formatted_from(
        s.brand.as_deref().unwrap_or("??"),
        Style::colored(TEXT),
    ));
    server.push(Span::colored(format!("\" server{status}"), TEXT));
    lines.push(server);
    lines.push(line(format!(
        "Tick rate: {:.1} (measured {:.1})",
        s.tick_rate,
        crate::client::tps::tick_rate()
    )));
    lines.push(Line::new());
    lines.push(line("F3+0 for shortcuts"));
    lines
}

fn right_lines(l: &DebugLocation, rows: usize) -> Vec<Line> {
    let targets: Vec<(&str, &Target)> = [("Block", &l.world.block), ("Fluid", &l.world.fluid)]
        .into_iter()
        .filter_map(|(name, target)| target.as_ref().map(|t| (name, t)))
        .collect();
    let fixed: usize = targets
        .iter()
        .map(|(_, t)| 3 + t.properties.len())
        .sum::<usize>()
        + if l.session.entity.is_some() { 2 } else { 0 };
    let room = (rows.saturating_sub(fixed) / targets.len().max(1)).min(TAG_ROWS);

    let mut lines = Vec::new();
    for (name, t) in targets {
        lines.push(heading(format!(
            "Targeted {name}: {}, {}, {}",
            t.pos.x, t.pos.y, t.pos.z
        )));
        lines.push(line(t.id.as_str()));
        for (property, value) in &t.properties {
            let color = match value.as_str() {
                "true" => crate::text::GREEN,
                "false" => crate::text::RED,
                _ => TEXT,
            };
            lines.push(vec![
                Span::colored(format!("{property}: "), TEXT),
                Span::colored(value.as_str(), color),
            ]);
        }
        let shown = if t.tags.len() <= room {
            room
        } else {
            room.saturating_sub(1)
        };
        lines.extend(t.tags.iter().take(shown).map(|tag| line(format!("#{tag}"))));
        if t.tags.len() > shown && room > 0 {
            lines.push(line(format!("+{} more tags", t.tags.len() - shown)));
        }
        lines.push(Line::new());
    }
    if let Some(entity) = l.session.entity {
        lines.push(heading("Targeted Entity".to_owned()));
        lines.push(line(entity));
    }
    lines
}

fn draw_lines(p: &mut Painter, ctx: &ScreenCtx, lines: &[Line], left: bool) {
    let placed: Vec<(f32, f32, f32, &Line)> = lines
        .iter()
        .enumerate()
        .filter(|(_, line)| !line.is_empty())
        .map(|(i, line)| {
            let width = p.atlas.font.width(line);
            let x = if left {
                2.0
            } else {
                (ctx.vw - 2.0 - width).floor()
            };
            (x, 2.0 + LINE_HEIGHT * i as f32, width, line)
        })
        .collect();
    for &(x, y, width, _) in &placed {
        p.fill(x - 1.0, y - 1.0, width + 2.0, LINE_HEIGHT, PLATE);
    }
    for (x, y, _, line) in placed {
        p.text(line, x, y, false);
    }
}
