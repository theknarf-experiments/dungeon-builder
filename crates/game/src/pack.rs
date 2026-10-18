//! Asset pack manifest: everything the editor knows about the bundled model pack.
//!
//! The pack is described by `dungeon_pack/pack.ron`. It is loaded once into a
//! process-wide [`Pack`] that pure functions read through [`get`].
use serde::Deserialize;
use std::{
    ops::Deref,
    path::{Path, PathBuf},
    sync::OnceLock,
};

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PackManifest {
    pub name: String,
    pub models: Models,
    pub grid: Grid,
    pub walls: Walls,
    pub stairs: Stairs,
    pub doors: Doors,
    pub floors: Floors,
    /// Free-positioned props in gallery order. The index is the protocol kind,
    /// so entries are only ever appended.
    #[serde(default)]
    pub props: Vec<PropDef>,
}

/// One prop. `id` is its stable protocol name. Without `mount` the prop stands
/// on the floor (or on top of another prop); with it the prop hangs on a wall.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PropDef {
    pub id: String,
    pub label: String,
    /// Model to spawn; defaults to `id`.
    #[serde(default)]
    pub model: Option<String>,
    /// Present for props that hang on a wall section instead of standing on the floor.
    #[serde(default)]
    pub mount: Option<WallMount>,
    /// A point light the prop emits, for torches and candles.
    #[serde(default)]
    pub light: Option<PropLight>,
}

/// A point light attached to a prop, in the model's local space.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PropLight {
    /// Linear RGB colour, each 0..=1.
    pub color: [f32; 3],
    /// Luminous power in lumens.
    pub intensity: f32,
    /// Range in world units.
    pub range: f32,
    /// Offset of the light from the model origin.
    pub offset: [f32; 3],
}

/// How a wall-mounted prop's model origin sits against a wall. The model's +Z
/// faces into the room; the editor turns it to match the wall.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WallMount {
    /// Height of the model origin above the floor the wall stands on.
    pub height: f32,
    /// Distance from the wall's centre line to the model origin, toward the room
    /// (0 for models authored around the wall centre, half the wall thickness for
    /// models authored against the wall face).
    pub inset: f32,
}

impl PropDef {
    /// Name of the model this prop spawns.
    pub fn model(&self) -> &str {
        self.model.as_deref().unwrap_or(&self.id)
    }
}

/// Axis-aligned model bounds, as (min, max).
pub type Bounds = (bevy::math::Vec3, bevy::math::Vec3);

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Models {
    /// Directory holding the model files, relative to the manifest.
    pub dir: PathBuf,
    #[serde(default = "default_extension")]
    pub extension: String,
    /// Index of the glTF scene to spawn and collide with.
    #[serde(default)]
    pub scene: usize,
}

fn default_extension() -> String {
    "gltf".into()
}

/// Grid dimensions in world units.
///
/// Cell, edge and vertex geometry always read the installed global pack, so a
/// fixture pack parsed in tests cannot change them.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Grid {
    /// Width of one floor cell.
    pub tile: f32,
    /// Height between storeys, in whole world units.
    pub floor_step: i32,
    /// Height of the walkable floor top above a cell's y.
    pub floor_surface: f32,
}

/// Wall section dimensions in world units. A section spans one tile.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Walls {
    pub height: f32,
    /// Half thickness of the box used to pick walls with the mouse.
    pub pick_half_depth: f32,
    /// Half thickness of the box props must stay out of.
    pub clearance_half_depth: f32,
    /// Full thickness of the selected-wall highlight.
    pub highlight_depth: f32,
    pub junctions: Junctions,
    /// Section models an edge can be converted to, in editor order. The first
    /// entry is the plain wall, which means "no override".
    pub styles: Vec<WallStyleDef>,
}

/// One wall section style. `id` is its stable protocol name.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WallStyleDef {
    pub id: String,
    pub label: String,
    /// Model spanning the edge; may be empty only for an `open` style.
    #[serde(default)]
    pub asset: String,
    /// The model contains a door leaf that playtesting can open.
    #[serde(default)]
    pub door: bool,
    /// No model at all: the edge is left open, with no wall or collision.
    #[serde(default)]
    pub open: bool,
}

/// Models placed on grid vertices where plain wall edges meet, by arm count.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Junctions {
    pub end: JunctionDef,
    pub straight: JunctionDef,
    pub corner: JunctionDef,
    pub tee: JunctionDef,
    pub cross: JunctionDef,
}

impl Junctions {
    fn entries(&self) -> [(&'static str, &JunctionDef); 5] {
        [
            ("end", &self.end),
            ("straight", &self.straight),
            ("corner", &self.corner),
            ("tee", &self.tee),
            ("cross", &self.cross),
        ]
    }
}

/// One junction model. `base_mask` holds the unrotated model's arms as bits:
/// +X = 1, +Z = 2, -X = 4, -Z = 8.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct JunctionDef {
    pub asset: String,
    pub base_mask: u8,
}

/// The one-cell stair model, which rises one `grid.floor_step` over one tile.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Stairs {
    /// Stair model. Unrotated, its high end is local Z=0 and its low end Z=tile.
    pub asset: String,
    /// Floor model laid under the stair's base cell.
    pub under_floor: String,
    /// Distance from the base cell centre to the model origin, toward the ascent.
    pub ascent_offset: f32,
    /// Half height of the box used to pick a stair with the mouse.
    pub pick_half_height: f32,
    /// Simplified collision ramp; without it the stair collides with its mesh.
    #[serde(default)]
    pub ramp: Option<Ramp>,
}

/// Collision ramp in the stair model's local space. It rises `grid.floor_step`
/// from Z=tile to Z=0.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Ramp {
    /// Half width of the whole ramp, rails included.
    pub half_width: f32,
    /// Half width of the walkable tread between the rails.
    pub tread_half_width: f32,
    /// Height of the tread surface above the slope line.
    pub tread_lift: f32,
    /// Height of the rail tops above the slope line.
    pub rail_lift: f32,
    /// Local y of the ramp's underside.
    pub bottom: f32,
}

/// Doors in door wall styles.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Doors {
    /// Model nodes whose name ends with this are the swinging leaf.
    pub leaf_suffix: String,
    /// Open leaf rotation about Y, in quarter turns (negative is clockwise).
    pub open_quarter_turns: i8,
    /// Players closer than this to a door's centre cannot close it.
    pub clearance: f32,
}

/// Floor materials a room cell can be painted with.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Floors {
    /// Styles in editor order. The first entry is the default for unpainted cells.
    pub styles: Vec<FloorStyleDef>,
}

/// One floor style. `label` is its stable protocol name.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FloorStyleDef {
    pub label: String,
    /// Players may spawn on this floor.
    pub safe_spawn: bool,
    pub recipe: FloorRecipe,
}

/// How a run of cells of one style is tiled with models.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub enum FloorRecipe {
    /// A tile-sized `large` model on one cell in `large_every` (by cell hash);
    /// otherwise the cell is split into `subdivide`x`subdivide` `small` pieces.
    /// A small piece picks `small[variant % small_modulo]` (modulo defaults to
    /// `small.len()`), falling back to `small_fallback` past the end of `small`.
    /// `rotate` turns each piece by a hashed quarter turn.
    Mixed {
        large: String,
        large_every: u32,
        subdivide: u32,
        rotate: bool,
        small: Vec<String>,
        #[serde(default)]
        small_modulo: Option<u32>,
        #[serde(default)]
        small_fallback: Option<String>,
    },
    /// A `cells`x`cells` `block` model where a square of same-style cells in one
    /// room fits (its origin at the square's centre), else a tile-sized `single`.
    Block {
        block: String,
        cells: u32,
        single: String,
    },
    /// One tile-sized model per cell.
    Single { asset: String, rotate: bool },
}

impl FloorRecipe {
    /// Every model the recipe can place, with the field naming it.
    fn assets(&self) -> Vec<(&'static str, &str)> {
        match self {
            FloorRecipe::Mixed {
                large,
                small,
                small_fallback,
                ..
            } => [("large", large.as_str())]
                .into_iter()
                .chain(small.iter().map(|s| ("small", s.as_str())))
                .chain(
                    small_fallback
                        .iter()
                        .map(|s| ("small_fallback", s.as_str())),
                )
                .collect(),
            FloorRecipe::Block { block, single, .. } => {
                vec![("block", block.as_str()), ("single", single.as_str())]
            }
            FloorRecipe::Single { asset, .. } => vec![("asset", asset.as_str())],
        }
    }
}

#[derive(Debug)]
pub struct Pack {
    manifest: PackManifest,
    /// Directory containing the manifest; manifest paths are relative to it.
    root: PathBuf,
    /// Per-prop model bounds, read on first use. A missing or broken model
    /// disables only its own prop.
    prop_bounds: OnceLock<Vec<Result<Bounds, String>>>,
}

impl Deref for Pack {
    type Target = PackManifest;
    fn deref(&self) -> &PackManifest {
        &self.manifest
    }
}

impl Pack {
    /// Parses and validates a manifest whose relative paths resolve against `root`.
    pub fn parse(text: &str, root: PathBuf) -> Result<Pack, String> {
        let manifest: PackManifest =
            ron::from_str(text).map_err(|e| format!("Invalid pack manifest: {e}"))?;
        if manifest.grid.tile.is_nan() || manifest.grid.tile <= 0. {
            return Err(format!(
                "grid.tile must be greater than 0, got {}",
                manifest.grid.tile
            ));
        }
        if manifest.grid.floor_step <= 0 {
            return Err(format!(
                "grid.floor_step must be greater than 0, got {}",
                manifest.grid.floor_step
            ));
        }
        if !(-3..=3).contains(&manifest.doors.open_quarter_turns) {
            return Err(format!(
                "doors.open_quarter_turns must be in -3..=3, got {}",
                manifest.doors.open_quarter_turns
            ));
        }
        if manifest.doors.leaf_suffix.is_empty() {
            return Err("doors.leaf_suffix must not be empty".into());
        }
        if manifest.models.extension.is_empty() {
            return Err("models.extension must not be empty".into());
        }
        validate_junctions(&manifest.walls.junctions)?;
        validate_wall_styles(&manifest.walls.styles)?;
        validate_floor_styles(&manifest.floors.styles)?;
        validate_props(&manifest.props)?;
        Ok(Pack {
            manifest,
            root,
            prop_bounds: OnceLock::new(),
        })
    }

    /// Reads, parses and validates the manifest at `path`, and checks that its
    /// model directory exists.
    pub fn load(path: &Path) -> Result<Pack, String> {
        let text = std::fs::read_to_string(path)
            .map_err(|e| format!("Cannot read pack manifest {}: {e}", path.display()))?;
        // Absolute, because Bevy resolves a relative asset root against the
        // executable's directory rather than the working directory.
        let root = std::path::absolute(path)
            .map_err(|e| format!("Cannot resolve pack manifest {}: {e}", path.display()))?
            .parent()
            .unwrap_or(Path::new("."))
            .to_path_buf();
        let pack = Self::parse(&text, root).map_err(|e| format!("{}: {e}", path.display()))?;
        let dir = pack.models_dir();
        if !dir.is_dir() {
            return Err(format!(
                "{}: models.dir {} of pack \"{}\" is not a directory",
                path.display(),
                dir.display(),
                pack.name
            ));
        }
        let junctions = pack
            .walls
            .junctions
            .entries()
            .map(|(name, def)| (format!("walls.junctions.{name}.asset"), &def.asset));
        let styles = pack
            .walls
            .styles
            .iter()
            .enumerate()
            .filter(|(_, s)| !s.open)
            .map(|(i, s)| (format!("walls.styles[{i}].asset"), &s.asset));
        let floors = pack.floors.styles.iter().enumerate().flat_map(|(i, s)| {
            s.recipe
                .assets()
                .into_iter()
                .map(move |(field, asset)| (format!("floors.styles[{i}].recipe.{field}"), asset))
        });
        for (field, asset) in [
            ("stairs.asset".to_string(), pack.stairs.asset.as_str()),
            ("stairs.under_floor".to_string(), &pack.stairs.under_floor),
        ]
        .into_iter()
        .chain(junctions.map(|(f, a)| (f, a.as_str())))
        .chain(styles.map(|(f, a)| (f, a.as_str())))
        .chain(floors)
        {
            let file = pack.model_file(asset);
            if !file.is_file() {
                return Err(format!(
                    "{}: {field} model {} does not exist",
                    path.display(),
                    file.display()
                ));
            }
        }
        Ok(pack)
    }

    pub fn models_dir(&self) -> PathBuf {
        self.root.join(&self.models.dir)
    }

    /// Path on disk of the model for `asset`.
    pub fn model_file(&self, asset: &str) -> PathBuf {
        self.models_dir()
            .join(format!("{asset}.{}", self.models.extension))
    }

    /// Half the width of one floor cell.
    pub fn half_tile(&self) -> f32 {
        self.grid.tile / 2.
    }

    /// Whether the glTF node `name` is a door leaf that swings open.
    pub fn is_door_leaf(&self, name: &str) -> bool {
        name.ends_with(&self.doors.leaf_suffix)
    }

    /// Rotation about Y of an open door leaf, in radians.
    pub fn door_open_angle(&self) -> f32 {
        self.doors.open_quarter_turns as f32 * std::f32::consts::FRAC_PI_2
    }

    /// Bevy asset path (relative to [`Pack::models_dir`]) of the scene for `asset`.
    pub fn scene_path(&self, asset: &str) -> String {
        format!(
            "{asset}.{}#Scene{}",
            self.models.extension, self.models.scene
        )
    }

    /// Model bounds of prop `kind`, or `None` for an unknown kind or a model
    /// that cannot be read. Each unreadable model is reported once.
    pub fn prop_bounds(&self, kind: usize) -> Option<Bounds> {
        self.prop_bounds
            .get_or_init(|| {
                self.props
                    .iter()
                    .map(|def| {
                        let bounds =
                            crate::physics::model_bounds(self, &self.model_file(def.model()));
                        if let Err(e) = &bounds {
                            bevy::log::warn!("Prop \"{}\" is unavailable: {e}", def.id);
                        }
                        bounds
                    })
                    .collect()
            })
            .get(kind)?
            .as_ref()
            .ok()
            .copied()
    }
}

/// Lower-case alphanumerics only, so "Door / scaffold", "door_scaffold" and
/// "DoorScaffold" all compare equal.
pub fn normalize(text: &str) -> String {
    text.chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

/// Checks that the names in `ids` (one per entry, by which the remote protocol
/// looks entries up) stay distinct when looked up by a normalized name.
fn validate_ids<'a>(
    list: &str,
    field: &str,
    ids: impl Iterator<Item = &'a str>,
) -> Result<(), String> {
    let mut seen = std::collections::HashMap::new();
    for (i, id) in ids.enumerate() {
        let key = normalize(id);
        if key.is_empty() {
            return Err(format!(
                "{list}[{i}].{field} \"{id}\" has no letters or digits"
            ));
        }
        if let Some((j, other)) = seen.insert(key, (i, id)) {
            return Err(format!(
                "{list}[{i}].{field} \"{id}\" is not unique: it matches {list}[{j}].{field} \"{other}\" \
                 ignoring case and punctuation"
            ));
        }
    }
    Ok(())
}

/// Checks that props are uniquely named and name a model.
fn validate_props(props: &[PropDef]) -> Result<(), String> {
    for (i, prop) in props.iter().enumerate() {
        if prop.id.is_empty() {
            return Err(format!("props[{i}].id must not be empty"));
        }
        if prop.model().is_empty() {
            return Err(format!("props[{i}].model must not be empty"));
        }
        if let Some(mount) = prop.mount
            && !(mount.height.is_finite() && mount.inset.is_finite())
        {
            return Err(format!(
                "props[{i}].mount must have finite height and inset"
            ));
        }
        if let Some(light) = prop.light
            && !(light.intensity.is_finite()
                && light.intensity >= 0.
                && light.range.is_finite()
                && light.range > 0.
                && light.color.iter().all(|c| (0. ..=1.).contains(c))
                && light.offset.iter().all(|o| o.is_finite()))
        {
            return Err(format!(
                "props[{i}].light needs a colour in 0..=1, a non-negative intensity, a positive range and a finite offset"
            ));
        }
    }
    validate_ids("props", "id", props.iter().map(|p| p.id.as_str()))
}

/// Checks that wall styles are present, uniquely named and indexable by `u16`.
fn validate_wall_styles(styles: &[WallStyleDef]) -> Result<(), String> {
    if styles.is_empty() {
        return Err("walls.styles must not be empty; the first entry is the plain wall".into());
    }
    if styles.len() > u16::MAX as usize {
        return Err(format!(
            "walls.styles has {} entries, more than {}",
            styles.len(),
            u16::MAX
        ));
    }
    for (i, style) in styles.iter().enumerate() {
        if style.id.is_empty() {
            return Err(format!("walls.styles[{i}].id must not be empty"));
        }
        if style.open {
            if i == 0 {
                return Err("walls.styles[0] is the plain wall and cannot be open".into());
            }
            if style.door {
                return Err(format!("walls.styles[{i}] cannot be both open and a door"));
            }
        } else if style.asset.is_empty() {
            return Err(format!("walls.styles[{i}].asset must not be empty"));
        }
    }
    validate_ids("walls.styles", "id", styles.iter().map(|s| s.id.as_str()))
}

/// Checks that floor styles are present, uniquely labelled and have usable recipes.
fn validate_floor_styles(styles: &[FloorStyleDef]) -> Result<(), String> {
    if styles.is_empty() {
        return Err("floors.styles must not be empty; the first entry is the default floor".into());
    }
    validate_ids(
        "floors.styles",
        "label",
        styles.iter().map(|s| s.label.as_str()),
    )?;
    for (i, style) in styles.iter().enumerate() {
        let field = format!("floors.styles[{i}]");
        for (name, asset) in style.recipe.assets() {
            if asset.is_empty() {
                return Err(format!("{field}.recipe.{name} must not be empty"));
            }
        }
        match &style.recipe {
            FloorRecipe::Mixed {
                large_every,
                subdivide,
                small,
                small_modulo,
                small_fallback,
                ..
            } => {
                if *large_every == 0 {
                    return Err(format!("{field}.recipe.large_every must be at least 1"));
                }
                if *subdivide == 0 {
                    return Err(format!("{field}.recipe.subdivide must be at least 1"));
                }
                if small.is_empty() && small_fallback.is_none() {
                    return Err(format!(
                        "{field}.recipe.small must not be empty unless small_fallback is set"
                    ));
                }
                // The interpreter picks `small[variant % modulo]`, where the
                // modulo defaults to `small.len()`; an empty list needs an
                // explicit modulo or that would divide by zero.
                if small.is_empty() && small_modulo.is_none() {
                    return Err(format!(
                        "{field}.recipe.small must not be empty unless small_modulo is set"
                    ));
                }
                if let Some(m) = small_modulo {
                    if (*m as usize) < small.len() || *m == 0 {
                        return Err(format!(
                            "{field}.recipe.small_modulo must be at least 1 and at least the {} small models, got {m}",
                            small.len()
                        ));
                    }
                    if (*m as usize) > small.len() && small_fallback.is_none() {
                        return Err(format!(
                            "{field}.recipe.small_modulo exceeds the small models, so small_fallback must be set"
                        ));
                    }
                }
            }
            FloorRecipe::Block { cells, .. } => {
                if *cells < 2 {
                    return Err(format!(
                        "{field}.recipe.cells must be at least 2, got {cells}"
                    ));
                }
            }
            FloorRecipe::Single { .. } => {}
        }
    }
    Ok(())
}

/// Checks that each junction's `base_mask` has the shape its slot implies.
fn validate_junctions(junctions: &Junctions) -> Result<(), String> {
    for (name, def) in junctions.entries() {
        let mask = def.base_mask;
        let valid = mask <= 15
            && match name {
                "end" => mask.count_ones() == 1,
                "straight" => mask == 0b0101 || mask == 0b1010,
                // Two bits that are neighbours in the cyclic order +X, +Z, -X, -Z.
                "corner" => mask.count_ones() == 2 && mask != 0b0101 && mask != 0b1010,
                "tee" => mask.count_ones() == 3,
                _ => mask == 0b1111,
            };
        if !valid {
            let expected = match name {
                "end" => "one bit",
                "straight" => "0b0101 or 0b1010",
                "corner" => "two adjacent bits",
                "tee" => "three bits",
                _ => "0b1111",
            };
            return Err(format!(
                "walls.junctions.{name}.base_mask must be {expected} of 0b1111, got {mask:#06b}"
            ));
        }
        if def.asset.is_empty() {
            return Err(format!("walls.junctions.{name}.asset must not be empty"));
        }
    }
    Ok(())
}

static PACK: OnceLock<Pack> = OnceLock::new();

/// The bundled pack manifest, `<project root>/dungeon_pack/pack.ron`.
pub fn default_path() -> PathBuf {
    crate::project_root().join("dungeon_pack/pack.ron")
}

/// Installs the process-wide pack. Call once, before anything reads [`get`].
pub fn install(pack: Pack) -> Result<(), String> {
    PACK.set(pack)
        .map_err(|_| "The asset pack is already installed".to_string())
}

/// The installed pack. Loads `dungeon_pack/pack.ron` on first use when nothing
/// was installed (as in tests), panicking with the load error. It never reads
/// `DUNGEON_PACK`; only `main` does, so tests stay hermetic.
pub fn get() -> &'static Pack {
    PACK.get_or_init(|| Pack::load(&default_path()).unwrap_or_else(|e| panic!("{e}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kaykit_text() -> String {
        std::fs::read_to_string(default_path()).unwrap()
    }

    #[test]
    fn kaykit_manifest_parses() {
        let pack = Pack::load(&default_path()).unwrap();
        assert_eq!(pack.name, "KayKit Dungeon Remastered");
        assert_eq!(pack.grid.tile, 4.0);
        assert_eq!(pack.half_tile(), 2.0);
        assert_eq!(pack.grid.floor_step, 4);
    }

    /// Checks a pack's grid and stair numbers against its model bounds. The
    /// stair under-floor is tile-sized and the straight junction is one wall high.
    fn check_manifest_against_models(p: &Pack) {
        let close = |a: f32, b: f32| (a - b).abs() < 1e-4;
        let bounds = |asset: &str| {
            crate::physics::model_bounds(p, &p.model_file(asset)).unwrap_or_else(|e| panic!("{e}"))
        };
        let (min, max) = bounds(&p.stairs.under_floor);
        assert!(
            close(max.x - min.x, p.grid.tile),
            "stairs.under_floor vs grid.tile: {min} {max}"
        );
        assert!(
            close(max.y, p.grid.floor_surface),
            "stairs.under_floor vs grid.floor_surface: {min} {max}"
        );
        let (_, max) = bounds(&p.walls.junctions.straight.asset);
        assert!(
            close(max.y, p.walls.height),
            "walls.junctions.straight vs walls.height: {max}"
        );
        let (min, max) = bounds(&p.stairs.asset);
        assert!(
            close(max.z - min.z, p.grid.tile),
            "stairs.asset depth vs grid.tile: {min} {max}"
        );
        assert!(
            (max.y - 2. * p.stairs.pick_half_height).abs() < 1e-3,
            "stairs.pick_half_height: {min} {max}"
        );
        if let Some(ramp) = &p.stairs.ramp {
            assert!(
                (ramp.half_width - max.x).abs() < 1e-3,
                "stairs.ramp.half_width: {min} {max}"
            );
        }
        for (kind, def) in p.props.iter().enumerate() {
            assert!(
                p.prop_bounds(kind).is_some(),
                "props[{kind}] \"{}\" has no readable model",
                def.id
            );
        }
    }

    #[test]
    fn kaykit_manifest_matches_models() {
        let p = get();
        assert_eq!(p.stairs.under_floor, "floor_tile_large");
        assert_eq!(p.walls.junctions.straight.asset, "wall");
        check_manifest_against_models(p);
    }

    /// Sanity check for pack authors:
    /// `DUNGEON_PACK=path/to/pack.ron cargo test external_pack_check`.
    #[test]
    fn external_pack_check() {
        let Some(path) = std::env::var_os("DUNGEON_PACK") else {
            return;
        };
        let pack = Pack::load(Path::new(&path)).unwrap_or_else(|e| panic!("{e}"));
        check_manifest_against_models(&pack);
    }

    #[test]
    fn door_spec_matches_previous_constants() {
        let p = get();
        assert_eq!(p.door_open_angle(), -std::f32::consts::FRAC_PI_2);
        assert!(p.is_door_leaf("wall_doorway_door"));
        assert!(!p.is_door_leaf("wall_doorway"));
    }

    #[test]
    fn door_swing_out_of_range_is_an_error() {
        let text = kaykit_text().replace("open_quarter_turns: -1", "open_quarter_turns: 4");
        let error = Pack::parse(&text, PathBuf::new()).unwrap_err();
        assert!(error.contains("doors.open_quarter_turns"), "{error}");
    }

    #[test]
    fn missing_prop_model_disables_only_that_prop() {
        let text = kaykit_text();
        let start = text.find("    props: [").unwrap();
        let end = start + text[start..].find("],").unwrap() + 2;
        let text = format!(
            "{}    props: [\n        (id: \"chest\", label: \"Chest\"),\n        (id: \"barrel_small\", label: \"Small barrel\"),\n        (id: \"ghost\", label: \"Ghost\", model: Some(\"does_not_exist\")),\n    ],{}",
            &text[..start],
            &text[end..]
        );
        let root = default_path().parent().unwrap().to_path_buf();
        let pack = Pack::parse(&text, root).unwrap();
        assert_eq!(pack.props.len(), 3);
        assert_eq!(pack.props[2].model(), "does_not_exist");
        assert_eq!(pack.props[1].model(), "barrel_small");
        assert!(pack.prop_bounds(0).is_some());
        assert!(pack.prop_bounds(1).is_some());
        assert_eq!(pack.prop_bounds(2), None);
        assert_eq!(pack.prop_bounds(3), None);
    }

    #[test]
    fn duplicate_prop_id_is_an_error() {
        let text = kaykit_text().replace(
            "(id: \"chair\", label: \"Chair\")",
            "(id: \"chest\", label: \"Chair\")",
        );
        let error = Pack::parse(&text, PathBuf::new()).unwrap_err();
        assert!(error.contains("props[5].id"), "{error}");
    }

    #[test]
    fn ids_equal_ignoring_case_and_punctuation_are_an_error() {
        let text = kaykit_text().replace(
            "(id: \"chair\", label: \"Chair\")",
            "(id: \"Chest\", label: \"Chair\")",
        );
        let error = Pack::parse(&text, PathBuf::new()).unwrap_err();
        assert!(
            error.contains("props[5].id \"Chest\" is not unique"),
            "{error}"
        );
    }

    #[test]
    fn resolves_model_paths() {
        let pack = get();
        assert_eq!(pack.scene_path("wall"), "wall.gltf#Scene0");
        assert!(pack.model_file("wall").is_file());
    }

    #[test]
    fn missing_grid_is_an_error() {
        let text =
            kaykit_text().replace("grid: (tile: 4.0, floor_step: 4, floor_surface: 0.05),", "");
        assert!(!text.contains("grid:"));
        let error = Pack::parse(&text, PathBuf::new()).unwrap_err();
        assert!(error.contains("grid"), "{error}");
    }

    #[test]
    fn unknown_field_is_an_error() {
        let text =
            kaykit_text().replace("floor_surface: 0.05)", "floor_surface: 0.05, height: 2.0)");
        assert!(text.contains("height"));
        let error = Pack::parse(&text, PathBuf::new()).unwrap_err();
        assert!(error.contains("height"), "{error}");
    }

    #[test]
    fn non_positive_tile_is_an_error() {
        let text = kaykit_text().replace("tile: 4.0", "tile: 0.0");
        let error = Pack::parse(&text, PathBuf::new()).unwrap_err();
        assert!(error.contains("grid.tile"), "{error}");
    }

    #[test]
    fn straight_junction_with_adjacent_bits_is_an_error() {
        let text = kaykit_text().replace(
            "asset: \"wall\", base_mask: 0b0101",
            "asset: \"wall\", base_mask: 0b0011",
        );
        assert!(text.contains("0b0011"));
        let error = Pack::parse(&text, PathBuf::new()).unwrap_err();
        assert!(
            error.contains("walls.junctions.straight.base_mask"),
            "{error}"
        );
    }

    #[test]
    fn tee_junction_with_two_bits_is_an_error() {
        let text = kaykit_text().replace("base_mask: 0b0111", "base_mask: 0b0110");
        let error = Pack::parse(&text, PathBuf::new()).unwrap_err();
        assert!(error.contains("walls.junctions.tee.base_mask"), "{error}");
    }

    #[test]
    fn corner_junction_with_opposite_bits_is_an_error() {
        let text = kaykit_text().replace(
            "asset: \"wall_corner\", base_mask: 0b0110",
            "asset: \"wall_corner\", base_mask: 0b1010",
        );
        assert!(text.contains("0b1010"));
        let error = Pack::parse(&text, PathBuf::new()).unwrap_err();
        assert!(
            error.contains("walls.junctions.corner.base_mask"),
            "{error}"
        );
    }

    #[test]
    fn duplicate_wall_style_id_is_an_error() {
        let text = kaykit_text().replace("id: \"Grate\"", "id: \"Door\"");
        let error = Pack::parse(&text, PathBuf::new()).unwrap_err();
        assert!(error.contains("walls.styles[10].id"), "{error}");
    }

    #[test]
    fn empty_wall_styles_is_an_error() {
        let start = kaykit_text().find("styles: [").unwrap();
        let text = kaykit_text();
        let end = start + text[start..].find("],").unwrap();
        let text = format!("{}styles: [{}", &text[..start], &text[end..]);
        let error = Pack::parse(&text, PathBuf::new()).unwrap_err();
        assert!(error.contains("walls.styles"), "{error}");
    }

    #[test]
    fn non_positive_floor_step_is_an_error() {
        let text = kaykit_text().replace("floor_step: 4", "floor_step: 0");
        let error = Pack::parse(&text, PathBuf::new()).unwrap_err();
        assert!(error.contains("grid.floor_step"), "{error}");
    }

    #[test]
    fn kaykit_floor_styles_match_editor_order() {
        let labels: Vec<_> = get()
            .floors
            .styles
            .iter()
            .map(|s| s.label.as_str())
            .collect();
        assert_eq!(
            labels,
            [
                "Stone",
                "Dirt",
                "Wood",
                "Dark wood",
                "Grate",
                "Open grate",
                "Spikes"
            ]
        );
        let unsafe_: Vec<_> = get()
            .floors
            .styles
            .iter()
            .filter(|s| !s.safe_spawn)
            .map(|s| s.label.as_str())
            .collect();
        assert_eq!(unsafe_, ["Open grate", "Spikes"]);
    }

    #[test]
    fn duplicate_floor_label_is_an_error() {
        let text = kaykit_text().replace("label: \"Dirt\"", "label: \"Stone\"");
        let error = Pack::parse(&text, PathBuf::new()).unwrap_err();
        assert!(error.contains("floors.styles[1].label"), "{error}");
    }

    #[test]
    fn single_cell_block_is_an_error() {
        let text = kaykit_text().replacen("cells: 2", "cells: 1", 1);
        let error = Pack::parse(&text, PathBuf::new()).unwrap_err();
        assert!(error.contains("floors.styles[4].recipe.cells"), "{error}");
    }

    #[test]
    fn zero_subdivide_is_an_error() {
        let text = kaykit_text().replacen("subdivide: 2", "subdivide: 0", 1);
        let error = Pack::parse(&text, PathBuf::new()).unwrap_err();
        assert!(
            error.contains("floors.styles[0].recipe.subdivide"),
            "{error}"
        );
    }

    #[test]
    fn small_modulo_below_small_count_is_an_error() {
        let text = kaykit_text().replace("small_modulo: Some(12)", "small_modulo: Some(3)");
        let error = Pack::parse(&text, PathBuf::new()).unwrap_err();
        assert!(
            error.contains("floors.styles[0].recipe.small_modulo"),
            "{error}"
        );
    }

    #[test]
    fn empty_small_without_fallback_is_an_error() {
        let text = kaykit_text().replace("small: [\"floor_wood_small\"]", "small: []");
        let error = Pack::parse(&text, PathBuf::new()).unwrap_err();
        assert!(error.contains("floors.styles[2].recipe.small"), "{error}");
    }

    #[test]
    fn empty_small_with_fallback_but_no_modulo_is_an_error() {
        let text = kaykit_text().replace(
            "small: [\"floor_wood_small\"]",
            "small: [], small_fallback: Some(\"floor_wood_small\")",
        );
        let error = Pack::parse(&text, PathBuf::new()).unwrap_err();
        assert!(error.contains("floors.styles[2].recipe.small"), "{error}");
        assert!(error.contains("small_modulo"), "{error}");
    }

    #[test]
    fn empty_small_with_fallback_and_modulo_is_accepted() {
        let text = kaykit_text().replace(
            "small: [\"floor_wood_small\"]",
            "small: [], small_modulo: Some(1), small_fallback: Some(\"floor_wood_small\")",
        );
        Pack::parse(&text, PathBuf::new()).unwrap();
    }

    fn tiny_path() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src/testdata/tiny_pack.ron")
    }

    fn tiny_text() -> String {
        std::fs::read_to_string(tiny_path()).unwrap()
    }

    #[test]
    fn tiny_pack_drives_generators() {
        use crate::{
            Role, Snapshot,
            rooms::{Cell, rectangle, wall_edges},
            walls::{WallOverrides, WallStyle},
        };
        use std::collections::BTreeSet;
        let tiny = Pack::load(&tiny_path()).unwrap();
        assert_eq!(tiny.name, "Tiny fixture pack");
        assert_eq!(tiny.grid.tile, 2.0);
        assert_eq!(tiny.grid.floor_step, 2);
        assert!(tiny.model_file("wall_half").is_file());

        let rooms: BTreeSet<Cell> = rectangle(Cell([0, 0, 0]), Cell([1, 0, 1]))
            .unwrap()
            .into_iter()
            .collect();
        let edge = *wall_edges(&rooms, &vec![], &BTreeSet::new())
            .iter()
            .next()
            .unwrap();
        let mut walls = WallOverrides::new();
        walls.insert(edge, WallStyle(1));
        let level = Snapshot {
            spawn: None,
            rooms: rooms.clone(),
            regions: vec![],
            walls,
            stairs: BTreeSet::new(),
            floors: crate::floors::Overrides::new(),
            props: vec![],
        };

        let plain = crate::rooms::placements_with(
            &tiny,
            &rooms,
            &WallOverrides::new(),
            &BTreeSet::new(),
            &vec![],
        );
        let junction_assets: BTreeSet<_> = plain.iter().map(|p| p.asset.as_str()).collect();
        assert_eq!(
            junction_assets,
            BTreeSet::from(["wall_corner_small", "wall_half"])
        );
        assert!(plain.iter().all(|p| p.role == Role::Junction));
        assert_eq!(
            plain
                .iter()
                .filter(|p| p.asset == "wall_corner_small")
                .count(),
            4
        );
        assert_eq!(plain.iter().filter(|p| p.asset == "wall_half").count(), 4);

        let all = crate::floors::placements_with(&tiny, &level);
        let floors: Vec<_> = all.iter().filter(|p| p.role == Role::Floor).collect();
        assert_eq!(floors.len(), rooms.len());
        assert!(
            floors.iter().all(|p| p.asset == "floor_tile_small"),
            "{floors:?}"
        );

        let sections: Vec<_> = all
            .iter()
            .filter_map(|p| match p.role {
                Role::WallSection { edge, style } => Some((p, edge, style)),
                _ => None,
            })
            .collect();
        assert_eq!(sections.len(), 1);
        let (section, section_edge, style) = sections[0];
        assert_eq!(section_edge, edge);
        assert_eq!(section.asset, "wall_gated");
        let def = &tiny.walls.styles[style.0 as usize];
        assert_eq!(def.id, "Gate");
        assert!(def.door);
        assert!(!tiny.walls.styles[0].door);
        assert!(tiny.is_door_leaf("wall_gated_gate"));
        assert!(!tiny.is_door_leaf("wall_gated_door"));
        assert_eq!(tiny.door_open_angle(), std::f32::consts::FRAC_PI_2);
        // The overridden edge drops its arms, so its two vertices become ends.
        let assets: BTreeSet<_> = all
            .iter()
            .filter(|p| p.role == Role::Junction)
            .map(|p| p.asset.as_str())
            .collect();
        assert!(assets.contains("wall_endcap"), "{assets:?}");
        assert!(
            assets.is_subset(&BTreeSet::from([
                "wall_endcap",
                "wall_half",
                "wall_corner_small",
                "wall_doorway_Tsplit",
                "wall_crossing",
            ])),
            "{assets:?}"
        );
    }

    #[test]
    fn pack_validation_errors() {
        let tiny = tiny_text();
        let parse = |text: &str| Pack::parse(text, PathBuf::new()).unwrap_err();

        let text = tiny.replace("(id: \"keg\"", "(id: \"box\"");
        assert_ne!(text, tiny);
        let error = parse(&text);
        assert!(error.contains("props[1].id"), "{error}");

        let text = tiny.replace("base_mask: 0b0101", "base_mask: 0b0001");
        assert_ne!(text, tiny);
        let error = parse(&text);
        assert!(
            error.contains("walls.junctions.straight.base_mask"),
            "{error}"
        );

        let text = tiny.replace(
            "Single(asset: \"floor_tile_small\", rotate: false)",
            "Mixed(large: \"floor_tile_large\", large_every: 3, subdivide: 2, rotate: false, \
             small: [\"floor_tile_small\", \"floor_tile_small_weeds_A\"], small_modulo: Some(1))",
        );
        assert_ne!(text, tiny);
        let error = parse(&text);
        assert!(
            error.contains("floors.styles[0].recipe.small_modulo"),
            "{error}"
        );

        // A manifest elsewhere, pointing at the real model directory by absolute path.
        let models = default_path().parent().unwrap().join("Assets/gltf");
        let text = tiny
            .replace(
                "\"../../../../dungeon_pack/Assets/gltf\"",
                &format!("{:?}", models.display().to_string()),
            )
            .replace("asset: \"wall_gated\"", "asset: \"no_such_wall\"");
        assert!(text.contains("no_such_wall"));
        let path =
            std::env::temp_dir().join(format!("tiny_pack_missing_{}.ron", std::process::id()));
        std::fs::write(&path, &text).unwrap();
        let error = Pack::load(&path).unwrap_err();
        std::fs::remove_file(&path).unwrap();
        assert!(error.contains("walls.styles[1].asset"), "{error}");
        assert!(error.contains("no_such_wall.gltf"), "{error}");
    }
}
