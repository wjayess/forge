//! Plays the game's sounds in forge (the display editor's ▶ beside a click voice): a sound kit's
//! files are read from the open patch chain, decoded with symphonia (the 1.12 client's sounds are
//! WAV, ADPCM WAV and MP3) and played through bevy_audio as one [`Pcm`] asset.
//!
//! Items: [`ItemSounds`] says what an item's material sounds like (the item editor's ▶).
//!
//! One sound at a time: a new ▶ stops the one playing, as clicking an NPC again does in game.

use std::sync::Arc;
use std::time::Duration;

use anyhow::{anyhow, Result};
use bevy::audio::{AddAudioSource, Decodable, Source};
use bevy::prelude::*;

use benilla_assets::LockRecover;

use crate::world::models::DisplayTables;

/// Decoded audio: interleaved samples.
#[derive(Asset, TypePath, Clone)]
pub struct Pcm {
    channels: u16,
    rate: u32,
    samples: Arc<[f32]>,
}

/// Plays a [`Pcm`] from its start.
pub struct PcmDecoder {
    pcm: Pcm,
    at: usize,
}

impl Iterator for PcmDecoder {
    type Item = f32;

    fn next(&mut self) -> Option<f32> {
        let s = self.pcm.samples.get(self.at).copied();
        self.at += 1;
        s
    }
}

impl Source for PcmDecoder {
    fn current_frame_len(&self) -> Option<usize> {
        Some(self.pcm.samples.len().saturating_sub(self.at))
    }

    fn channels(&self) -> u16 {
        self.pcm.channels
    }

    fn sample_rate(&self) -> u32 {
        self.pcm.rate
    }

    fn total_duration(&self) -> Option<Duration> {
        let frames = self.pcm.samples.len() / self.pcm.channels.max(1) as usize;
        Some(Duration::from_secs_f64(frames as f64 / self.pcm.rate.max(1) as f64))
    }
}

impl Decodable for Pcm {
    type DecoderItem = f32;
    type Decoder = PcmDecoder;

    fn decoder(&self) -> PcmDecoder {
        PcmDecoder {
            pcm: self.clone(),
            at: 0,
        }
    }
}

/// A sound file's bytes, decoded whole.
pub fn decode(bytes: Vec<u8>) -> Result<Pcm> {
    use symphonia::core::codecs::CodecParameters;
    use symphonia::core::formats::TrackType;
    use symphonia::core::io::MediaSourceStream;

    let codecs = symphonia::default::get_codecs();
    let probe = symphonia::default::get_probe();
    let mss = MediaSourceStream::new(Box::new(std::io::Cursor::new(bytes)), Default::default());
    let mut reader = probe.probe(&Default::default(), mss, Default::default(), Default::default())?;
    let track = reader
        .default_track(TrackType::Audio)
        .ok_or_else(|| anyhow!("no sound in the file"))?;
    let track_id = track.id;
    let params = match track.codec_params.as_ref() {
        Some(CodecParameters::Audio(p)) => p.clone(),
        _ => return Err(anyhow!("not an audio track")),
    };
    let rate = params.sample_rate.ok_or_else(|| anyhow!("no sample rate"))?;
    let mut decoder = codecs.make_audio_decoder(&params, &Default::default())?;
    let mut samples: Vec<f32> = Vec::new();
    let mut channels: u16 = 0;
    let mut chunk: Vec<f32> = Vec::new();
    loop {
        match reader.next_packet() {
            Ok(Some(packet)) => {
                if packet.track_id != track_id {
                    continue;
                }
                let buf = decoder.decode(&packet)?;
                channels = buf.num_planes() as u16;
                chunk.clear();
                buf.copy_to_vec_interleaved(&mut chunk);
                samples.extend_from_slice(&chunk);
            }
            Ok(None) => break,
            Err(e) => return Err(e.into()),
        }
    }
    if channels == 0 || samples.is_empty() {
        return Err(anyhow!("the file holds no sound"));
    }
    Ok(Pcm {
        channels,
        rate,
        samples: samples.into(),
    })
}

/// What an item's `material` makes heard in game, as the client decides it (benilla's
/// `sound/sheathe.rs`, `sound/footsteps.rs`): a weapon's or shield's draw sound
/// (`SheatheSoundLookups` by class, subclass and material), else, for chain, plate and leather,
/// the rustle of walking in it worn on the chest (`Material.dbc`'s foley kit). Cloth and the rest
/// make none. Pick-up and put-down sounds come from the item's model, not its material.
pub struct ItemSounds {
    materials: benilla_formats::MaterialCatalog,
    sheathe: benilla_formats::SheatheSoundCatalog,
    kits: benilla_formats::SoundKitCatalog,
}

impl ItemSounds {
    fn load(chain: &mut benilla_formats::Chain) -> Result<Self> {
        Ok(Self {
            materials: benilla_formats::load_material_catalog(chain)?,
            sheathe: benilla_formats::load_sheathe_sound_catalog(chain)?,
            kits: benilla_formats::load_sound_kit_catalog(chain)?,
        })
    }

    /// The files of the sound its material makes, and when it's heard ("when drawn"); `None`
    /// when this material makes no sound on this kind of item.
    pub fn of(&self, class: i64, subclass: i64, material: i64) -> Option<(Vec<String>, &'static str)> {
        let (class, subclass, material) = (class.max(0) as u32, subclass.max(0) as u32, material.max(0) as u32);
        let (kit, when) = if class == 2 || (class == 4 && subclass == 6) {
            (self.sheathe.get(class, subclass, material)?.unsheathe, "when drawn")
        } else {
            (self.materials.foley_kit(material)?, "when walking in it (on the chest)")
        };
        let files: Vec<String> = self.kits.get(kit)?.files.iter().map(|(f, _)| f.clone()).collect();
        (!files.is_empty()).then_some((files, when))
    }
}

/// Sounds asked for, played next frame.
#[derive(Resource, Default)]
pub struct Sounds {
    /// What items' materials sound like, read once the client's tables are open.
    pub items: Option<Arc<ItemSounds>>,
    items_tried: bool,
    /// A sound kit's files: one of them plays, picked at random as the client does.
    queued: Option<Vec<String>>,
    /// The one playing.
    playing: Option<Entity>,
    /// Picks the file (a counter is random enough for ▶).
    turn: usize,
}

impl Sounds {
    /// Play one of these files (archive paths). Nothing when the list is empty.
    pub fn play(&mut self, files: &[String]) {
        if !files.is_empty() {
            self.queued = Some(files.to_vec());
        }
    }
}

fn play_queued(
    mut commands: Commands,
    mut sounds: ResMut<Sounds>,
    tables: Option<Res<DisplayTables>>,
    mut assets: ResMut<Assets<Pcm>>,
    cfg: Res<crate::startup::config::ForgeConfig>,
) {
    let Some(files) = sounds.queued.take() else { return };
    let Some(tables) = tables else { return };
    sounds.turn = sounds.turn.wrapping_add(1);
    let file = &files[sounds.turn % files.len()];
    let bytes = {
        let mut chain = tables.chain.lock_recover();
        chain.read_file(file)
    };
    let pcm = match bytes.and_then(decode) {
        Ok(p) => p,
        Err(e) => {
            warn!("forge: playing {file}: {e:#}");
            return;
        }
    };
    if let Some(old) = sounds.playing.take() {
        commands.entity(old).try_despawn();
    }
    let handle = assets.add(pcm);
    sounds.playing = Some(
        commands
            .spawn((
                AudioPlayer::<Pcm>(handle),
                PlaybackSettings::DESPAWN.with_volume(bevy::audio::Volume::Linear(
                    cfg.config.viewer.volume.clamp(0.0, 1.0),
                )),
            ))
            .id(),
    );
}

fn load_item_sounds(mut sounds: ResMut<Sounds>, tables: Option<Res<DisplayTables>>) {
    if sounds.items_tried {
        return;
    }
    let Some(tables) = tables else { return };
    sounds.items_tried = true;
    let loaded = {
        let mut chain = tables.chain.lock_recover();
        ItemSounds::load(&mut chain)
    };
    match loaded {
        Ok(t) => sounds.items = Some(Arc::new(t)),
        Err(e) => warn!("forge: item sounds: {e:#}"),
    }
}

pub struct SoundPlugin;

impl Plugin for SoundPlugin {
    fn build(&self, app: &mut App) {
        app.add_audio_source::<Pcm>()
            .init_resource::<Sounds>()
            .add_systems(Update, (load_item_sounds, play_queued));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A tiny 16-bit mono WAV decodes to its samples.
    #[test]
    fn a_wav_decodes() {
        let samples: [i16; 4] = [0, 16384, -16384, 0];
        let data: Vec<u8> = samples.iter().flat_map(|s| s.to_le_bytes()).collect();
        let mut wav = Vec::new();
        wav.extend_from_slice(b"RIFF");
        wav.extend_from_slice(&(36 + data.len() as u32).to_le_bytes());
        wav.extend_from_slice(b"WAVEfmt ");
        wav.extend_from_slice(&16u32.to_le_bytes());
        wav.extend_from_slice(&1u16.to_le_bytes()); // PCM
        wav.extend_from_slice(&1u16.to_le_bytes()); // mono
        wav.extend_from_slice(&22050u32.to_le_bytes());
        wav.extend_from_slice(&44100u32.to_le_bytes());
        wav.extend_from_slice(&2u16.to_le_bytes());
        wav.extend_from_slice(&16u16.to_le_bytes());
        wav.extend_from_slice(b"data");
        wav.extend_from_slice(&(data.len() as u32).to_le_bytes());
        wav.extend_from_slice(&data);
        let pcm = decode(wav).unwrap();
        assert_eq!((pcm.channels, pcm.rate, pcm.samples.len()), (1, 22050, 4));
        assert!((pcm.samples[1] - 0.5).abs() < 0.01);
    }

    /// A metal sword rings when drawn, plate rustles, cloth is silent (`FORGE_TEST_DATA`).
    #[test]
    fn item_materials_sound() {
        let Some(mut chain) = crate::client::dbc::tests::chain() else { return };
        let t = ItemSounds::load(&mut chain).unwrap();
        let (files, when) = t.of(2, 7, 1).expect("a metal sword's draw sound");
        assert_eq!(when, "when drawn");
        for f in &files {
            decode(chain.read_file(f).unwrap()).unwrap();
        }
        assert!(t.of(4, 4, 6).is_some(), "plate rustles");
        assert!(t.of(4, 1, 7).is_none(), "cloth is silent");
    }

    /// Every voice kit file in the real client decodes (`FORGE_TEST_DATA`).
    #[test]
    fn the_games_voices_decode() {
        let Some(mut chain) = crate::client::dbc::tests::chain() else { return };
        let kits = crate::client::tables::read(&mut chain, &crate::client::schemas::SOUND_ENTRIES).unwrap();
        let mut tried = 0;
        for r in kits.rows.iter().filter(|r| {
            crate::records::record::text(r, "Name").to_lowercase().contains("greeting")
        }).take(40) {
            let dir = crate::records::record::text(r, "DirectoryBase");
            let f = crate::records::record::text(r, "File0");
            if f.is_empty() {
                continue;
            }
            let path = format!("{}\\{}", dir.trim_end_matches('\\'), f);
            let Ok(bytes) = chain.read_file(&path) else { continue };
            decode(bytes).unwrap_or_else(|e| panic!("{path}: {e:#}"));
            tried += 1;
        }
        assert!(tried > 10, "only {tried} greeting files found");
    }
}
