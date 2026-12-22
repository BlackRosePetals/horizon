//! Saved chunks in far terrain: `Persistent`'s far sampler reads each
//! level's saved chunks (`decode_lod_surfaces`) over the generator's far
//! samples, for tiles fine enough to show them, and the generator only for
//! tiles with a chunk not saved. A chunk queued to be saved again drops its
//! decoded columns at once (`far_changes`): edits show in the next sample.
use super::*;
use far_changes::Changed;

/// A saved chunk's far columns as read: decoded from its record, or its
/// far summary (`far_summaries`), which has every tile stride but one.
#[derive(Clone)]
pub(super) enum SavedFar {
    Columns(LodSurfaces),
    Reduced(Arc<far_summaries::Reduced>),
}
impl SavedFar {
    /// The column `width` blocks wide from `x z` in the chunk
    /// (`Column::reduced`); None when only the decoded chunk has it.
    fn reduced(&self, x: usize, z: usize, width: usize) -> Option<crate::lod::Column> {
        match self {
            Self::Columns(columns) => Some(crate::lod::Column::reduced(columns, x, z, width)),
            Self::Reduced(reduced) => reduced.column(x, z, width).cloned(),
        }
    }
    fn columns(&self) -> Option<&LodSurfaces> {
        match self {
            Self::Columns(columns) => Some(columns),
            Self::Reduced(_) => None,
        }
    }
}

/// Saved chunks kept read for far terrain (each up to tens of kilobytes),
/// and for how long: edits saved later show after it.
const LOD_DECODED: usize = 1024;
const LOD_DECODED_TTL: std::time::Duration = std::time::Duration::from_secs(30);

/// The coarsest far tile spacing whose columns read saved chunks: 16 blocks
/// a column, and 4 with Reduced far detail (`LodSampler::set_approximate`).
pub(super) const SAVED_LOD_STRIDE: i32 = 16;
const SAVED_LOD_STRIDE_REDUCED: i32 = 4;
pub(super) struct SavedLodSampler<G: ChunkGenerator> {
    pub(super) generator: Arc<Persistent<G>>,
    pub(super) inner: Box<dyn crate::streaming::LodSampler>,
    pub(super) cache: std::collections::VecDeque<((i32, i32), Option<SavedFar>)>,
    pub(super) details: Vec<crate::streaming::LodDetail>,
    /// Reduced far detail: saved chunks only in tiles up to
    /// `SAVED_LOD_STRIDE_REDUCED` blocks a column.
    pub(super) approximate: bool,
    /// Chunks the generator decorated for far terrain alone, kept from
    /// earlier sessions; saved chunks take precedence over them.
    pub(super) generated: Arc<crate::lod::cache::DiskCache>,
    /// The generator's far samples from earlier sessions (`lod::bake`).
    pub(super) bake: Option<Arc<crate::lod::bake::LodBake>>,
    /// The save's change log read up to here (`cache` is as of then).
    pub(super) seen: u64,
}
impl<G: ChunkGenerator> SavedLodSampler<G> {
    /// Forget the decoded chunks saved again since the last call, and read
    /// again the details waiting for `drain_details` that were read before
    /// such a save.
    fn catch_up(&mut self) {
        let changed = self.generator.save.far_changes().since(&mut self.seen);
        let touched = |key: &(i32, i32)| match &changed {
            Changed::Chunks(chunks) => chunks.contains(key),
            Changed::All => true,
        };
        if matches!(&changed, Changed::Chunks(chunks) if chunks.is_empty()) {
            return;
        }
        self.cache.retain(|(key, _)| !touched(key));
        if !self.details.iter().any(|(key, _)| touched(key)) {
            return;
        }
        let details = std::mem::take(&mut self.details);
        for (key, columns) in details {
            let columns = if touched(&key) {
                // Read again as `request_detail` reads it; one neither saved
                // nor generated in an earlier session is left out, and far
                // terrain asks for it again.
                match self
                    .saved_columns(key)
                    .or_else(|| self.generated.get(key.0, key.1))
                {
                    Some(columns) => columns,
                    None => continue,
                }
            } else {
                columns
            };
            self.details.push((key, columns));
        }
    }
    /// Chunk `key`'s saved far columns, decoded (`full`) or as its summary
    /// has them where it has one; None where it isn't saved.
    fn saved(&mut self, key: (i32, i32), full: bool) -> Option<SavedFar> {
        let index = self.cache.iter().position(|(at, _)| *at == key);
        let cached = match index.map(|index| self.cache.remove(index).unwrap()) {
            Some((_, Some(SavedFar::Reduced(_)))) | None if full => (
                key,
                self.generator.save.lod_saved_shared(
                    key.0,
                    key.1,
                    true,
                    &self.generator.registry,
                    &self.generator.biomes,
                ),
            ),
            Some(cached) => cached,
            None => (
                key,
                self.generator.save.lod_saved_shared(
                    key.0,
                    key.1,
                    false,
                    &self.generator.registry,
                    &self.generator.biomes,
                ),
            ),
        };
        let saved = cached.1.clone();
        self.cache.push_front(cached);
        self.cache.truncate(128);
        saved
    }
    fn saved_columns(&mut self, key: (i32, i32)) -> Option<LodSurfaces> {
        self.saved(key, true)?.columns().cloned()
    }
    /// The saved column `width` blocks wide from block `x z`, None where its
    /// chunk isn't saved.
    fn saved_column(&mut self, x: i32, z: i32, width: i32) -> Option<crate::lod::Column> {
        let key = (x >> 4, z >> 4);
        let (cx, cz, width) = ((x & 15) as usize, (z & 15) as usize, width as usize);
        // One block a column: only the chunk itself has it.
        if width > 1
            && let Some(column) = self.saved(key, false)?.reduced(cx, cz, width)
        {
            return Some(column);
        }
        let columns = self.saved_columns(key)?;
        Some(crate::lod::Column::reduced(&columns, cx, cz, width))
    }
}
impl<G: ChunkGenerator> crate::streaming::LodSampler for SavedLodSampler<G> {
    fn fork(&self) -> Option<Box<dyn crate::streaming::LodSampler>> {
        Some(Box::new(Self {
            generator: self.generator.clone(),
            inner: self.inner.fork()?,
            cache: Default::default(),
            details: Vec::new(),
            approximate: self.approximate,
            generated: self.generated.clone(),
            bake: self.bake.clone(),
            seen: self.generator.save.far_changes().end(),
        }))
    }
    fn set_approximate(&mut self, approximate: bool) {
        self.approximate = approximate;
        self.inner.set_approximate(approximate);
    }
    fn request_detail(&mut self, chunks: &[(i32, i32)], center: [i32; 2]) {
        self.catch_up();
        let mut missing = Vec::new();
        for &key in chunks {
            // Generated chunks from earlier sessions answer only these
            // requests: reading them for every sampled cell of a coarse tile
            // slowed sampling more than it saved.
            if let Some(columns) = self
                .saved_columns(key)
                .or_else(|| self.generated.get(key.0, key.1))
            {
                self.details.push((key, columns));
            } else {
                missing.push(key);
            }
        }
        self.inner.request_detail(&missing, center);
    }
    fn drain_details(&mut self) -> Vec<crate::streaming::LodDetail> {
        // A chunk saved since it was asked for: read again (here, and the
        // details waiting in `catch_up`), not taken from what was read when
        // it was asked for.
        self.catch_up();
        let mut details = std::mem::take(&mut self.details);
        for (key, generated) in self.inner.drain_details() {
            // A generation batch also returns neighbouring, unrequested chunks.
            // Their saved builds must take precedence too.
            let columns = self.saved_columns(key).unwrap_or_else(|| {
                self.generated.put(key.0, key.1, &generated);
                generated
            });
            details.push((key, columns));
        }
        details
    }
    fn grid(&mut self, x: i32, z: i32, stride: i32, side: usize) -> Vec<crate::lod::Column> {
        self.catch_up();
        // Saved chunks show in tiles up to 16 blocks a column. With Reduced far
        // detail only up to 4 (within about a kilometre): coarser tiles keep
        // the generator's terrain, which saved chunks were made from, since
        // decoding up to 256 saved chunks for each of them held the whole far
        // view back for minutes in large saves. Edits that far away show once
        // their tiles refine on approach.
        let limit = if self.approximate {
            SAVED_LOD_STRIDE_REDUCED
        } else {
            SAVED_LOD_STRIDE
        };
        let cell = |index: usize| {
            (
                x + (index % side) as i32 * stride,
                z + (index / side) as i32 * stride,
            )
        };
        let saved: Vec<Option<crate::lod::Column>> = if stride <= limit {
            (0..side * side)
                .map(|index| {
                    let (wx, wz) = cell(index);
                    self.saved_column(wx, wz, stride)
                })
                .collect()
        } else {
            Vec::new()
        };
        // Every column saved: the generator has nothing to add.
        if !saved.is_empty() && saved.iter().all(Option::is_some) {
            return saved.into_iter().flatten().collect();
        }
        let approximate = self.approximate;
        let baked = (self.bake.as_ref()).and_then(|b| b.grid(approximate, [x, z], stride, side));
        let mut columns = baked.unwrap_or_else(|| {
            let columns = self.inner.grid(x, z, stride, side);
            if let Some(bake) = &self.bake {
                bake.put_grid(approximate, [x, z], stride, side, &columns);
            }
            columns
        });
        for (column, saved) in columns.iter_mut().zip(saved) {
            if let Some(saved) = saved {
                *column = saved;
            }
        }
        columns
    }
    fn sample(&mut self, x: i32, z: i32) -> Option<crate::lod::Surface> {
        self.column(x, z).surface
    }
    fn column(&mut self, x: i32, z: i32) -> crate::lod::Column {
        self.reduced_column(x, z, 1)
    }
    fn reduced_column(&mut self, x: i32, z: i32, width: i32) -> crate::lod::Column {
        self.catch_up();
        if width <= 16
            && let Some(column) = self.saved_column(x, z, width)
        {
            return column;
        }
        self.inner.reduced_column(x, z, width)
    }
}

/// A saved chunk whose record couldn't be read or decoded.
struct Unread;

fn prune_lod_decoded(decoded: &mut LodDecoded) -> bool {
    decoded
        .chunks
        .retain(|_, (at, _)| at.elapsed() < LOD_DECODED_TTL);
    decoded.order.retain(|k| decoded.chunks.contains_key(k));
    if decoded.chunks.capacity() > decoded.chunks.len().saturating_mul(2) {
        decoded.chunks.shrink_to_fit();
    }
    if decoded.order.capacity() > decoded.order.len().saturating_mul(2) {
        decoded.order.shrink_to_fit();
    }
    !decoded.chunks.is_empty()
}

impl SaveDir {
    /// Evicts decoded far-LOD chunks older than `LOD_DECODED_TTL`, drops stale
    /// queue keys left by `far_saved`, and shrinks oversized backing storage.
    /// Returns whether any entries remain.
    pub fn prune_expired_lod_decoded(&self) -> bool {
        let mut decoded = self.lod_decoded.lock().unwrap();
        prune_lod_decoded(&mut decoded)
    }

    /// Clears `lod_decoded` and kept `far_regions` headers, shrinking their
    /// backing storage.
    pub fn clear_lod_caches(&self) {
        {
            let mut decoded = self.lod_decoded.lock().unwrap();
            decoded.chunks.clear();
            decoded.chunks.shrink_to_fit();
            decoded.order.clear();
            decoded.order.shrink_to_fit();
        }
        self.far_regions.clear();
    }

    /// The chunks queued to this level's region files (`queue`).
    pub fn far_changes(&self) -> &far_changes::FarChanges {
        &self.outstanding.far
    }
    /// `chunks` were queued to be saved, readable from the pending writes:
    /// logged and their decoded columns dropped under the decoded columns'
    /// lock (taken before the log's, as `lod_saved_shared` takes them), so
    /// a far read that sees the log can't find the old columns still kept,
    /// and one that read before the log doesn't keep what it read.
    pub(super) fn far_saved(&self, chunks: impl Iterator<Item = (i32, i32)> + Clone) {
        let mut decoded = self.lod_decoded.lock().unwrap();
        self.outstanding.far.push(chunks.clone());
        for key in chunks {
            decoded.chunks.remove(&key);
        }
    }
    /// Clear `chunks` from the region files and wait for it, as a test's
    /// stand-in for any save of them.
    #[cfg(test)]
    pub(crate) fn clear_chunks(&self, chunks: &[(i32, i32)]) -> Result<()> {
        let records = chunks.iter().map(|&key| (key, None)).collect();
        self.write_records("region", records, true)
    }
    /// `lod_saved`, read once for all far sampling threads: each saved
    /// chunk lies under far tiles of several levels, sampled on any thread.
    pub(super) fn lod_saved_shared(
        &self,
        x: i32,
        z: i32,
        full: bool,
        assets: &crate::assets::Assets,
        biomes: &Biomes,
    ) -> Option<SavedFar> {
        if let Some((at, columns)) = self.lod_decoded.lock().unwrap().chunks.get(&(x, z))
            && at.elapsed() < LOD_DECODED_TTL
            && (!full || matches!(columns, SavedFar::Columns(_)))
        {
            return Some(columns.clone());
        }
        let before = self.far_changes().end();
        let columns = self.lod_saved(x, z, full, assets, biomes)?;
        let mut decoded = self.lod_decoded.lock().unwrap();
        // Queued to be saved again while it was read: what was read may be
        // the old save, not kept (`far_saved` logs the change under this
        // lock).
        if self.far_changes().changed_since(before, (x, z)) {
            return Some(columns);
        }
        let needs_prune = decoded.order.front().is_some_and(|k| {
            decoded
                .chunks
                .get(k)
                .is_none_or(|(at, _)| at.elapsed() >= LOD_DECODED_TTL)
        });
        if needs_prune {
            prune_lod_decoded(&mut decoded);
        }
        let fresh = (std::time::Instant::now(), columns.clone());
        if decoded.chunks.insert((x, z), fresh).is_none() {
            decoded.order.push_back((x, z));
            while decoded.order.len() > LOD_DECODED {
                if let Some(old) = decoded.order.pop_front() {
                    decoded.chunks.remove(&old);
                }
            }
        }
        Some(columns)
    }
    /// Read far summaries of this level's chunks, and write them where they
    /// are missing (`far_summaries`): far terrain reads this level.
    pub(super) fn keep_far_summaries(&self, assets: &crate::assets::Assets, biomes: &Biomes) {
        (self.outstanding.summaries)
            .get_or_init(|| Arc::new(far_summaries::FarSummaries::new(&self.root, assets, biomes)));
    }
    /// A saved chunk's far columns: unless `full` is asked for, its summary
    /// where one was written from its record as saved now; else decoded from
    /// the record (and the summary written where it was missing, unless the
    /// chunk was saved again meanwhile).
    pub(super) fn lod_saved(
        &self,
        x: i32,
        z: i32,
        full: bool,
        assets: &crate::assets::Assets,
        biomes: &Biomes,
    ) -> Option<SavedFar> {
        // A save queues the chunk (`pending`), then logs it: a save that
        // raced this read is in the log since `before`, or still pending.
        let before = self.far_changes().end();
        let pending = (self.pending.lock().ok()?).contains_key(&(Folder::Region, x, z));
        let summaries = self
            .outstanding
            .summaries
            .get()
            .filter(|_| !pending && !full);
        // No timestamp while the region is being written: decoded below.
        if let Some(summaries) = summaries
            && let Some(timestamp) = self.far_timestamp(x, z)
        {
            if let far_summaries::Summary::Columns(reduced) = summaries.read(x, z, timestamp) {
                return reduced.map(SavedFar::Reduced);
            }
            let read = self.far_columns(x, z, assets, biomes);
            // A record that couldn't be read or decoded writes no summary:
            // the next read tries again. The clock first: a save queued
            // after the checks that follow takes its timestamp later, past
            // the settled second, so the summary can't pass as its.
            if let Ok(columns) = &read
                && summaries.settled(timestamp)
                && self.far_timestamp(x, z) == Some(timestamp)
                && !self.far_changes().changed_since(before, (x, z))
            {
                let reduced = columns.as_deref().map(far_summaries::Reduced::of);
                summaries.write(x, z, timestamp, reduced.as_ref());
            }
            return read.ok().flatten().map(SavedFar::Columns);
        }
        self.lod_surfaces(x, z, assets, biomes)
            .map(SavedFar::Columns)
    }
    pub(super) fn lod_surfaces(
        &self,
        x: i32,
        z: i32,
        assets: &crate::assets::Assets,
        biomes: &Biomes,
    ) -> Option<LodSurfaces> {
        self.far_columns(x, z, assets, biomes).ok().flatten()
    }
    /// A saved chunk's far columns, None for a proto chunk (it has none), or
    /// `Unread` where its record couldn't be read or decoded.
    fn far_columns(
        &self,
        x: i32,
        z: i32,
        assets: &crate::assets::Assets,
        biomes: &Biomes,
    ) -> std::result::Result<Option<LodSurfaces>, Unread> {
        match self
            .far_chunk(x, z, assets.registry, biomes)
            .ok_or(Unread)?
        {
            BackendChunk::Chunk(chunk) => Ok(Some(decode_chunk_lod_surfaces(
                &chunk, assets, biomes, self.shape,
            ))),
            BackendChunk::Tag(root) => {
                // Proto saves may still be missing decoration from their neighbors.
                if super::chunk_status(&root.tag)
                    .is_some_and(|status| status != "minecraft:full" && status != "full")
                {
                    return Ok(None);
                }
                let columns = decode_lod_surfaces(
                    &root,
                    assets,
                    biomes,
                    self.shape.column(),
                    self.shape.sky_light,
                );
                columns.map(Some).ok_or(Unread)
            }
        }
    }
}

fn chunk_lod_light_layers(chunk: &Chunk, shape: LevelShape) -> Box<[u8]> {
    let layout = shape.column();
    let sky_light = shape.sky_light;
    let top_sky = chunk
        .lit
        .then(|| {
            chunk
                .sections
                .iter()
                .rposition(|s| s.light.any_not(0xF0, 0xF0))
        })
        .flatten();
    let chunk_min_section = chunk.min_y() >> 4;
    let layout_min_section = layout.min_y() >> 4;
    let mut light = vec![0u8; layout.sections() * 4096].into_boxed_slice();
    let mut above = [if sky_light { 15u8 } else { 0 }; 256];
    for li in (0..layout.sections()).rev() {
        let section_y = layout_min_section + li as i32;
        let chunk_si = shape
            .has_section(section_y)
            .then(|| {
                section_y
                    .checked_sub(chunk_min_section)
                    .and_then(|d| usize::try_from(d).ok())
                    .filter(|&si| si < chunk.sections.len())
            })
            .flatten();
        let out = &mut light[li * 4096..(li + 1) * 4096];
        if chunk.lit
            && let Some(si) = chunk_si
        {
            let section_light = &chunk.sections[si].light;
            let has_sky = sky_light && top_sky.is_some_and(|top| si <= top + 1);
            let has_block = section_light.any(15);
            if !has_sky && !has_block {
                for (index, value) in out.iter_mut().enumerate() {
                    *value = above[index & 255] << 4;
                }
            } else if let Light::Uniform(v) = *section_light {
                let block = if has_block { v & 15 } else { 0 };
                if has_sky {
                    out.fill((v & 0xF0) | block);
                } else {
                    for (index, value) in out.iter_mut().enumerate() {
                        *value = above[index & 255] << 4 | block;
                    }
                }
            } else {
                for (index, value) in out.iter_mut().enumerate() {
                    let raw = section_light.get(index);
                    let sky = if has_sky {
                        raw >> 4
                    } else {
                        above[index & 255]
                    };
                    let block = if has_block { raw & 15 } else { 0 };
                    *value = sky << 4 | block;
                }
            }
        } else {
            for (index, value) in out.iter_mut().enumerate() {
                *value = above[index & 255] << 4;
            }
        }
        // Missing sky layers inherit the bottom layer above, as `lod_light_layers` does.
        for (index, value) in above.iter_mut().enumerate() {
            *value = out[index] >> 4;
        }
    }
    light
}

enum SectionBiomes {
    Uniform(u16),
    Quart,
    Block,
}

fn unpack_section_biomes(
    section: &Section,
    biomes: &Biomes,
    values: &mut [u16; 4096],
    raw_buf: &mut [u32; 4096],
) -> SectionBiomes {
    let resolve = |raw: u32| biomes.id(&biomes.saved_name(raw as u16));
    if let Some(raw) = section.biomes.uniform() {
        return SectionBiomes::Uniform(resolve(raw));
    }
    let entries = section.biomes.strategy().entries();
    let len = if entries == 64 { 64 } else { 4096 };
    if let Some(raw_palette) = section.biomes.palette() {
        let mapped: Vec<u16> = raw_palette.iter().map(|&raw| resolve(raw)).collect();
        section
            .biomes
            .unpack_ids_mapped_u16(&mut values[..len], &mapped);
    } else {
        section.biomes.unpack(&mut raw_buf[..len]);
        let mut cache: crate::fast_hash::FxHashMap<u32, u16> = Default::default();
        for (dst, &raw) in values[..len].iter_mut().zip(&raw_buf[..len]) {
            *dst = *cache.entry(raw).or_insert_with(|| resolve(raw));
        }
    }
    if entries == 64 {
        SectionBiomes::Quart
    } else {
        SectionBiomes::Block
    }
}

fn classify_chunk_block(
    raw_id: u32,
    registry: &BlockRegistry,
    properties: &crate::assets::Properties,
    water_state: Option<BlockStateId>,
) -> Option<(BlockStateId, bool, bool)> {
    let state = BlockStateId(raw_id);
    let descriptor = registry.state(state)?;
    Some(classify_lod_state(
        state,
        &descriptor.name,
        properties,
        water_state,
    ))
}

fn decode_chunk_lod_surfaces(
    chunk: &Chunk,
    assets: &crate::assets::Assets,
    biomes: &Biomes,
    shape: LevelShape,
) -> LodSurfaces {
    decode_chunk_lod_surfaces_with(chunk, assets.registry, &assets.properties, biomes, shape)
}

fn decode_chunk_lod_surfaces_with(
    chunk: &Chunk,
    registry: &BlockRegistry,
    properties: &crate::assets::Properties,
    biomes: &Biomes,
    shape: LevelShape,
) -> LodSurfaces {
    let layout = shape.column();
    let water_state = registry.default_state("minecraft:water");
    let mut columns: Box<[crate::lod::Column; 256]> =
        Box::new(std::array::from_fn(|_| crate::lod::Column {
            surface: None,
            spans: crate::lod::Spans::new(),
        }));
    let mut water = [None; 256];
    let light = chunk_lod_light_layers(chunk, shape);
    let chunk_min_section = chunk.min_y() >> 4;
    let layout_min_section = layout.min_y() >> 4;
    let mut indices = [0u16; 4096];
    let mut raw_blocks = [0u32; 4096];
    let mut biome_values = [0u16; 4096];
    let mut biome_raw = [0u32; 4096];
    let mut block_palette = Vec::new();
    let mut global_cache: crate::fast_hash::FxHashMap<u32, Option<(BlockStateId, bool, bool)>> =
        Default::default();

    for li in (0..layout.sections()).rev() {
        let section_y = layout_min_section + li as i32;
        if !shape.has_section(section_y) {
            continue;
        }
        let Some(chunk_si) = section_y
            .checked_sub(chunk_min_section)
            .and_then(|d| usize::try_from(d).ok())
            .filter(|&si| si < chunk.sections.len())
        else {
            continue;
        };
        let section = &chunk.sections[chunk_si];

        enum SectionBlocks {
            Uniform(BlockStateId, bool),
            Paletted,
            Global,
        }

        let mode =
            if let Some(raw_id) = section.blocks.uniform() {
                match classify_chunk_block(raw_id, registry, properties, water_state) {
                    Some((state, fluid, true)) => SectionBlocks::Uniform(state, fluid),
                    _ => continue,
                }
            } else if let Some(raw_palette) = section.blocks.palette() {
                block_palette.clear();
                block_palette.extend(raw_palette.iter().map(|&raw_id| {
                    classify_chunk_block(raw_id, registry, properties, water_state)
                }));
                if !block_palette.iter().flatten().any(|&(_, _, kept)| kept) {
                    continue;
                }
                section.blocks.unpack_ids(&mut indices);
                SectionBlocks::Paletted
            } else {
                section.blocks.unpack(&mut raw_blocks);
                global_cache.clear();
                let mut any_kept = false;
                for &raw_id in &raw_blocks {
                    let entry = *global_cache.entry(raw_id).or_insert_with(|| {
                        classify_chunk_block(raw_id, registry, properties, water_state)
                    });
                    if matches!(entry, Some((_, _, true))) {
                        any_kept = true;
                    }
                }
                if !any_kept {
                    continue;
                }
                SectionBlocks::Global
            };

        let biome_mode = unpack_section_biomes(section, biomes, &mut biome_values, &mut biome_raw);
        for z in 0..16 {
            for x in 0..16 {
                let cell = z * 16 + x;
                let column = &mut columns[cell];
                for y in (0..16).rev() {
                    let block_index = y * 256 + cell;
                    let (state, fluid) = match mode {
                        SectionBlocks::Uniform(state, fluid) => (state, fluid),
                        SectionBlocks::Paletted => {
                            let Some((state, fluid, true)) =
                                block_palette[usize::from(indices[block_index])]
                            else {
                                continue;
                            };
                            (state, fluid)
                        }
                        SectionBlocks::Global => {
                            let Some((state, fluid, true)) = global_cache[&raw_blocks[block_index]]
                            else {
                                continue;
                            };
                            (state, fluid)
                        }
                    };
                    let biome = match biome_mode {
                        SectionBiomes::Uniform(id) => id,
                        SectionBiomes::Quart => biome_values[(y / 4) * 16 + (z / 4) * 4 + x / 4],
                        SectionBiomes::Block => biome_values[block_index],
                    };
                    let height = section_y * 16 + y as i32 + 1;
                    if column.surface.is_none() {
                        if fluid {
                            water[cell].get_or_insert((height, state));
                        } else {
                            column.surface = Some(crate::lod::Surface {
                                height,
                                state,
                                water: water[cell],
                                biome,
                            });
                        }
                    }
                    let face_light =
                        lod_face_light(&light, x, (height - 1 - layout.min_y()) as usize, z);
                    let min = (height - 1) as i16;
                    let max = height as i16;
                    if let Some(previous) = column.spans.last_mut()
                        && previous.min == max
                        && (previous.state, previous.biome, previous.light)
                            == (state, biome, face_light)
                    {
                        previous.min = min;
                    } else {
                        column.spans.push(crate::lod::Span {
                            min,
                            max,
                            state,
                            biome,
                            light: face_light,
                        });
                    }
                }
            }
        }
    }
    for column in &mut *columns {
        column.spans.reverse();
    }
    Arc::from(columns)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::streaming::LodSampler;

    /// A generator that must not be asked: every column is saved.
    struct Unasked;
    impl LodSampler for Unasked {
        fn sample(&mut self, _: i32, _: i32) -> Option<crate::lod::Surface> {
            panic!("a tile of saved chunks needs no generator")
        }
        fn grid(&mut self, _: i32, _: i32, _: i32, _: usize) -> Vec<crate::lod::Column> {
            panic!("a tile of saved chunks needs no generator")
        }
    }

    /// A generator that answers every chunk asked for in detail with
    /// columns of nothing.
    #[derive(Default)]
    struct Empty(Vec<(i32, i32)>);
    impl LodSampler for Empty {
        fn sample(&mut self, _: i32, _: i32) -> Option<crate::lod::Surface> {
            None
        }
        fn request_detail(&mut self, chunks: &[(i32, i32)], _: [i32; 2]) {
            self.0.extend_from_slice(chunks);
        }
        fn drain_details(&mut self) -> Vec<crate::streaming::LodDetail> {
            let empty: LodSurfaces = Arc::new(std::array::from_fn(|_| Default::default()));
            self.0.drain(..).map(|key| (key, empty.clone())).collect()
        }
    }

    /// The test resources, a save in a fresh folder named `name`, and a
    /// chunk at 0 0 of stone at y 60, with a tower up to y 199 at 3 5 when
    /// `tower`.
    fn fixture(
        name: &str,
    ) -> Option<(
        crate::assets::Assets,
        Biomes,
        PathBuf,
        Arc<SaveDir>,
        impl Fn(&crate::assets::Assets, &Biomes, bool) -> NamedTag,
    )> {
        let root = PathBuf::from(std::env::var_os("HORIZON_TEST_RESOURCES")?);
        let assets = crate::assets::Assets::load(&root).expect("assets");
        let biomes = Biomes::load(&horizon_assets::resource_source::ResourceRoot::directory(
            root.clone(),
        ))
        .expect("biomes");
        let chunk = |assets: &crate::assets::Assets, biomes: &Biomes, tower: bool| {
            let stone = assets.registry.default_state("minecraft:stone").unwrap();
            let mut chunk = Chunk::empty(0, 0);
            for i in 0..256i32 {
                chunk.set(i & 15, 60, i >> 4, stone.0);
            }
            if tower {
                for y in 61..200 {
                    chunk.set(3, y, 5, stone.0);
                }
            }
            chunk.lit = true;
            encode(&chunk, assets.registry, biomes)
        };
        let dir = std::env::temp_dir().join(format!("horizon-far-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let save = Arc::new(SaveDir::new(dir.clone(), LevelShape::OVERWORLD));
        Some((assets, biomes, dir, save, chunk))
    }

    fn sampler(
        assets: crate::assets::Assets,
        biomes: Biomes,
        dir: &Path,
        save: &Arc<SaveDir>,
        inner: Box<dyn LodSampler>,
    ) -> SavedLodSampler<crate::testgen::TestTerrain> {
        let terrain = Arc::new(crate::testgen::TestTerrain::new(assets.registry, &biomes).unwrap());
        SavedLodSampler {
            seen: save.far_changes().end(),
            generator: Arc::new(Persistent {
                inner: terrain,
                save: save.clone(),
                registry: Arc::new(assets),
                biomes: Arc::new(biomes),
            }),
            inner,
            cache: Default::default(),
            details: Vec::new(),
            approximate: false,
            generated: Arc::new(crate::lod::cache::DiskCache::new(dir.join("far"), 1)),
            bake: None,
        }
    }

    #[test]
    fn a_chunk_saved_while_it_is_generated_in_detail_answers_as_saved() {
        let Some((assets, biomes, dir, save, chunk)) = fixture("detail") else {
            return;
        };
        let tower = chunk(&assets, &biomes, true);
        let mut sampler = sampler(assets, biomes, &dir, &save, Box::<Empty>::default());
        // Not saved when asked for: the generator makes it.
        sampler.request_detail(&[(0, 0)], [0, 0]);
        save.write_records("region", vec![((0, 0), Some(tower))], false)
            .unwrap();
        let details = sampler.drain_details();
        assert_eq!(details.len(), 1);
        let top = details[0].1[5 * 16 + 3].surface.map(|s| s.height);
        assert_eq!(top, Some(200));
        save.flush().unwrap();
        drop(sampler);
        drop(save);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_detail_waiting_while_its_chunk_is_saved_again_is_read_again() {
        let Some((assets, biomes, dir, save, chunk)) = fixture("detail-again") else {
            return;
        };
        let (flat, tower) = (
            chunk(&assets, &biomes, false),
            chunk(&assets, &biomes, true),
        );
        save.write_records("region", vec![((0, 0), Some(flat))], true)
            .unwrap();
        let mut sampler = sampler(assets, biomes, &dir, &save, Box::new(Unasked));
        // Saved when asked for: its detail waits, read from the save.
        sampler.request_detail(&[(0, 0)], [0, 0]);
        save.write_records("region", vec![((0, 0), Some(tower))], false)
            .unwrap();
        let details = sampler.drain_details();
        assert_eq!(details.len(), 1);
        let top = details[0].1[5 * 16 + 3].surface.map(|s| s.height);
        assert_eq!(top, Some(200));
        save.flush().unwrap();
        drop(sampler);
        drop(save);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_saved_tile_skips_the_generator_and_shows_a_build_once_saved() {
        let Some((assets, biomes, dir, save, chunk)) = fixture("lod") else {
            return;
        };
        let (flat, tower) = (
            chunk(&assets, &biomes, false),
            chunk(&assets, &biomes, true),
        );
        save.write_records("region", vec![((0, 0), Some(flat))], true)
            .unwrap();
        let mut sampler = sampler(assets, biomes, &dir, &save, Box::new(Unasked));
        let height = |columns: &[crate::lod::Column], i: usize| columns[i].surface.unwrap().height;
        let before = sampler.grid(0, 0, 1, 16);
        assert_eq!(height(&before, 5 * 16 + 3), 61);
        // Built on and saved: the next tile shows it, past the decoded
        // chunks kept by the sampler and by the save.
        save.write_records("region", vec![((0, 0), Some(tower))], false)
            .unwrap();
        let after = sampler.grid(0, 0, 1, 16);
        assert_eq!(height(&after, 5 * 16 + 3), 200);
        assert_eq!(after[0], before[0]);
        save.flush().unwrap();
        drop(sampler);
        drop(save);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn prune_expired_lod_decoded_evicts_expired_cleans_stale_order_and_shrinks() {
        let dir = std::env::temp_dir().join(format!("horizon-far-prune-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let save = SaveDir::new(dir.clone(), LevelShape::OVERWORLD);

        let empty: LodSurfaces = Arc::new(std::array::from_fn(|_| Default::default()));
        let expired_at = std::time::Instant::now()
            .checked_sub(LOD_DECODED_TTL + std::time::Duration::from_secs(5))
            .expect("system uptime exceeds LOD_DECODED_TTL + 5s");
        let fresh_at = std::time::Instant::now();

        let (chunks_cap_before, order_cap_before) = {
            let mut decoded = save.lod_decoded.lock().unwrap();
            for i in 0..200 {
                let key = (i, 0);
                decoded
                    .chunks
                    .insert(key, (expired_at, SavedFar::Columns(empty.clone())));
                decoded.order.push_back(key);
            }
            for i in 0..4 {
                let key = (1000 + i, 0);
                decoded
                    .chunks
                    .insert(key, (fresh_at, SavedFar::Columns(empty.clone())));
                decoded.order.push_back(key);
            }
            (decoded.chunks.capacity(), decoded.order.capacity())
        };

        // Simulate `far_saved` removing two fresh keys from `chunks` without touching `order`.
        save.far_saved([(1000, 0), (1001, 0)].into_iter());
        assert_eq!(save.lod_decoded.lock().unwrap().order.len(), 204);

        assert!(save.prune_expired_lod_decoded());
        {
            let decoded = save.lod_decoded.lock().unwrap();
            assert_eq!(decoded.chunks.len(), 2);
            assert!(decoded.chunks.contains_key(&(1002, 0)));
            assert!(decoded.chunks.contains_key(&(1003, 0)));
            assert_eq!(decoded.order.len(), 2);
            assert!(decoded.order.iter().all(|k| decoded.chunks.contains_key(k)));
            assert!(decoded.chunks.capacity() < chunks_cap_before);
            assert!(decoded.order.capacity() < order_cap_before);
        }

        // Clearing empties and shrinks `lod_decoded` completely.
        save.clear_lod_caches();
        {
            let decoded = save.lod_decoded.lock().unwrap();
            assert!(decoded.chunks.is_empty());
            assert!(decoded.order.is_empty());
            assert_eq!(decoded.chunks.capacity(), 0);
            assert_eq!(decoded.order.capacity(), 0);
        }
        assert!(!save.prune_expired_lod_decoded());

        drop(save);
        let _ = fs::remove_dir_all(&dir);
    }

    fn lod_test_registry_and_props() -> (BlockRegistry, crate::assets::Properties, Biomes) {
        let mut defaults = String::from("{");
        let mut states = String::from("[");
        let mut prop_rows = Vec::new();
        let named = [
            ("minecraft:air", true, false, false, false),
            ("minecraft:stone", false, false, true, true),
            ("minecraft:water", false, true, false, false),
            ("minecraft:lava", false, true, false, false),
            ("minecraft:seagrass", false, true, false, false),
            ("minecraft:chorus_plant", false, false, false, false),
            ("minecraft:chorus_flower", false, false, false, false),
            ("minecraft:poppy", false, false, false, false),
        ];
        for (i, &(name, air, fluid, motion, no_leaves)) in named.iter().enumerate() {
            if i > 0 {
                defaults.push(',');
                states.push(',');
            }
            defaults.push_str(&format!("\"{name}\":{i}"));
            let short = name.strip_prefix("minecraft:").unwrap_or(name);
            states.push_str(&format!("[\"{name}\",{air},false,\"{short}\",\"{name}\"]"));
            prop_rows.push((air, fluid, motion, no_leaves));
        }
        // Add enough extra solid blocks to exercise the direct/global block palette (>256 states).
        for extra in 0..270 {
            let id = named.len() + extra;
            let name = format!("test:block_{extra}");
            defaults.push_str(&format!(",\"{name}\":{id}"));
            states.push_str(&format!(
                ",[\"{name}\",false,false,\"block_{extra}\",\"{name}\"]"
            ));
            prop_rows.push((false, false, true, true));
        }
        defaults.push('}');
        states.push(']');
        let facts = format!("{{\"defaults\":{defaults},\"states\":{states}}}");
        let registry = BlockRegistry::from_facts_json(facts.as_bytes()).unwrap();
        let properties = crate::assets::Properties::for_tests(&prop_rows);

        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("data/minecraft/worldgen/biome");
        fs::create_dir_all(&path).unwrap();
        for biome in ["plains", "desert", "the_end"] {
            fs::write(
                path.join(format!("{biome}.json")),
                br#"{"effects":{"water_color":0}}"#,
            )
            .unwrap();
        }
        let resources =
            horizon_assets::resource_source::ResourceRoot::directory(root.path().to_path_buf());
        let biomes = Biomes::load_for_server(&resources).unwrap();
        (registry, properties, biomes)
    }

    #[test]
    fn direct_chunk_lod_surfaces_match_nbt_decode_across_dimensions_and_palettes() {
        let (registry, properties, biomes) = lod_test_registry_and_props();
        let plains = u32::from(biomes.id("minecraft:plains"));
        let desert = u32::from(biomes.id("minecraft:desert"));
        let the_end = u32::from(biomes.id("minecraft:the_end"));

        // Overworld lit chunk: uniform solid section, paletted mixed section (water + seagrass +
        // overhang + ignored poppy + unknown block state), global-palette section, quart +
        // per-block + placeholder biomes, and varying sky/block light.
        let mut overworld = Chunk::empty(2, -3);
        overworld.lit = true;
        // Uniform stone section at y = -64..-48 (section 0).
        {
            let s0 = Arc::make_mut(&mut overworld.sections[0]);
            s0.blocks = PalettedContainer::new(block_strategy(), 1);
            s0.biomes = PalettedContainer::new(BIOME_STRATEGY, desert);
            s0.light = Light::Uniform(0x04);
        }
        // Paletted section at y = 0..16 (section 4) with water, seagrass, overhang, poppy, unknown id.
        for z in 0..16 {
            for x in 0..16 {
                overworld.set(x, 0, z, 1); // stone floor
            }
        }
        overworld.set(1, 1, 1, 2); // water
        overworld.set(1, 2, 1, 4); // seagrass -> mapped to water surface
        overworld.set(2, 1, 2, 7); // poppy -> ignored
        overworld.set(3, 5, 3, 1); // floating stone overhang
        overworld.set(4, 2, 4, 9999); // unknown block state -> ignored like air
        let mut block_biomes = [plains; 4096];
        block_biomes[0] = desert;
        block_biomes[256 + 16 + 1] = 999; // out-of-range placeholder -> plains fallback
        let mut section_light = [0xA0u8; 4096];
        section_light[0] = 0x3C;
        section_light[5 * 256 + 3 * 16 + 3] = 0xF7;
        {
            let s4 = Arc::make_mut(&mut overworld.sections[4]);
            s4.biomes = PalettedContainer::from_values(BLOCK_BIOME_STRATEGY, &block_biomes);
            s4.light = Light::from_slice(&section_light);
        }

        // Global-palette section at y = 16..32 (section 5): >256 distinct block states in z >= 8
        // so columns at z < 5 expose their section-4 surfaces directly.
        let mut global_blocks = [0u32; 4096];
        let mut next_state = 8u32;
        for ly in 0..3usize {
            let z_end = if ly < 2 { 16 } else { 9 };
            for z in 8..z_end {
                for x in 0..16 {
                    global_blocks[ly * 256 + z * 16 + x] = next_state;
                    next_state += 1;
                }
            }
        }
        let mut quart_biomes = [plains; 64];
        quart_biomes[2 * 4] = desert; // quart (x=0..4, ly=0..4, z=8..12)
        {
            let s5 = Arc::make_mut(&mut overworld.sections[5]);
            s5.blocks = PalettedContainer::from_values(block_strategy(), &global_blocks);
            assert!(s5.blocks.is_global());
            s5.biomes = PalettedContainer::from_values(BIOME_STRATEGY, &quart_biomes);
        }

        let plains_id = biomes.id("minecraft:plains");
        let desert_id = biomes.id("minecraft:desert");
        let the_end_id = biomes.id("minecraft:the_end");
        let stone = BlockStateId(1);
        let water_id = BlockStateId(2);
        let lava = BlockStateId(3);
        let chorus_plant = BlockStateId(5);
        let chorus_flower = BlockStateId(6);

        for (lit, shape) in [
            (true, LevelShape::OVERWORLD),
            (false, LevelShape::OVERWORLD),
        ] {
            let mut chunk = overworld.clone();
            chunk.lit = lit;
            let direct =
                decode_chunk_lod_surfaces_with(&chunk, &registry, &properties, &biomes, shape);
            let encoded = encode_with(&chunk, &registry, &biomes, None, shape);
            let via_nbt = decode_lod_surfaces_with(
                &encoded,
                &registry,
                &properties,
                &biomes,
                shape.column(),
                shape.sky_light,
            )
            .expect("nbt decode");
            assert_eq!(direct, via_nbt, "overworld mismatch (lit={lit})");

            // Independent expectations for key Overworld columns (not derived from `via_nbt`).
            // Section 0 (y=-64..-48) has uniform stone + Light::Uniform(0x04) (block=4, sky=0),
            // while section 1 above has default Light::Uniform(0xF0) (sky=15). When lit, y=-49
            // catches sky=15 from section 1, splitting section 0 into [-64..-49] (0x4000) and
            // [-49..-48] (0x40F0); when unlit, all sky is 15 and block is 0 (0x00F0) so it merges.
            let s0_spans = if lit { 2 } else { 1 };

            // (0, 0): stone floor at y=0 (block biome desert) over section 0 (uniform desert).
            let col00 = &direct[0];
            assert_eq!(
                col00.surface,
                Some(crate::lod::Surface {
                    height: 1,
                    state: stone,
                    water: None,
                    biome: desert_id,
                })
            );
            assert_eq!(col00.spans.len(), s0_spans + 1);
            if lit {
                assert_eq!(
                    (
                        col00.spans[0].min,
                        col00.spans[0].max,
                        col00.spans[0].state,
                        col00.spans[0].biome,
                        col00.spans[0].light
                    ),
                    (-64, -49, stone, desert_id, 0x4000)
                );
                assert_eq!(
                    (
                        col00.spans[1].min,
                        col00.spans[1].max,
                        col00.spans[1].state,
                        col00.spans[1].biome,
                        col00.spans[1].light
                    ),
                    (-49, -48, stone, desert_id, 0x40F0)
                );
                assert_eq!(
                    (
                        col00.spans[2].min,
                        col00.spans[2].max,
                        col00.spans[2].state,
                        col00.spans[2].biome,
                        col00.spans[2].light
                    ),
                    // Section 4 at (0,0,0) has 0x3C (sky=3, block=12) and neighbors 0xA0 (sky=10);
                    // below is section 3 with default sky=15 -> packed max (block=12, sky=15) = 0xC0F0.
                    (0, 1, stone, desert_id, 0xC0F0)
                );
            } else {
                assert_eq!(
                    (
                        col00.spans[0].min,
                        col00.spans[0].max,
                        col00.spans[0].state,
                        col00.spans[0].biome,
                        col00.spans[0].light
                    ),
                    (-64, -48, stone, desert_id, 0x00F0)
                );
                assert_eq!(
                    (
                        col00.spans[1].min,
                        col00.spans[1].max,
                        col00.spans[1].state,
                        col00.spans[1].biome,
                        col00.spans[1].light
                    ),
                    (0, 1, stone, desert_id, 0x00F0)
                );
            }

            // (0, 8): global-palette blocks at y=16 (8), y=17 (136), y=18 (264) with quart biome desert.
            let col08 = &direct[8 * 16];
            assert_eq!(
                col08.surface,
                Some(crate::lod::Surface {
                    height: 19,
                    state: BlockStateId(264),
                    water: None,
                    biome: desert_id,
                })
            );
            assert_eq!(col08.spans.len(), s0_spans + 4);
            assert_eq!(
                (
                    col08.spans[s0_spans + 1].min,
                    col08.spans[s0_spans + 1].max,
                    col08.spans[s0_spans + 1].state,
                    col08.spans[s0_spans + 1].biome
                ),
                (16, 17, BlockStateId(8), desert_id)
            );
            assert_eq!(
                (
                    col08.spans[s0_spans + 2].min,
                    col08.spans[s0_spans + 2].max,
                    col08.spans[s0_spans + 2].state,
                    col08.spans[s0_spans + 2].biome
                ),
                (17, 18, BlockStateId(136), desert_id)
            );
            assert_eq!(
                (
                    col08.spans[s0_spans + 3].min,
                    col08.spans[s0_spans + 3].max,
                    col08.spans[s0_spans + 3].state,
                    col08.spans[s0_spans + 3].biome
                ),
                (18, 19, BlockStateId(264), desert_id)
            );

            // (1, 1): seagrass at y=2 converts to water surface at height 3, water at y=1 has
            // placeholder biome 999 -> plains fallback, solid stone surface at y=0 (height 1).
            let col11 = &direct[16 + 1];
            assert_eq!(
                col11.surface,
                Some(crate::lod::Surface {
                    height: 1,
                    state: stone,
                    water: Some((3, water_id)),
                    biome: plains_id,
                })
            );
            assert_eq!(col11.spans.len(), s0_spans + 2);
            assert_eq!(
                (
                    col11.spans[s0_spans].min,
                    col11.spans[s0_spans].max,
                    col11.spans[s0_spans].state
                ),
                (0, 1, stone)
            );
            assert_eq!(
                (
                    col11.spans[s0_spans + 1].min,
                    col11.spans[s0_spans + 1].max,
                    col11.spans[s0_spans + 1].state,
                    col11.spans[s0_spans + 1].biome
                ),
                (1, 3, water_id, plains_id)
            );

            // (2, 2): poppy at y=1 is ignored; surface is stone at y=0 (height 1).
            let col22 = &direct[2 * 16 + 2];
            assert_eq!(
                col22.surface,
                Some(crate::lod::Surface {
                    height: 1,
                    state: stone,
                    water: None,
                    biome: plains_id,
                })
            );
            assert_eq!(col22.spans.len(), s0_spans + 1);

            // (3, 3): floating stone overhang at y=5 (height 6) above stone floor at y=0.
            let col33 = &direct[3 * 16 + 3];
            assert_eq!(
                col33.surface,
                Some(crate::lod::Surface {
                    height: 6,
                    state: stone,
                    water: None,
                    biome: plains_id,
                })
            );
            assert_eq!(col33.spans.len(), s0_spans + 2);
            assert_eq!(
                (col33.spans[s0_spans + 1].min, col33.spans[s0_spans + 1].max),
                (5, 6)
            );

            // (4, 4): unknown block id 9999 at y=2 is ignored like air.
            let col44 = &direct[4 * 16 + 4];
            assert_eq!(
                col44.surface,
                Some(crate::lod::Surface {
                    height: 1,
                    state: stone,
                    water: None,
                    biome: plains_id,
                })
            );
            assert_eq!(col44.spans.len(), s0_spans + 1);
        }

        // Nether (no sky light, lava + block light, plus padding sections outside 0..256 ignored).
        let mut nether = Chunk::with_layout(0, 0, LevelShape::NETHER.column());
        nether.lit = true;
        nether.set(4, 31, 4, 3); // lava
        nether.set(4, 30, 4, 1); // stone beneath lava
        // Put blocks & non-default light in padding sections outside Nether's 0..256 build height
        // (y=-16 in section -1 and y=256 in section 16) to verify `shape.has_section` filtering.
        nether.set(4, 256, 4, 1);
        nether.set(4, -16, 4, 1);
        Arc::make_mut(&mut nether.sections[20]).light = Light::Uniform(0xFF);
        Arc::make_mut(&mut nether.sections[3]).light = Light::Uniform(0xFF);
        let mut nether_light = [0x0Fu8; 4096];
        nether_light[15 * 256 + 4 * 16 + 4] = 0x0E;
        {
            let s5 = Arc::make_mut(&mut nether.sections[5]);
            s5.biomes = PalettedContainer::new(BIOME_STRATEGY, plains);
            s5.light = Light::from_slice(&nether_light);
        }
        let direct_nether = decode_chunk_lod_surfaces_with(
            &nether,
            &registry,
            &properties,
            &biomes,
            LevelShape::NETHER,
        );
        let nbt_nether = decode_lod_surfaces_with(
            &encode_with(&nether, &registry, &biomes, None, LevelShape::NETHER),
            &registry,
            &properties,
            &biomes,
            LevelShape::NETHER.column(),
            LevelShape::NETHER.sky_light,
        )
        .unwrap();
        assert_eq!(direct_nether, nbt_nether);
        let nether_col = &direct_nether[4 * 16 + 4];
        assert_eq!(
            nether_col.surface,
            Some(crate::lod::Surface {
                height: 31,
                state: stone,
                water: Some((32, lava)),
                biome: plains_id,
            })
        );
        assert_eq!(nether_col.spans.len(), 2);
        assert_eq!((nether_col.spans[0].min, nether_col.spans[0].max), (30, 31));
        assert_eq!((nether_col.spans[1].min, nether_col.spans[1].max), (31, 32));
        // Lava at y=31 has block light 14 surrounded by 15 in section 1, and no sky light -> 0xF000.
        assert_eq!(nether_col.spans[1].light, 0xF000);

        // End (chorus plant & flower, plus out-of-build-height padding section ignored).
        let mut end = Chunk::with_layout(0, 0, LevelShape::END.column());
        end.lit = true;
        Arc::make_mut(&mut end.sections[7]).biomes =
            PalettedContainer::new(BIOME_STRATEGY, the_end);
        end.set(7, 60, 7, 1);
        end.set(7, 61, 7, 5); // chorus_plant
        end.set(7, 62, 7, 6); // chorus_flower
        end.set(7, 256, 7, 1); // padding section above build height: must be ignored
        let direct_end =
            decode_chunk_lod_surfaces_with(&end, &registry, &properties, &biomes, LevelShape::END);
        let nbt_end = decode_lod_surfaces_with(
            &encode_with(&end, &registry, &biomes, None, LevelShape::END),
            &registry,
            &properties,
            &biomes,
            LevelShape::END.column(),
            LevelShape::END.sky_light,
        )
        .unwrap();
        assert_eq!(direct_end, nbt_end);
        let end_col = &direct_end[7 * 16 + 7];
        assert_eq!(
            end_col.surface,
            Some(crate::lod::Surface {
                height: 63,
                state: chorus_flower,
                water: None,
                biome: the_end_id,
            })
        );
        assert_eq!(end_col.spans.len(), 3);
        assert_eq!(
            (
                end_col.spans[0].min,
                end_col.spans[0].max,
                end_col.spans[0].state
            ),
            (60, 61, stone)
        );
        assert_eq!(
            (
                end_col.spans[1].min,
                end_col.spans[1].max,
                end_col.spans[1].state
            ),
            (61, 62, chorus_plant)
        );
        assert_eq!(
            (
                end_col.spans[2].min,
                end_col.spans[2].max,
                end_col.spans[2].state
            ),
            (62, 63, chorus_flower)
        );
    }
}
