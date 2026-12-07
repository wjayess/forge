//! Body textures for humanoid NPCs without a baked one: the skin, face, hair and armour pieces
//! blitted into one atlas by benilla's compositor (`CharSections::composite_plan`), run off the
//! main thread. The display is built at once against a reserved image handle, which fills in when
//! the composite lands, so a composited NPC never waits to appear.

use std::sync::Mutex;

use bevy::prelude::*;
use bevy::tasks::{block_on, futures_lite::future, AsyncComputeTaskPool, Task};

use benilla_assets::{for_upload, repeat_texture_authored, LockRecover};
use benilla_formats::{BlpMipChain, Chain, NpcAppearance};

use super::display::{worn, Resolve};

/// Composites in flight: the image each will fill, and the work.
#[derive(Resource, Default)]
pub struct Composites {
    jobs: Vec<(Handle<Image>, Task<Option<BlpMipChain>>)>,
}

/// Start compositing `npc`'s body; the handle it will fill, or `None` without the tables or a
/// base skin row (the display then shows bare skin).
pub fn start(npc: &NpcAppearance, ctx: &mut Resolve) -> Option<Handle<Image>> {
    let tables = ctx.tables;
    let sections = tables.sections.as_ref()?;
    let plan = sections.composite_plan(
        npc.race,
        npc.sex,
        npc.skin,
        npc.face,
        npc.facial_hair,
        npc.hair_style,
        npc.hair_color,
        worn(npc, tables),
        None,
        false,
    )?;
    let chain = tables.chain.clone();
    let task = AsyncComputeTaskPool::get().spawn(async move {
        plan.run(|path| read_texture(&chain, path))
            .map_err(|e| warn!("forge: body composite failed: {e:#}"))
            .ok()
    });
    let handle = ctx.images.reserve_handle();
    ctx.composites.jobs.push((handle.clone(), task));
    Some(handle)
}

/// Read and decode one texture off the chain, locked only to find its archive.
fn read_texture(chain: &Mutex<Chain>, path: &str) -> anyhow::Result<BlpMipChain> {
    let name = path.replace('/', "\\");
    let archive = chain.lock_recover().archive_for(&name)?;
    let bytes = archive.read_file(&name)?;
    benilla_formats::blp_bytes_to_mip_chain(&bytes)
}

/// Upload every finished composite into the image its display is already drawing with.
pub fn land_composites(mut composites: ResMut<Composites>, mut images: ResMut<Assets<Image>>) {
    if composites.jobs.is_empty() {
        return;
    }
    composites
        .jobs
        .retain_mut(|(handle, task)| match block_on(future::poll_once(task)) {
            Some(result) => {
                if let Some(atlas) = result {
                    let image = repeat_texture_authored(for_upload(atlas), (true, true));
                    let _ = images.insert(handle.id(), image);
                }
                false
            }
            None => true,
        });
}
