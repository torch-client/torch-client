use bevy::asset::{RenderAssetUsages, embedded_asset};
use bevy::camera::visibility::{NoFrustumCulling, RenderLayers};
use bevy::camera::{ClearColorConfig, RenderTarget};
use bevy::mesh::{Indices, Mesh, PrimitiveTopology};
use bevy::prelude::*;
use bevy::render::extract_resource::{ExtractResource, ExtractResourcePlugin};
use bevy::render::render_resource::TextureFormat;

use crate::gui::benchmark::{BUDGET_MS, GpuResult};
use crate::renderer::scene_layer::{LayerKind, SceneLayer};
use crate::renderer::systems::{CameraStart, scene_camera};

const TILE: i32 = 256;
const MAX_COPIES: u32 = 1024;
const FIRST_SETTLE_FRAMES: u32 = 60;
const SETTLE_FRAMES: u32 = 20;
const FIRST_SETTLE_MS: f32 = 1000.0;
const SAMPLES: usize = 30;
const STEP_CAP_MS: f32 = 4000.0;
const BISECT_STEPS: u32 = 4;
const BASELINE_SHARE: f32 = 0.8;

const BENCH_LAYER: usize = 8;
const BENCH_CAMERA_ORDER: isize = 10;
const TARGET: UVec2 = UVec2::new(1920, 1080);
const SKY: LinearRgba = LinearRgba::new(0.36, 0.52, 0.86, 1.0);
const FOG_START: f32 = 600.0;
const FOG_END: f32 = 3000.0;

#[derive(Component)]
pub(crate) struct BenchmarkCamera;

#[derive(Resource, Clone, Default, ExtractResource)]
pub(crate) struct BenchImage(pub Option<Handle<Image>>);

const TURN_RATE: f32 = 0.1;
const PITCH: f32 = -0.5;

pub(super) fn build(app: &mut App) {
    embedded_asset!(app, "benchmark.wgsl");
    app.init_resource::<BenchImage>()
        .add_plugins(ExtractResourcePlugin::<BenchImage>::default())
        .add_systems(Update, turn_camera);
}

fn turn_camera(
    time: Res<Time<bevy::time::Real>>,
    mut cameras: Query<&mut Transform, With<BenchmarkCamera>>,
    mut yaw: Local<f32>,
) {
    for mut transform in &mut cameras {
        *yaw = (*yaw + TURN_RATE * time.delta_secs()) % std::f32::consts::TAU;
        transform.rotation = Quat::from_rotation_y(*yaw) * Quat::from_rotation_x(PITCH);
    }
}

pub(super) struct GpuRun {
    camera: Entity,
    tiles: Entity,
    tile_triangles: u64,
    ramp: Ramp,
}

impl GpuRun {
    pub fn start(
        commands: &mut Commands,
        meshes: &mut Assets<Mesh>,
        images: &mut Assets<Image>,
    ) -> Self {
        let (tile, tile_triangles) = tile_mesh();
        let mut layer = SceneLayer::new(LayerKind::Benchmark, Some(meshes.add(tile)));
        layer.params[0] = SKY.to_vec4();
        layer.params[1] = Vec4::new(FOG_START, FOG_END, 0.0, 0.0);
        let tiles = commands
            .spawn((layer, NoFrustumCulling, RenderLayers::layer(BENCH_LAYER)))
            .id();
        let image = images.add(Image::new_target_texture(
            TARGET.x,
            TARGET.y,
            TextureFormat::Rgba8UnormSrgb,
            None,
        ));
        let centre = TILE as f32 / 2.0;
        let camera = commands
            .spawn((
                BenchmarkCamera,
                scene_camera(
                    BENCH_CAMERA_ORDER,
                    ClearColorConfig::Custom(Color::LinearRgba(SKY)),
                    CameraStart::Active,
                    BENCH_LAYER,
                ),
                RenderTarget::Image(image.clone().into()),
                Projection::Perspective(PerspectiveProjection {
                    fov: 70.0_f32.to_radians(),
                    near: 0.1,
                    far: 16.0 * TILE as f32 * 2.0,
                    ..default()
                }),
                Transform::from_xyz(centre, 120.0, centre)
                    .with_rotation(Quat::from_rotation_x(PITCH)),
            ))
            .id();
        commands.insert_resource(BenchImage(Some(image)));
        Self {
            camera,
            tiles,
            tile_triangles,
            ramp: Ramp::new(),
        }
    }

    pub fn frame(&mut self, commands: &mut Commands, frame_ms: f32) -> Option<GpuResult> {
        let median = self.ramp.step.feed(frame_ms)?;
        match self.ramp.finish_step(median) {
            Next::Count(count) => {
                let count = count.min(MAX_COPIES);
                commands
                    .entity(self.tiles)
                    .entry::<SceneLayer>()
                    .and_modify(move |mut layer| layer.instances = count);
                None
            }
            Next::Unmeasurable(baseline_ms) => Some(GpuResult::Unmeasurable { baseline_ms }),
            Next::Load { load, at_cap } => Some(GpuResult::Measured {
                load,
                triangles_per_frame: (f64::from(load) * self.tile_triangles as f64) as u64,
                at_cap,
                baseline_ms: self.ramp.baseline_ms,
                steps: self.ramp.steps_done,
            }),
        }
    }

    pub fn progress(&self) -> f32 {
        self.ramp.progress()
    }

    pub fn teardown(self, commands: &mut Commands) {
        commands.insert_resource(BenchImage(None));
        commands.entity(self.camera).try_despawn();
        commands.entity(self.tiles).try_despawn();
    }
}

fn column(x: i32, z: i32) -> i32 {
    if !(0..TILE).contains(&x) || !(0..TILE).contains(&z) {
        return 0;
    }
    2 + (super::hash(x >> 4, 0, z >> 4, 11) % 12) as i32
        + (super::hash(x >> 1, 0, z >> 1, 12) % 3) as i32
}

fn tile_mesh() -> (Mesh, u64) {
    let mut b = Builder::default();
    for x in 0..TILE {
        for z in 0..TILE {
            let h = column(x, z);
            let t = (h as f32 / 16.0).clamp(0.0, 1.0);
            let top = [0.30 + 0.32 * t, 0.52 + 0.06 * t, 0.20 + 0.36 * t, 1.0];
            let side = [top[0] * 0.8, top[1] * 0.8, top[2] * 0.8, 1.0];
            let (x0, x1, z0, z1, y) =
                (x as f32, (x + 1) as f32, z as f32, (z + 1) as f32, h as f32);
            b.quad(
                [[x0, y, z0], [x0, y, z1], [x1, y, z1], [x1, y, z0]],
                Vec3::Y,
                top,
            );
            for (dx, dz) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                let low = column(x + dx, z + dz);
                if low >= h {
                    continue;
                }
                let y0 = low as f32;
                let normal = Vec3::new(dx as f32, 0.0, dz as f32);
                let corners = if dx != 0 {
                    let a = if dx > 0 { x1 } else { x0 };
                    [[a, y0, z0], [a, y, z0], [a, y, z1], [a, y0, z1]]
                } else {
                    let a = if dz > 0 { z1 } else { z0 };
                    [[x0, y0, a], [x0, y, a], [x1, y, a], [x1, y0, a]]
                };
                b.quad(corners, normal, side);
            }
        }
    }
    let triangles = (b.indices.len() / 3) as u64;
    let mut mesh = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::RENDER_WORLD,
    );
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, b.positions);
    mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, b.normals);
    mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, b.colors);
    mesh.insert_indices(Indices::U32(b.indices));
    (mesh, triangles)
}

#[derive(Default)]
struct Builder {
    positions: Vec<[f32; 3]>,
    normals: Vec<[f32; 3]>,
    colors: Vec<[f32; 4]>,
    indices: Vec<u32>,
}

impl Builder {
    fn quad(&mut self, corners: [[f32; 3]; 4], normal: Vec3, color: [f32; 4]) {
        let base = self.positions.len() as u32;
        let [p0, p1, p2, _] = corners.map(Vec3::from);
        let ccw = (p1 - p0).cross(p2 - p0).dot(normal) > 0.0;
        let order: [u32; 6] = if ccw {
            [0, 1, 2, 0, 2, 3]
        } else {
            [0, 2, 1, 0, 3, 2]
        };
        self.positions.extend(corners);
        self.normals.extend([normal.to_array(); 4]);
        self.colors.extend([color; 4]);
        self.indices.extend(order.map(|i| base + i));
    }
}

struct Step {
    count: u32,
    settle: u32,
    settle_total: u32,
    settle_ms: f32,
    elapsed_ms: f32,
    frames: u32,
    samples: Vec<f32>,
}

impl Step {
    fn new(count: u32, first: bool) -> Self {
        let settle = if first {
            FIRST_SETTLE_FRAMES
        } else {
            SETTLE_FRAMES
        };
        Self {
            count,
            settle,
            settle_total: settle,
            settle_ms: if first { FIRST_SETTLE_MS } else { 0.0 },
            elapsed_ms: 0.0,
            frames: 0,
            samples: Vec::with_capacity(SAMPLES),
        }
    }

    fn feed(&mut self, ms: f32) -> Option<f32> {
        self.elapsed_ms += ms;
        self.frames += 1;
        if self.settle > 0 || self.elapsed_ms < self.settle_ms {
            self.settle = self.settle.saturating_sub(1);
        } else {
            self.samples.push(ms);
        }
        if self.samples.len() < SAMPLES && self.elapsed_ms < STEP_CAP_MS {
            return None;
        }
        if self.samples.is_empty() {
            self.samples.push(ms);
        }
        Some(median(&mut self.samples))
    }

    fn fraction(&self) -> f32 {
        let by_frames = self.frames as f32 / (self.settle_total as usize + SAMPLES) as f32;
        let by_time = self.elapsed_ms / STEP_CAP_MS;
        by_frames.max(by_time).min(0.99)
    }
}

fn median(samples: &mut [f32]) -> f32 {
    samples.sort_unstable_by(f32::total_cmp);
    let mid = samples.len() / 2;
    if samples.len() % 2 == 0 {
        (samples[mid - 1] + samples[mid]) / 2.0
    } else {
        samples[mid]
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Search {
    Baseline,
    Doubling,
    Bisect,
}

enum Next {
    Count(u32),
    Unmeasurable(f32),
    Load { load: f32, at_cap: bool },
}

struct Ramp {
    search: Search,
    step: Step,
    under: (u32, f32),
    over: (u32, f32),
    bisect_left: u32,
    steps_done: u32,
    baseline_ms: f32,
}

impl Ramp {
    fn new() -> Self {
        Self {
            search: Search::Baseline,
            step: Step::new(1, true),
            under: (1, 0.0),
            over: (MAX_COPIES, 0.0),
            bisect_left: BISECT_STEPS,
            steps_done: 0,
            baseline_ms: 0.0,
        }
    }

    fn finish_step(&mut self, median: f32) -> Next {
        let count = self.step.count;
        self.steps_done += 1;
        match self.search {
            Search::Baseline => {
                if median > BASELINE_SHARE * BUDGET_MS {
                    return Next::Unmeasurable(median);
                }
                self.baseline_ms = median;
                self.under = (count, median);
                self.search = Search::Doubling;
                self.begin(count * 2)
            }
            Search::Doubling => {
                if median > BUDGET_MS {
                    self.over = (count, median);
                    self.search = Search::Bisect;
                    return self.bisect();
                }
                self.under = (count, median);
                if count >= MAX_COPIES {
                    return Next::Load {
                        load: MAX_COPIES as f32,
                        at_cap: true,
                    };
                }
                self.begin((count * 2).min(MAX_COPIES))
            }
            Search::Bisect => {
                if median > BUDGET_MS {
                    self.over = (count, median);
                } else {
                    self.under = (count, median);
                }
                self.bisect_left -= 1;
                self.bisect()
            }
        }
    }

    fn bisect(&mut self) -> Next {
        let (under, under_ms) = self.under;
        let (over, over_ms) = self.over;
        let mid = (under + over) / 2;
        if self.bisect_left == 0 || mid == under {
            let t = if over_ms > under_ms {
                ((BUDGET_MS - under_ms) / (over_ms - under_ms)).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let load = under as f32 + (over - under) as f32 * t;
            return Next::Load {
                load,
                at_cap: false,
            };
        }
        self.begin(mid)
    }

    fn begin(&mut self, count: u32) -> Next {
        self.step = Step::new(count, false);
        Next::Count(count)
    }

    fn progress(&self) -> f32 {
        let remaining = match self.search {
            Search::Baseline => 1 + MAX_COPIES.ilog2() + BISECT_STEPS,
            Search::Doubling => MAX_COPIES.ilog2() - self.step.count.ilog2() + 1 + BISECT_STEPS,
            Search::Bisect => self.bisect_left,
        };
        let done = self.steps_done as f32 + self.step.fraction();
        (done / (self.steps_done + remaining).max(1) as f32).clamp(0.0, 1.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(cost: impl Fn(u32) -> f32) -> (Next, Vec<u32>) {
        let mut ramp = Ramp::new();
        let mut counts = vec![1];
        loop {
            let ms = cost(ramp.step.count);
            if let Some(median) = ramp.step.feed(ms) {
                match ramp.finish_step(median) {
                    Next::Count(c) => counts.push(c),
                    other => return (other, counts),
                }
            }
        }
    }

    #[test]
    fn a_linear_cost_lands_on_the_budget() {
        let (next, counts) = run(|c| 5.0 + 0.1 * c as f32);
        assert_eq!(&counts[..10], &[1, 2, 4, 8, 16, 32, 64, 128, 256, 512]);
        let Next::Load { load, at_cap } = next else {
            panic!("no load")
        };
        assert!(!at_cap);
        assert!((load - 300.0).abs() < 1.0, "{load}");
    }

    #[test]
    fn a_cheap_scene_stops_at_the_cap() {
        let (next, _) = run(|_| 2.0);
        assert!(matches!(next, Next::Load { at_cap: true, .. }));
    }

    #[test]
    fn a_slow_baseline_is_unmeasurable() {
        let (next, counts) = run(|_| 30.0);
        assert_eq!(counts, vec![1]);
        assert!(matches!(next, Next::Unmeasurable(ms) if ms == 30.0));
    }
}
