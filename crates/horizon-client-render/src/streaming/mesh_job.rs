//! One section meshed on a pool worker: the `Job::Mesh` of the player's level and a viewed
//! level's mesh job (`viewed_meshing`) run the same mesher with the same settings.
use super::{MeshSettings, Streaming, WorkerContext};
use crate::mesher::{MeshScratch, MeshTables, Mesher, ModelData, Region, SectionMesh, borrow};
use horizon_world::block_render::FaceVisibility;
use std::sync::Arc;

/// What a worker keeps between its mesh jobs: the face visibility table and its occlusion cache
/// (like vanilla's per-thread cache: cloning it per job copied every state and face shape), for
/// the tables it was made from.
pub(super) type Faces = Option<(Arc<MeshTables>, FaceVisibility)>;

/// Section `sy` of `region`'s centre column, into `recycled`'s buffers.
pub(super) fn mesh_section(
    context: &WorkerContext,
    settings: &MeshSettings,
    faces: &mut Faces,
    scratch: &mut MeshScratch,
    region: &Region,
    model_data: &ModelData,
    sy: i32,
    recycled: SectionMesh,
) -> SectionMesh {
    let section = region[1][1]
        .as_deref()
        .map(|chunk| &chunk.sections[sy as usize]);
    if let Some(section) = section.filter(|s| settings.defer && context.tables.may_defer(s)) {
        let mut mesh = recycled;
        mesh.clear();
        mesh.visibility = context
            .tables
            .section_visibility(section, &context.hidden_states);
        mesh.deferred = true;
        return mesh;
    }
    let visibility = match faces.take() {
        Some((tables, visibility)) if Arc::ptr_eq(&tables, &context.tables) => visibility,
        _ => context.tables.visibility.clone(),
    };
    let mut mesher = Mesher {
        nether_shading: settings.nether,
        shader_pack_lighting: settings.shader_pack_lighting,
        separate_ao: settings.separate_ao,
        shader_pack: settings.shader_pack,
        looks: settings.looks,
        zoom: settings.zoom,
        blend_radius: settings.blend_radius,
        smooth_lighting: settings.smooth_lighting,
        cutout_leaves: settings.cutout_leaves && !settings.distant,
        opaque_ice: settings.opaque_ice,
        translucent_layers: &settings.translucent_layers,
        leaf_culling: settings.leaf_culling,
        hidden_states: &context.hidden_states,
        part_tables: &context.part_tables,
        model_data,
        assets: &context.assets,
        render: &context.render,
        tables: &context.tables,
        biomes: &context.biomes,
        visibility,
    };
    scratch.better_grass_mode = settings.better_grass_mode;
    scratch.drop_small_plants = settings.distant;
    // Solid leaves beside another column's cutout ones must keep the faces toward them.
    scratch.seal_leaf_borders = settings.distant && settings.cutout_leaves;
    let mut mesh = mesher.mesh_reusing(&borrow(region), sy, recycled, scratch);
    if settings.shader_pack {
        mesh.apply_block_layers(&settings.block_layers, &context.tables);
    }
    mesh.sort_solid();
    *faces = Some((context.tables.clone(), mesher.visibility));
    mesh
}

impl Streaming {
    /// The settings the player's sections mesh with now.
    pub(super) fn mesh_settings(&self) -> MeshSettings {
        MeshSettings {
            nether: self.nether_shading,
            shader_pack_lighting: self.shader_pack_lighting,
            separate_ao: self.separate_ao,
            shader_pack: self.shader_pack,
            looks: self.looks || self.ray_looks,
            zoom: self.biome_zoom,
            blend_radius: self.biome_blend,
            smooth_lighting: self.smooth_lighting,
            cutout_leaves: self.cutout_leaves,
            better_grass_mode: self.better_grass_mode,
            opaque_ice: self.opaque_ice,
            translucent_layers: self.translucent_layers.clone(),
            block_layers: self.block_layers.clone(),
            leaf_culling: self.leaf_culling,
            defer: false,
            distant: false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        assets::Assets,
        biome::Biomes,
        blocks::BlockFacts,
        chunk::{Chunk, MIN_Y},
        graphics::LeafCullingMode,
        light::LightTables,
        mesher::{MeshTables, OPAQUE_LAYER},
        models,
    };
    use horizon_assets::resource_source::ResourceRoot;
    use horizon_core::biome::BiomeZoom;

    const BASE: i32 = MIN_Y + 4;

    fn context() -> WorkerContext {
        let root = std::env::var_os("HORIZON_MESH_TEST_RESOURCES")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| {
                std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join("../../.local/horizon-client/26.4.1")
            });
        let assets = Arc::new(Assets::load(&root).unwrap());
        let resources = ResourceRoot::directory(root.clone());
        let render = Arc::new(assets.reload(&resources).unwrap());
        let facts = BlockFacts::load(&root, assets.registry).unwrap();
        let visibility = models::load_visibility(&root, assets.registry).unwrap();
        let tables = MeshTables::new(&assets, &render, &facts, visibility, None).unwrap();
        WorkerContext {
            light: Arc::new(LightTables::load(&root, assets.registry, &facts).unwrap()),
            tables: Arc::new(tables),
            biomes: Arc::new(Biomes::load(&resources).unwrap()),
            assets,
            render,
            hidden_states: Arc::from([]),
            part_tables: Default::default(),
        }
    }

    /// Section 0 of `column`, with `east` as its neighbour toward +x: (leaf quads drawn opaque,
    /// leaf quads drawn cutout, all quads).
    fn quads(
        context: &WorkerContext,
        column: &Chunk,
        east: &Chunk,
        cutout_leaves: bool,
        distant: bool,
    ) -> (usize, usize, usize) {
        let settings = MeshSettings {
            nether: false,
            shader_pack_lighting: false,
            separate_ao: false,
            shader_pack: false,
            looks: false,
            zoom: BiomeZoom::new(0),
            blend_radius: 2,
            smooth_lighting: true,
            cutout_leaves,
            better_grass_mode: Default::default(),
            opaque_ice: false,
            translucent_layers: Arc::from([]),
            block_layers: Arc::default(),
            leaf_culling: LeafCullingMode::Off,
            defer: false,
            distant,
        };
        let empty = Arc::new(Chunk::empty(0, 0));
        let mut region: Region = std::array::from_fn(|_| std::array::from_fn(|_| None));
        region
            .iter_mut()
            .flatten()
            .for_each(|c| *c = Some(empty.clone()));
        region[1][1] = Some(Arc::new(column.clone()));
        region[1][2] = Some(Arc::new(east.clone()));
        let mesh = mesh_section(
            context,
            &settings,
            &mut None,
            &mut MeshScratch::default(),
            &region,
            &[],
            0,
            SectionMesh::default(),
        );
        assert!(mesh.packed.is_empty() && mesh.translucent.is_empty());
        let layer = |name: &str| context.render.sprite_layers[name] as u16;
        let leaves = layer("minecraft:block/oak_leaves");
        let mut counts = (0, 0, mesh.solid.len() / 4);
        for quad in mesh.solid.as_chunks::<4>().0 {
            if quad[0].layer & !OPAQUE_LAYER == leaves {
                if quad[0].layer & OPAQUE_LAYER != 0 {
                    counts.0 += 1;
                } else {
                    counts.1 += 1;
                }
            }
        }
        counts
    }

    fn set(context: &WorkerContext, chunk: &mut Chunk, x: i32, z: i32, name: &str) {
        let state = context.assets.registry.default_state(name).unwrap().0;
        chunk.set(x, BASE, z, state);
    }

    #[test]
    #[ignore = "daily"]
    fn a_distant_section_drops_small_plants_and_draws_leaves_solid() {
        let context = context();
        let mut column = Chunk::empty(0, 0);
        set(&context, &mut column, 8, 8, "minecraft:oak_leaves");
        set(&context, &mut column, 9, 8, "minecraft:oak_leaves");
        // A torch gives light, so it stays.
        set(&context, &mut column, 2, 2, "minecraft:torch");
        let empty = Chunk::empty(1, 0);
        let bare = quads(&context, &column, &empty, true, false).2;
        set(&context, &mut column, 4, 4, "minecraft:short_grass");
        set(&context, &mut column, 6, 6, "minecraft:poppy");

        let full = quads(&context, &column, &empty, true, false);
        assert_eq!((full.0, full.1), (0, 12));
        assert!(full.2 > bare);
        // The two shared faces go with the cutouts, and so do both plants.
        let distant = quads(&context, &column, &empty, true, true);
        assert_eq!(distant, (10, 0, bare - 2));
    }

    #[test]
    #[ignore = "daily"]
    fn distant_leaves_keep_their_faces_toward_another_columns_leaves() {
        let context = context();
        let (mut column, mut east) = (Chunk::empty(0, 0), Chunk::empty(1, 0));
        set(&context, &mut column, 15, 8, "minecraft:oak_leaves");
        set(&context, &mut east, 0, 8, "minecraft:oak_leaves");
        // The neighbour may draw cutout leaves, which show this face through their holes.
        assert_eq!(quads(&context, &column, &east, true, true).0, 6);
        // With Cutout Leaves off both sides are solid, and neither draws it.
        assert_eq!(quads(&context, &column, &east, false, true).0, 5);
    }
}
