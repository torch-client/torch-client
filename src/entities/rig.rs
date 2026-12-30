use super::*;

pub(super) struct SingleNode {
    pub(super) node: Entity,
    copies: Vec<Entity>,
    pub(super) key: GeomKey,
    pub(super) display: Transform,
    pub(super) bounds: Option<(Vec3, Vec3)>,
    pub(super) material: Option<Handle<EntityMaterial>>,
    collapsed: bool,
    pub(super) held: Option<Box<crate::renderer::anim::HeldItem>>,
    branch: u64,
}

impl SingleNode {
    pub(super) fn new(node: Entity, copies: Vec<Entity>, collapsed: bool) -> SingleNode {
        SingleNode {
            node,
            copies,
            key: GeomKey::Unresolved,
            display: Transform::IDENTITY,
            bounds: None,
            material: None,
            collapsed,
            held: None,
            branch: 0,
        }
    }
}

#[cfg(feature = "skins")]
type WornSkins<'w> = Option<ResMut<'w, crate::renderer::skin::SkinTextures>>;
#[cfg(not(feature = "skins"))]
type WornSkins<'w> = Option<Res<'w, NoSkins>>;
#[cfg(not(feature = "skins"))]
#[derive(Resource)]
struct NoSkins;

#[cfg(feature = "skins")]
fn worn_skin(
    skins: &mut WornSkins,
    entity_images: &mut EntityImages,
    images: &mut Assets<Image>,
    geom: &ItemGeom,
    st: &EntityState,
) -> Option<Handle<Image>> {
    if !matches!(geom.anchor, Some(Anchor::Head(_))) {
        return None;
    }
    let skin = st.extras.head.profile_skin.as_ref()?;
    skins.as_mut()?.profile_texture(skin, entity_images, images)
}
#[cfg(not(feature = "skins"))]
fn worn_skin(
    _skins: &mut WornSkins,
    _entity_images: &mut EntityImages,
    _images: &mut Assets<Image>,
    _geom: &ItemGeom,
    _st: &EntityState,
) -> Option<Handle<Image>> {
    None
}

#[derive(PartialEq)]
pub(super) enum GeomKey {
    Unresolved,
    Named(Box<str>),
    Block(BlockRef),
}

impl GeomKey {
    fn resolved(&self) -> bool {
        match self {
            GeomKey::Unresolved => false,
            GeomKey::Named(name) => !name.is_empty(),
            GeomKey::Block(_) => true,
        }
    }

    fn is_named(&self, name: &str) -> bool {
        matches!(self, GeomKey::Named(held) if &**held == name)
    }
}

pub(super) enum RigBody {
    Baked(BakedRig),
    Single(SingleNode),
}

pub(super) struct BakedRig {
    pub(super) node: Entity,
    pub(super) mesh: Option<Handle<Mesh>>,
    pub(super) baked: Option<BakedPose>,
}

#[derive(PartialEq)]
pub(super) struct BakedPose {
    pub(super) states: Vec<PartState>,
    pub(super) base: Mat4,
}

pub(super) struct LayerRig {
    pub(super) spec: usize,
    pose_root: Entity,
    pub(super) extra: Entity,
    pub(super) hook: Entity,
    pub(super) body: RigBody,
    pub(super) texture: TexturePath,
    pub(super) material: Option<Handle<EntityMaterial>>,
    pub(super) tex: Option<Handle<Image>>,
    pub(super) blend: Option<Blend>,
    pub(super) lit: Lit,
    pub(super) glint: Vec4,
    pub(super) states: Vec<PartState>,
    pub(super) glow: u32,
    outline_only: bool,
}

impl LayerRig {
    pub(super) fn new(spec: usize, node: Entity, body: RigBody) -> LayerRig {
        LayerRig {
            spec,
            pose_root: node,
            extra: node,
            hook: node,
            body,
            texture: TexturePath::Borrowed(""),
            material: None,
            tex: None,
            blend: None,
            lit: Lit::full_bright(),
            glint: Vec4::ZERO,
            states: Vec::new(),
            glow: 0,
            outline_only: false,
        }
    }
}

pub(super) struct EntityRig {
    pub(super) kind: EntityKind,
    pub(super) carried: Option<Carried>,
    pub(super) layers: Vec<Option<LayerRig>>,
}

#[derive(Resource, Default)]
pub struct EntityRigs {
    pub(super) live: HashMap<i32, EntityRig>,
    pub(crate) displays: block_displays::BlockDisplays,
}

impl EntityRigs {
    pub fn contains(&self, id: i32) -> bool {
        self.live.contains_key(&id)
    }

    pub fn len(&self) -> usize {
        self.live.len() + self.displays.len()
    }

    #[cfg(cem)]
    pub(crate) fn despawn_all(&mut self, commands: &mut Commands) {
        for (_, rig) in self.live.drain() {
            for layer in rig.layers.iter().flatten() {
                commands.entity(layer.pose_root).despawn();
            }
        }
    }

    #[cfg(feature = "shader_support")]
    pub(crate) fn roots(&self) -> impl Iterator<Item = (Entity, EntityKind)> + '_ {
        self.live.values().flat_map(|rig| {
            rig.layers
                .iter()
                .flatten()
                .map(move |layer| (layer.pose_root, rig.kind))
        })
    }
}

#[derive(Component)]
pub struct EntityRigNode;

#[derive(Resource, Default)]
pub struct CarriedEntities(pub Vec<EntityState>);

#[derive(SystemSet, Clone, PartialEq, Eq, Hash, Debug)]
pub struct EntitySync;

pub struct EntityPlugin;

impl Plugin for EntityPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<EntityAssets>()
            .init_resource::<EntityRigs>()
            .init_resource::<CarriedEntities>()
            .init_resource::<crate::renderer::maps::MapTextures>()
            .insert_resource(Registry::build())
            .add_systems(
                Update,
                (
                    crate::renderer::maps::upload_maps,
                    sync_entities.in_set(EntitySync),
                )
                    .chain()
                    .after(crate::renderer::FrameViewSystems)
                    .run_if(in_state(crate::renderer::AppState::InGame)),
            )
            .add_systems(
                OnExit(crate::renderer::AppState::InGame),
                block_displays::forget_block_displays,
            );
        let pose = block_displays::pose_block_displays
            .after(bevy::camera::visibility::VisibilitySystems::CheckVisibility)
            .run_if(in_state(crate::renderer::AppState::InGame));
        #[cfg(feature = "budget")]
        let pose = pose.after(crate::renderer::systems::budget_post_end);
        app.add_systems(PostUpdate, pose);
        app.init_resource::<flame::FlameAssets>()
            .init_resource::<EntityImages>()
            .init_resource::<fishing_line::FishingLines>()
            .init_resource::<shadow::EntityShadows>()
            .init_resource::<leash::Leashes>()
            .init_resource::<elder_guardian::ElderGuardianCurse>()
            .init_resource::<beams::Beams>()
            .add_systems(
                Update,
                (
                    flame::sync_flames,
                    fishing_line::sync_fishing_lines,
                    shadow::sync_shadows.run_if(shadow::enabled),
                    shadow::hide_shadows.run_if(not(shadow::enabled)),
                    leash::sync_leashes,
                    elder_guardian::sync_elder_guardian,
                    beams::sync_beams,
                )
                    .after(crate::renderer::FrameViewSystems)
                    .run_if(in_state(crate::renderer::AppState::InGame)),
            )
            .add_systems(
                OnExit(crate::renderer::AppState::InGame),
                (
                    elder_guardian::clear_elder_guardian,
                    leash::clear_leashes,
                    beams::clear_beams,
                    shadow::hide_shadows,
                ),
            );
        #[cfg(cem)]
        app.add_systems(OnExit(crate::renderer::AppState::InGame), cem::forget);
    }
}

#[allow(clippy::too_many_arguments)]
fn sync_entities(
    mut commands: Commands,
    view: Res<crate::renderer::FrameView>,
    registry: Res<Registry>,
    mut assets: ResMut<EntityAssets>,
    mut rigs: ResMut<EntityRigs>,
    (mut images, mut entity_images): (ResMut<Assets<Image>>, ResMut<EntityImages>),
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<EntityMaterial>>,
    mut item_assets: ResMut<crate::renderer::item_assets::ItemAssets>,
    (
        map_textures,
        block_atlas,
        lightmap,
        carried,
        origin,
        glint_texture,
        armor_glint_texture,
        mut skins,
    ): (
        Res<crate::renderer::maps::MapTextures>,
        Res<crate::renderer::systems::BlockAtlasHandle>,
        Res<crate::renderer::systems::LightmapState>,
        Res<CarriedEntities>,
        Res<RenderOrigin>,
        Option<Res<crate::renderer::glint::GlintTexture>>,
        Option<Res<crate::renderer::glint::ArmorGlintTexture>>,
        WornSkins<'_>,
    ),
    mut nodes: Query<(&mut Transform, &mut Visibility), With<EntityRigNode>>,
    (mut globals, mut culling): (
        Query<&mut GlobalTransform, With<EntityRigNode>>,
        Query<(Option<&mut Aabb>, Has<NoFrustumCulling>, Has<NoAutoAabb>), With<EntityRigNode>>,
    ),
    mut mats: Query<&mut EntityLook>,
    (mut variant_tick, mut frame, mut seen, mut idx, mut first_ids, mut glowing): (
        Local<u32>,
        Local<Vec<EntityState>>,
        Local<HashMap<i32, (EntityKind, Option<Carried>)>>,
        Local<Vec<(block_displays::CapKey, usize)>>,
        Local<HashMap<[u64; 3], i32>>,
        Local<HashMap<i32, u32>>,
    ),
) {
    crate::prof_span!("render:sync_entities");
    #[cfg(feature = "budget")]
    let _t = crate::diag::budget::timed(crate::diag::budget::Slot::Entities);
    *variant_tick = variant_tick.wrapping_add(1);
    let recompute_variants = *variant_tick % 4 == 0;
    let origin = *origin;
    let camera = CameraView::of(&view);
    if assets.glint_texture.is_none()
        && let Some(glint) = &glint_texture
    {
        assets.glint_texture = Some(glint.0.clone());
    }
    if assets.armor_glint_texture.is_none()
        && let Some(glint) = &armor_glint_texture
    {
        assets.armor_glint_texture = Some(glint.0.clone());
    }
    assets.sync_block_mesh_shade(&mut meshes);

    let cap = max_rendered_entities();
    let anims = &*view.entities;
    let partial = view.partial;
    let chosen = if anims.len() <= cap {
        None
    } else {
        let first_ids = &mut *first_ids;
        first_ids.clear();
        for anim in anims.iter().filter(|anim| animation::is_display(anim.kind)) {
            let first = first_ids
                .entry(anim.position(partial).map(f64::to_bits))
                .or_insert(anim.id);
            *first = anim.id.min(*first);
        }
        let idx = &mut *idx;
        idx.clear();
        idx.extend(anims.iter().enumerate().map(|(i, anim)| {
            let pos = anim.position(partial);
            let d = camera.distance_squared_to(pos).sqrt();
            let group = if animation::is_display(anim.kind) {
                first_ids.get(&pos.map(f64::to_bits))
            } else {
                None
            };
            (
                ((d * 0.5) as i32, group.copied().unwrap_or(anim.id), anim.id),
                i,
            )
        }));
        block_displays::cut_to_cap(idx, cap);
        Some(idx.as_slice())
    };
    let rigs = &mut *rigs;
    rigs.displays.plan(
        &view.entities,
        chosen,
        !crate::renderer::terrain::pack_drawing(),
        |block| assets.block_model(&BlockRef::State(block), &mut meshes),
    );
    let rest = rigs.displays.rest().iter().map(|&i| &anims[i as usize]);
    let frame = &mut *frame;
    frame.clear();
    frame.extend(
        rest.clone()
            .filter(|e| !draws_nothing(e, &registry, view.gamemode))
            .map(|e| e.sample(partial)),
    );
    if !view.item_pickups.is_empty() {
        let replaced: std::collections::HashSet<i32> = view
            .item_pickups
            .iter()
            .filter_map(|p| p.replaces())
            .collect();
        if !replaced.is_empty() {
            frame.retain(|st| !replaced.contains(&st.id));
        }
        frame.extend(
            view.item_pickups
                .iter()
                .filter(|p| p.drawn())
                .map(|p| p.sample(view.world_partial)),
        );
    }
    beams::aim_guardians(frame, &view);
    let glowing = &mut *glowing;
    glowing.clear();
    glowing.extend(
        rest.filter(|a| a.outline() != 0)
            .map(|a| (a.id, a.outline())),
    );

    let seen = &mut *seen;
    seen.clear();
    seen.reserve(frame.len());
    for st in frame.iter().chain(&carried.0) {
        seen.insert(st.id, (st.kind, st.carrier.and_then(|c| c.specs)));
    }
    rigs.live.retain(|id, rig| {
        let keep = seen.get(id) == Some(&(rig.kind, rig.carried));
        if !keep {
            for layer in rig.layers.iter().flatten() {
                commands.entity(layer.pose_root).despawn();
            }
        }
        keep
    });

    let dirs = diffuse_lights(crate::renderer::dimension::current());
    let light = crate::client::worldsync::light_map().read();
    assets.lights.begin(&lightmap.current);
    assets.materials.begin_frame();

    let mut copy_locals: Vec<Transform> = Vec::new();
    let mut posed: Vec<PosedPart> = Vec::new();
    let mut hidden_states: Vec<PartState> = Vec::new();

    for st in frame.iter().chain(&carried.0) {
        let spec_ids = registry.specs_for_state(st);
        if spec_ids.is_empty() {
            continue;
        }
        let in_range = within_view_range(st, &camera);
        let levels = entity_levels(&light, st);
        let lit = lit_by(
            assets.lights.get(&lightmap.current, levels.0, levels.1),
            dirs,
        );

        let rig = rigs.live.entry(st.id).or_insert_with(|| EntityRig {
            kind: st.kind,
            carried: st.carrier.and_then(|c| c.specs),
            layers: spec_ids.iter().map(|_| None).collect(),
        });
        let mut held: Option<(RootPose, Anchors)> = None;
        let mut body_seen = false;
        let hidden = crate::session::invisible_to(st.is_invisible, view.gamemode);
        let body = BodyDraw::of(st.is_invisible, hidden);

        for (slot, &idx) in rig.layers.iter_mut().zip(spec_ids) {
            let spec = &registry.specs[idx];
            let (levels, lit) = match (spec.levels)(st, levels) {
                own if own == levels => (levels, lit),
                own => (
                    own,
                    Lit {
                        light: assets.lights.get(&lightmap.current, own.0, own.1),
                        ..lit
                    },
                ),
            };
            let flash = fuse_flash_alpha(st, spec);
            let lit = Lit {
                overlay_alpha: flash.unwrap_or(1.0),
                overlay_white: flash.is_some(),
                ..lit
            };
            let glow = match glowing.get(&st.id) {
                Some(&argb)
                    if !matches!(spec.geom, Geom::Built(_)) && display_leftover(st).is_none() =>
                {
                    argb
                }
                _ => 0,
            };
            let is_body = !body_seen
                && spec.respects_invisibility
                && matches!(spec.geom, Geom::Model(_))
                && (spec.visible)(st);
            body_seen |= is_body;
            let ghost = is_body && body == BodyDraw::Ghost;
            let gone = spec.respects_invisibility && st.is_invisible && !ghost;
            let outline_only = gone
                && in_range
                && glow != 0
                && (is_body || spec.outlined_while_invisible)
                && (spec.visible)(st)
                && !matches!(spec.light_mode(), LightMode::Emissive | LightMode::Text)
                && !crate::renderer::terrain::pack_drawing();
            let show = outline_only
                || in_range
                    && !gone
                    && (spec.visible)(st)
                    && match &spec.geom {
                        Geom::Item(geom) => geom.holds(st),
                        _ => true,
                    };
            if !show
                && gone
                && in_range
                && let Some(hook) = spec.anchors
                && let Geom::Model(model) = &spec.geom
                && wants_anchors(st, spec_ids, &registry)
                && (spec.visible)(st)
            {
                let gpu = assets.spec(idx, spec.name, model);
                hidden_states.clear();
                hidden_states.extend(gpu.model.parts.iter().map(|p| PartState::from(p.initial)));
                gpu.model.reset_pose(&mut hidden_states);
                (model.setup)(&gpu.model, &mut hidden_states, st);
                let root = spec.root.pose(st, &camera);
                held = Some(held_anchors(hook, &gpu.model, &hidden_states, st, &root));
            }
            if slot.is_none() {
                if !show {
                    continue;
                }
                *slot = Some(spawn_layer(
                    &mut commands,
                    &mut assets,
                    idx,
                    spec,
                    st,
                    ghost,
                    lit,
                    levels,
                    &mut entity_images,
                    &mut images,
                    &mut materials,
                ));
                continue;
            }
            let layer = slot.as_mut().unwrap();
            if let Ok((_, mut visibility)) = nodes.get_mut(layer.pose_root) {
                visibility.set_if_neq(shown(show));
            }
            crate::renderer::outline::set_glowing(
                &mut commands,
                layer.pose_root,
                &mut layer.glow,
                glow,
            );
            crate::renderer::outline::set_outline_only(
                &mut commands,
                layer.pose_root,
                &mut layer.outline_only,
                outline_only,
            );
            if !show {
                continue;
            }

            let anchor = match &spec.geom {
                Geom::Item(geom) => geom.anchor,
                Geom::Model(geom) => geom.anchor,
                _ => None,
            };
            let mount = match &spec.geom {
                Geom::Block(geom) => geom.mount,
                _ => None,
            };
            if matches!(spec.geom, Geom::Model(_)) {
                layer.blend = ghost.then_some(Blend::Ghost);
            }
            let lit = Lit {
                tint: layer_tint(spec, st, ghost),
                overlay_alpha: if anchor.is_some() || mount.is_some_and(|m| !m.hurt_overlay) {
                    1.0
                } else {
                    overlay_alpha(st, spec)
                },
                ..lit
            };
            let mut placement = Transform::IDENTITY;
            copy_locals.clear();
            let mut root = match (anchor, mount, &held) {
                (Some(_), _, Some((root, _))) => *root,
                (_, Some(mount), Some((root, _))) if mount.on_part => *root,
                _ => spec.root.pose(st, &camera),
            };
            match (&spec.geom, &mut layer.body) {
                (Geom::Model(model), RigBody::Baked(baked)) => {
                    if recompute_variants {
                        let texture = model_texture(spec, model, st);
                        let glint = assets.armor_glint(spec, st);
                        if texture != layer.texture || glint != layer.glint || layer.tex.is_none() {
                            if let Some((material, tex)) = assets.layer_material(
                                &texture,
                                spec,
                                layer.blend.unwrap_or(spec.blend),
                                lit,
                                levels,
                                glint,
                                &mut entity_images,
                                &mut images,
                                &mut materials,
                            ) {
                                if let Ok(mut slot) = mats.get_mut(baked.node) {
                                    slot.0 = material.clone();
                                } else {
                                    commands
                                        .entity(baked.node)
                                        .insert(EntityLook(material.clone()));
                                }
                                layer.material = Some(material);
                                layer.tex = Some(tex);
                                layer.lit = lit;
                                layer.texture = texture;
                                layer.glint = glint;
                            } else if texture != layer.texture {
                                if layer.tex.take().is_some() {
                                    commands.entity(baked.node).remove::<EntityLook>();
                                }
                                layer.material = None;
                                layer.texture = texture;
                                layer.glint = glint;
                            }
                        }
                    }
                    let gpu = assets.specs[layer.spec]
                        .as_ref()
                        .expect("a baked layer's spec is baked when the layer spawns");
                    gpu.model.reset_pose(&mut layer.states);
                    (model.setup)(&gpu.model, &mut layer.states, st);
                    if let Some(hook) = spec.anchors
                        && wants_anchors(st, spec_ids, &registry)
                    {
                        held = Some(held_anchors(hook, &gpu.model, &layer.states, st, &root));
                    }
                    let base = match (anchor, &held) {
                        (None, _) => layer_base(&root),
                        (Some(anchor), Some((_, anchors))) => anchored_pose(anchor, anchors, st),
                        (Some(_), None) => continue,
                    };

                    let stale = baked
                        .baked
                        .as_ref()
                        .is_none_or(|b| b.states != layer.states || b.base != base);
                    if stale {
                        gpu.model.pose_parts(&layer.states, base, &mut posed);
                        let aabb = match &baked.mesh {
                            Some(handle) => meshes.get_mut(handle).map(|mut mesh| {
                                bake::layer(&mut mesh, &gpu.model, &posed, &layer.states)
                            }),
                            None => {
                                let mut mesh = Mesh::new(
                                    PrimitiveTopology::TriangleList,
                                    RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
                                );
                                let aabb =
                                    bake::layer(&mut mesh, &gpu.model, &posed, &layer.states);
                                if mesh.count_vertices() > 0 {
                                    let handle = meshes.add(mesh);
                                    commands
                                        .entity(baked.node)
                                        .insert(EntityMesh(handle.clone()));
                                    baked.mesh = Some(handle);
                                }
                                Some(aabb)
                            }
                        };
                        if let Some(aabb) = aabb {
                            commands.entity(baked.node).insert(aabb);
                            let prev = baked.baked.get_or_insert_with(|| BakedPose {
                                states: Vec::new(),
                                base: Mat4::IDENTITY,
                            });
                            prev.states.clear();
                            prev.states.extend_from_slice(&layer.states);
                            prev.base = base;
                        }
                    }
                }
                (Geom::Item(geom), RigBody::Single(single)) => {
                    use crate::renderer::item_assets::ItemUse;
                    let context = geom.display_for(st);
                    let owner = Some(item_owner(st));
                    let anchored = geom.stack(st).map(|(stack, using)| {
                        let use_ = ItemUse {
                            owner,
                            ..ItemUse::of(stack, using, st.extras.ticks_using_item)
                        };
                        let branch = item_assets.branch(stack.model_id(), context, use_);
                        let changed = branch != single.branch
                            || single.held.as_deref().is_none_or(|prev| {
                                !prev.same_model(stack) || prev.profile_skin != stack.profile_skin
                            });
                        (stack, use_, branch, changed)
                    });
                    let item = match anchored {
                        Some((stack, _, branch, true)) => {
                            single.held = Some(Box::new(stack.clone()));
                            single.branch = branch;
                            Some((geom.item)(st))
                        }
                        Some(_) => None,
                        None if recompute_variants => {
                            let use_ = ItemUse {
                                owner,
                                ..ItemUse::of(&st.extras.item, false, 0.0)
                            };
                            let branch =
                                item_assets.branch(st.extras.item.model_id(), context, use_);
                            let item = (geom.item)(st);
                            (branch != single.branch || !single.key.is_named(&item)).then(|| {
                                single.branch = branch;
                                item
                            })
                        }
                        None => None,
                    };
                    let use_ = anchored.map_or_else(
                        || ItemUse {
                            owner,
                            ..ItemUse::of(&st.extras.item, false, 0.0)
                        },
                        |(_, use_, ..)| use_,
                    );
                    if let Some(item) = item {
                        single.key = GeomKey::Named(Box::from(&*item));
                        let skin = worn_skin(&mut skins, &mut entity_images, &mut images, geom, st);
                        let built = item_assets
                            .get(&item, context, use_, &mut meshes, &mut images)
                            .map(|gpu| {
                                (
                                    gpu.mesh.clone(),
                                    skin.unwrap_or_else(|| gpu.texture.clone()),
                                    gpu.transform(context),
                                    gpu.bounds,
                                )
                            });
                        let built = built.map(|(mesh, texture, display, bounds)| {
                            let glint = assets.item_glint(geom.foil(st), &texture, &images);
                            let material = assets.material(
                                Some(texture.clone()),
                                spec,
                                lit,
                                levels,
                                glint,
                                &mut materials,
                            );
                            (mesh, material, texture, display, bounds, glint)
                        });
                        match built {
                            Some((mesh, material, texture, display, bounds, glint)) => {
                                single.display = match geom.anchor {
                                    Some(Anchor::Head(_)) if is_skull(st.extras.head.id) => {
                                        SKULL_ITEM_UNDO
                                    }
                                    Some(Anchor::Hand { right }) => item_display_transform(
                                        &crate::renderer::player_model::handed(&display, !right),
                                    ),
                                    _ => item_display_transform(&display),
                                };
                                single.bounds = Some(display_bounds(bounds, &single.display));
                                layer.material = Some(material.clone());
                                layer.tex = Some(texture);
                                layer.lit = lit;
                                layer.glint = glint;
                                insert_copies(&mut commands, &single.copies, &mesh, &material);
                            }
                            None => {
                                single.display = Transform::IDENTITY;
                                single.bounds = None;
                                clear_copies(&mut commands, &single.copies);
                            }
                        }
                    } else if recompute_variants
                        && single.bounds.is_some()
                        && let Some(skin) =
                            worn_skin(&mut skins, &mut entity_images, &mut images, geom, st)
                        && layer.tex.as_ref() != Some(&skin)
                    {
                        let material = assets.material(
                            Some(skin.clone()),
                            spec,
                            lit,
                            levels,
                            layer.glint,
                            &mut materials,
                        );
                        point_copies(&single.copies, &material, &mut mats);
                        layer.material = Some(material);
                        layer.tex = Some(skin);
                        layer.lit = lit;
                    } else if recompute_variants
                        && single.bounds.is_some()
                        && (geom.foil(st) || layer.glint.z > 0.0)
                        && let Some(texture) = layer.tex.clone()
                    {
                        let glint = assets.item_glint(geom.foil(st), &texture, &images);
                        if glint != layer.glint {
                            let material = assets.material(
                                Some(texture),
                                spec,
                                lit,
                                levels,
                                glint,
                                &mut materials,
                            );
                            point_copies(&single.copies, &material, &mut mats);
                            layer.material = Some(material);
                            layer.lit = lit;
                            layer.glint = glint;
                        }
                    }
                    let pose = match geom.anchor {
                        None => Some((geom.inner)(st)),
                        Some(anchor) => held
                            .as_ref()
                            .map(|(_, a)| Transform::from_matrix(anchored_pose(anchor, a, st))),
                    };
                    if let Some(pose) = pose
                        && let Some((min, max)) = single.bounds
                    {
                        placement = pose;
                        placement.translation.y += geom.lift.offset(min.y, max.y);
                        let (count, seed) = match &geom.cluster {
                            Some(cluster) => {
                                (rendered_amount((cluster.count)(st)), (cluster.seed)(st))
                            }
                            None => (1, 0),
                        };
                        let display = single.display;
                        cluster_offsets(count, max.z - min.z, seed, |offset| {
                            copy_locals
                                .push(Transform::from_translation(offset).mul_transform(display));
                        });
                    }
                }
                (Geom::Block(geom), RigBody::Single(single)) => {
                    let taking_over = rigs.displays.leaving(st.id);
                    if recompute_variants || taking_over {
                        let block = (geom.block)(st);
                        let key = match block {
                            Some(block) => GeomKey::Block(block),
                            None => GeomKey::Unresolved,
                        };
                        if key != single.key {
                            single.key = key;
                            let built = block.as_ref().and_then(|b| {
                                let BlockModel { mesh, blend } =
                                    assets.block_model(b, &mut meshes)?;
                                let atlas = block_atlas.0.clone();
                                let material = assets.block_material(
                                    spec,
                                    blend,
                                    lit,
                                    levels,
                                    &atlas,
                                    &mut materials,
                                );
                                Some((mesh, blend, material, atlas))
                            });
                            match built {
                                Some((mesh, blend, material, atlas)) => {
                                    layer.blend = Some(blend);
                                    layer.material = Some(material.clone());
                                    layer.tex = Some(atlas);
                                    layer.lit = lit;
                                    insert_copies(&mut commands, &single.copies, &mesh, &material);
                                }
                                None => {
                                    single.key = GeomKey::Unresolved;
                                    clear_copies(&mut commands, &single.copies);
                                }
                            }
                        }
                    }
                    if taking_over {
                        rigs.displays.hand_over(st.id);
                    }
                    if single.key.resolved() {
                        match mount {
                            None => copy_locals.push(Transform::IDENTITY),
                            Some(mount) => {
                                let start = if mount.on_part {
                                    held.as_ref().map(|(_, anchors)| anchors.block)
                                } else {
                                    let base = layer_base(&root);
                                    root.hook = Transform::IDENTITY;
                                    Some(base)
                                };
                                if let Some(start) = start {
                                    placement = Transform::from_matrix(start * (mount.pose)(st));
                                    copy_locals.push(Transform::IDENTITY);
                                }
                            }
                        }
                    }
                }
                (Geom::Built(geom), RigBody::Single(single)) => {
                    if recompute_variants {
                        let texture = (geom.texture)(st);
                        let key = (geom.key)(st);
                        if !single.key.is_named(&key) {
                            single.key = GeomKey::Named(Box::from(&*key));
                            let mesh = assets.built_mesh(layer.spec, &key, geom, st, &mut meshes);
                            let image = match &texture {
                                Some(path)
                                    if path
                                        .starts_with(crate::renderer::maps::MAP_TEXTURE_PREFIX) =>
                                {
                                    map_textures.get(path)
                                }
                                Some(path)
                                    if &**path == crate::renderer::maps::DECORATION_ATLAS =>
                                {
                                    map_textures.sheet()
                                }
                                Some(path) => entity_images.get(path, &mut images),
                                None => None,
                            };
                            if texture.is_some() && image.is_none() {
                                single.key = GeomKey::Unresolved;
                            }
                            let material = single.material.clone().unwrap_or_else(|| {
                                let handle = materials.add(entity_material(
                                    image.clone(),
                                    spec,
                                    spec.blend,
                                    lit,
                                ));
                                single.material = Some(handle.clone());
                                layer.material = Some(handle.clone());
                                handle
                            });
                            if let Some(mut handle) = materials.get_mut(&material) {
                                handle.texture = image;
                            }
                            insert_copies(&mut commands, &single.copies, &mesh, &material);
                            layer.texture = texture.unwrap_or_default();
                        }
                    }
                    if single.key.resolved() {
                        copy_locals.push(Transform::IDENTITY);
                    }
                }
                _ => continue,
            }

            if lit != layer.lit {
                match &spec.geom {
                    Geom::Built(_) => {
                        if let Some(mut material) =
                            layer.material.as_ref().and_then(|h| materials.get_mut(h))
                        {
                            material.params.set(lit);
                        }
                    }
                    _ => {
                        if layer.material.is_some() {
                            let material = assets.blended_material(
                                layer.tex.clone(),
                                spec,
                                layer.blend.unwrap_or(spec.blend),
                                lit,
                                levels,
                                layer.glint,
                                &mut materials,
                            );
                            set_layer_material(layer, &material, &mut mats);
                        }
                    }
                }
                layer.lit = lit;
            }

            if let Some(cutoff) = spec.cutoff.map(|f| f(st))
                && let Some(handle) = layer.material.as_ref()
                && materials
                    .get(handle)
                    .is_some_and(|m| m.params.light.w != cutoff)
                && let Some(mut material) = materials.get_mut(handle)
            {
                material.params.light.w = cutoff;
            }

            apply_layer(
                layer,
                &root,
                st,
                origin,
                &placement,
                &copy_locals,
                &mut nodes,
                &mut globals,
                &mut culling,
                &mut commands,
            );
        }
    }
}

fn set_layer_material(
    layer: &mut LayerRig,
    material: &Handle<EntityMaterial>,
    mats: &mut Query<&mut EntityLook>,
) {
    match &layer.body {
        RigBody::Baked(baked) => point_copies(&[baked.node], material, mats),
        RigBody::Single(single) => point_copies(&single.copies, material, mats),
    }
    layer.material = Some(material.clone());
}

fn point_copies(
    nodes: &[Entity],
    material: &Handle<EntityMaterial>,
    mats: &mut Query<&mut EntityLook>,
) {
    for &node in nodes {
        if let Ok(mut slot) = mats.get_mut(node) {
            if slot.0 != *material {
                slot.0 = material.clone();
            }
        }
    }
}

fn insert_copies(
    commands: &mut Commands,
    copies: &[Entity],
    mesh: &Handle<Mesh>,
    material: &Handle<EntityMaterial>,
) {
    for &copy in copies {
        commands
            .entity(copy)
            .insert((EntityMesh(mesh.clone()), EntityLook(material.clone())));
    }
}

fn clear_copies(commands: &mut Commands, copies: &[Entity]) {
    for &copy in copies {
        commands
            .entity(copy)
            .remove::<EntityMesh>()
            .remove::<EntityLook>();
    }
}

pub(crate) fn item_display_transform(t: &crate::items::mesh::Transform) -> Transform {
    const DEG_TO_RAD: f32 = std::f32::consts::PI / 180.0;
    let rotation = Quat::from_rotation_x(t.rotation[0] * DEG_TO_RAD)
        * Quat::from_rotation_y(t.rotation[1] * DEG_TO_RAD)
        * Quat::from_rotation_z(t.rotation[2] * DEG_TO_RAD);
    let scale = Vec3::from(t.scale);
    Transform {
        translation: Vec3::from(t.translation) + rotation * (scale * -0.5),
        rotation,
        scale,
    }
}

fn spawn_chain(commands: &mut Commands) -> (Entity, Entity, Entity) {
    let pose_root = commands
        .spawn((Transform::default(), Visibility::Hidden, EntityRigNode))
        .id();
    let extra = commands
        .spawn((Transform::default(), Visibility::Inherited, EntityRigNode))
        .id();
    let hook = commands
        .spawn((Transform::default(), Visibility::Inherited, EntityRigNode))
        .id();
    commands.entity(pose_root).add_child(extra);
    (pose_root, extra, hook)
}

#[allow(
    clippy::too_many_arguments,
    reason = "one parameter per asset store it writes"
)]
fn spawn_layer(
    commands: &mut Commands,
    assets: &mut EntityAssets,
    idx: usize,
    spec: &RenderSpec,
    st: &EntityState,
    ghost: bool,
    lit: Lit,
    levels: (u8, u8),
    entity_images: &mut EntityImages,
    images: &mut Assets<Image>,
    materials: &mut Assets<EntityMaterial>,
) -> LayerRig {
    match &spec.geom {
        Geom::Model(model) => {
            let texture = model_texture(spec, model, st);
            let blend = ghost.then_some(Blend::Ghost);
            let lit = Lit {
                tint: layer_tint(spec, st, ghost),
                overlay_alpha: overlay_alpha(st, spec),
                ..lit
            };
            let glint = assets.armor_glint(spec, st);
            let (material, tex) = match assets.layer_material(
                &texture,
                spec,
                blend.unwrap_or(spec.blend),
                lit,
                levels,
                glint,
                entity_images,
                images,
                materials,
            ) {
                Some((material, tex)) => (Some(material), Some(tex)),
                None => (None, None),
            };
            let states = assets.spec(idx, spec.name, model).model.rest_pose();
            let mut rig = spawn_model_rig(
                commands, idx, states, spec.name, texture, lit, material, tex,
            );
            rig.glint = glint;
            rig.blend = blend;
            rig
        }
        _ => {
            let copies = match &spec.geom {
                Geom::Item(geom) if geom.cluster.is_some() => ITEM_COPIES_MAX,
                _ => 1,
            };
            spawn_single_rig(commands, idx, spec.name, copies)
        }
    }
}

#[cfg_attr(not(cem), allow(unused_variables))]
fn model_texture(spec: &RenderSpec, model: &ModelGeom, st: &EntityState) -> TexturePath {
    let texture = (model.texture)(st);
    #[cfg(cem)]
    let texture = cem::texture(spec.name, texture);
    texture
}

#[allow(
    clippy::too_many_arguments,
    reason = "the spawn inputs, each resolved by a different caller step"
)]
fn spawn_model_rig(
    commands: &mut Commands,
    idx: usize,
    states: Vec<PartState>,
    name: &'static str,
    texture: TexturePath,
    lit: Lit,
    material: Option<Handle<EntityMaterial>>,
    tex: Option<Handle<Image>>,
) -> LayerRig {
    let mut node = commands.spawn((
        Transform::default(),
        Visibility::Hidden,
        EntityRigNode,
        DrawOrder(idx as u16),
        Name::new(name),
        bake::empty_aabb(),
    ));
    #[cfg(feature = "builtin_shaders")]
    node.insert(bevy::light::NotShadowCaster);
    if let Some(material) = &material {
        node.insert(EntityLook(material.clone()));
    }
    let node = node.id();

    let body = RigBody::Baked(BakedRig {
        node,
        mesh: None,
        baked: None,
    });
    LayerRig {
        texture,
        material,
        tex,
        lit,
        states,
        ..LayerRig::new(idx, node, body)
    }
}

fn spawn_single_rig(
    commands: &mut Commands,
    idx: usize,
    name: &'static str,
    copy_count: usize,
) -> LayerRig {
    let collapsed = copy_count == 1;
    if collapsed {
        #[cfg_attr(not(feature = "builtin_shaders"), allow(unused_mut))]
        let mut node = commands.spawn((
            Transform::default(),
            Visibility::Hidden,
            EntityRigNode,
            DrawOrder(idx as u16),
            Name::new(name),
        ));
        #[cfg(feature = "builtin_shaders")]
        node.insert(bevy::light::NotShadowCaster);
        let node = node.id();
        return LayerRig::new(
            idx,
            node,
            RigBody::Single(SingleNode::new(node, vec![node], true)),
        );
    }

    let (pose_root, extra, hook) = spawn_chain(commands);
    let node = commands
        .spawn((
            Transform::default(),
            Visibility::Inherited,
            EntityRigNode,
            Name::new(name),
        ))
        .id();
    commands.entity(extra).add_child(hook);
    commands.entity(hook).add_child(node);

    let copies: Vec<Entity> = (0..copy_count)
        .map(|_| {
            #[cfg_attr(not(feature = "builtin_shaders"), allow(unused_mut))]
            let mut copy = commands.spawn((
                Transform::default(),
                Visibility::Hidden,
                EntityRigNode,
                DrawOrder(idx as u16),
            ));
            #[cfg(feature = "builtin_shaders")]
            copy.insert(bevy::light::NotShadowCaster);
            let copy = copy.id();
            commands.entity(node).add_child(copy);
            copy
        })
        .collect();

    LayerRig {
        extra,
        hook,
        ..LayerRig::new(
            idx,
            pose_root,
            RigBody::Single(SingleNode::new(node, copies, false)),
        )
    }
}

fn display_leftover(st: &EntityState) -> Option<Quat> {
    if st.kind != EntityKind::BlockDisplay {
        return None;
    }
    let pose = st.extras.display_pose()?;
    (!pose.no_right_rotation() && !pose.uniform_scale()).then(|| display_quat(pose.right_rotation))
}

fn write_sheared(
    globals: &mut Query<&mut GlobalTransform, With<EntityRigNode>>,
    node: Entity,
    composed: Transform,
    right: Quat,
) {
    let Ok(mut global) = globals.get_mut(node) else {
        return;
    };
    let want = GlobalTransform::from(composed).mul_transform(Transform::from_rotation(right));
    if *global != want {
        *global = want;
    }
}

pub(super) fn culling_box(
    width: f32,
    height: f32,
    base: Vec3,
    composed: &Transform,
    leftover: Option<Quat>,
) -> Option<Aabb> {
    let mut linear = Mat3::from_quat(composed.rotation) * Mat3::from_diagonal(composed.scale);
    if let Some(right) = leftover {
        linear *= Mat3::from_quat(right);
    }
    let inverse = linear.inverse();
    let centre = inverse * (base - composed.translation + Vec3::new(0.0, height * 0.5, 0.0));
    let half = inverse.abs() * (Vec3::new(width, height, width) * 0.5).abs();
    (centre.is_finite() && half.is_finite()).then(|| Aabb {
        center: centre.into(),
        half_extents: half.into(),
    })
}

const CULLING_SLACK: f32 = 1.0 / 32.0;

pub(super) fn with_slack(need: &Aabb) -> Aabb {
    Aabb {
        center: need.center,
        half_extents: need.half_extents * (1.0 + CULLING_SLACK),
    }
}

pub(super) fn still_covers(stored: &Aabb, need: &Aabb) -> bool {
    let off = (stored.center - need.center).abs();
    (off + need.half_extents).cmple(stored.half_extents).all()
        && (off + stored.half_extents)
            .cmple(need.half_extents * (1.0 + 2.0 * CULLING_SLACK))
            .all()
}

fn apply_display_culling(
    commands: &mut Commands,
    culling: &mut Query<
        (Option<&mut Aabb>, Has<NoFrustumCulling>, Has<NoAutoAabb>),
        With<EntityRigNode>,
    >,
    node: Entity,
    st: &EntityState,
    origin: RenderOrigin,
    composed: Transform,
    leftover: Option<Quat>,
) {
    let Some(display) = st.extras.display.as_deref() else {
        return;
    };
    let Ok((current, no_culling, own_aabb)) = culling.get_mut(node) else {
        return;
    };
    let (w, h) = (display.width, display.height);
    let mut never_cull = || {
        if !no_culling {
            commands.entity(node).insert(NoFrustumCulling);
        }
        if own_aabb {
            commands.entity(node).remove::<NoAutoAabb>();
        }
    };
    if w == 0.0 || h == 0.0 {
        never_cull();
        return;
    }
    let base = Vec3::from(origin.to_render_array(st.pos));
    let Some(need) = culling_box(w + 1.0, h + 1.0, base - Vec3::Y * 0.5, &composed, leftover)
    else {
        never_cull();
        return;
    };
    match current {
        Some(current) if still_covers(&current, &need) => {}
        Some(mut current) => *current = with_slack(&need),
        None => {
            commands.entity(node).insert(with_slack(&need));
        }
    }
    if !own_aabb {
        commands.entity(node).insert(NoAutoAabb);
    }
    if no_culling {
        commands.entity(node).remove::<NoFrustumCulling>();
    }
}

#[inline]
pub(crate) fn shown(show: bool) -> Visibility {
    if show {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    }
}

fn pose_root(st: &EntityState, root: &RootPose, origin: RenderOrigin) -> Transform {
    let own = Transform {
        translation: root.world_offset,
        rotation: root.rotation,
        scale: Vec3::splat(root.scale),
    };
    let anchor = Transform::from_translation(origin.to_render_array(st.pos));
    match st.carrier {
        Some(carrier) => anchor.mul_transform(carrier.pose).mul_transform(own),
        None => anchor.mul_transform(own),
    }
}

#[inline]
fn pose_root_extra(st: &EntityState, root: &RootPose, origin: RenderOrigin) -> Transform {
    pose_root(st, root, origin).mul_transform(Transform {
        translation: root.extra_offset,
        rotation: root.extra_rotation,
        scale: Vec3::ONE,
    })
}

#[allow(
    clippy::too_many_arguments,
    reason = "the pose inputs plus the two sinks"
)]
fn apply_layer(
    layer: &LayerRig,
    root: &RootPose,
    st: &EntityState,
    origin: RenderOrigin,
    placement: &Transform,
    copy_locals: &[Transform],
    nodes: &mut Query<(&mut Transform, &mut Visibility), With<EntityRigNode>>,
    globals: &mut Query<&mut GlobalTransform, With<EntityRigNode>>,
    culling: &mut Query<
        (Option<&mut Aabb>, Has<NoFrustumCulling>, Has<NoAutoAabb>),
        With<EntityRigNode>,
    >,
    commands: &mut Commands,
) {
    if let RigBody::Baked(baked) = &layer.body {
        if let Ok((mut t, _)) = nodes.get_mut(baked.node) {
            t.set_if_neq(pose_root_extra(st, root, origin));
        }
        return;
    }

    if let RigBody::Single(single) = &layer.body
        && single.collapsed
    {
        let Ok((mut t, mut visibility)) = nodes.get_mut(single.node) else {
            return;
        };
        let want = match copy_locals.first() {
            Some(local) => {
                let composed = pose_root_extra(st, root, origin)
                    .mul_transform(root.hook)
                    .mul_transform(*placement)
                    .mul_transform(*local);
                let leftover = display_leftover(st);
                match leftover {
                    None => {
                        if !t.set_if_neq(composed) && st.kind == EntityKind::BlockDisplay {
                            write_sheared(globals, single.node, composed, Quat::IDENTITY);
                        }
                    }
                    Some(right) => write_sheared(globals, single.node, composed, right),
                }
                apply_display_culling(
                    commands,
                    culling,
                    single.node,
                    st,
                    origin,
                    composed,
                    leftover,
                );
                Visibility::Inherited
            }
            None => Visibility::Hidden,
        };
        visibility.set_if_neq(want);
        return;
    }

    if let Ok((mut t, _)) = nodes.get_mut(layer.pose_root) {
        t.set_if_neq(pose_root(st, root, origin));
    }
    if let Ok((mut t, _)) = nodes.get_mut(layer.extra) {
        let scale = t.scale;
        t.set_if_neq(Transform {
            translation: root.extra_offset,
            rotation: root.extra_rotation,
            scale,
        });
    }
    if let Ok((mut t, _)) = nodes.get_mut(layer.hook) {
        t.set_if_neq(root.hook);
    }

    match &layer.body {
        RigBody::Baked(_) => {}
        RigBody::Single(single) => {
            if let Ok((mut t, _)) = nodes.get_mut(single.node) {
                t.set_if_neq(*placement);
            }
            for (i, &copy) in single.copies.iter().enumerate() {
                let Ok((mut t, mut visibility)) = nodes.get_mut(copy) else {
                    continue;
                };
                let want = match copy_locals.get(i) {
                    Some(local) => {
                        t.set_if_neq(*local);
                        Visibility::Inherited
                    }
                    None => Visibility::Hidden,
                };
                visibility.set_if_neq(want);
            }
        }
    }
}
