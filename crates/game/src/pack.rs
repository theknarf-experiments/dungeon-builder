//! Asset pack manifest: everything the editor knows about the models it places.
//!
//! The editor names no models or packs itself. `main` loads the manifest given
//! by `--pack` or `DUNGEON_PACK` once into a process-wide [`Pack`] that pure
//! functions read through [`get`].
use serde::Deserialize;
use std::{
    collections::BTreeMap,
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
    /// Ceiling styles room cells can be given; none by default.
    #[serde(default)]
    pub ceilings: Ceilings,
    /// Named models assembled from model files, each part moved and turned.
    /// Anywhere the manifest names a model it may name a kit entry instead.
    #[serde(default)]
    pub kit: BTreeMap<String, Vec<KitPart>>,
    /// Free-positioned props in gallery order. The index is the protocol kind,
    /// so entries are only ever appended.
    #[serde(default)]
    pub props: Vec<PropDef>,
    /// Scene lighting and camera response; every field has a default.
    #[serde(default)]
    pub lighting: Lighting,
    /// Other looks a level can choose instead of `lighting`, by name. Each is a
    /// complete lighting section with the same defaults.
    #[serde(default)]
    pub lighting_presets: BTreeMap<String, Lighting>,
    /// Changes to the models' materials, by glTF material name.
    #[serde(default)]
    pub materials: BTreeMap<String, MaterialDef>,
}

/// Changes to every glTF material of one name, for looks the model files do
/// not carry (glass, or glow from a texture the files do not reference).
/// Every field is optional and leaves the material's own value when absent.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct MaterialDef {
    /// Linear RGBA multiplier for the base colour, each 0..=1.
    pub base_color: Option<[f32; 4]>,
    /// Image replacing the base colour texture, named like `emissive_texture`
    /// (to swap a colour variant of the same atlas).
    pub base_color_texture: Option<String>,
    /// Tangent-space normal map (OpenGL convention, as glTF uses), named like
    /// `emissive_texture`; gives a flat surface relief such as padding.
    pub normal_map_texture: Option<String>,
    /// Packed occlusion (R), roughness (G) and metallic (B) map, as glTF uses.
    pub orm_texture: Option<String>,
    /// How the base colour's alpha is used.
    pub alpha: Option<AlphaDef>,
    pub metallic: Option<f32>,
    pub roughness: Option<f32>,
    /// Specular strength of non-metals, 0..=1 (Bevy's default is 0.5); 0
    /// stops even grazing reflections, for a truly matte black.
    pub reflectance: Option<f32>,
    /// Shown at its base colour, ignoring all lighting.
    pub unlit: Option<bool>,
    /// Hides every mesh using the material, to drop a part of a model (a
    /// window's glass and frame, leaving the padded wall behind it).
    pub hidden: Option<bool>,
    /// Repeats the material's textures this many times along U and V, so a
    /// tiling texture shows smaller (finer padding on a larger surface).
    pub uv_scale: Option<[f32; 2]>,
    /// Linear RGB emitted light; may exceed 1 to glow brighter.
    pub emissive: Option<[f32; 3]>,
    /// Image multiplied with `emissive`, named by file name (found beside the
    /// models or in `models.textures`).
    pub emissive_texture: Option<String>,
}

impl MaterialDef {
    /// The images the change names, with the field naming each.
    pub fn textures(&self) -> impl Iterator<Item = (&'static str, &str)> {
        [
            ("base_color_texture", self.base_color_texture.as_deref()),
            ("normal_map_texture", self.normal_map_texture.as_deref()),
            ("orm_texture", self.orm_texture.as_deref()),
            ("emissive_texture", self.emissive_texture.as_deref()),
        ]
        .into_iter()
        .filter_map(|(field, texture)| Some((field, texture?)))
    }
}

/// Alpha modes for [`MaterialDef::alpha`].
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
pub enum AlphaDef {
    Opaque,
    /// Transparent, blended by alpha.
    Blend,
    /// Opaque where alpha is at least the cutoff, else invisible.
    Mask(f32),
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
    /// Present for props that hang from the ceiling: the model's top sits this
    /// far below the floor of the storey above (0 for flush).
    #[serde(default)]
    pub hang: Option<f32>,
    /// A point light the prop emits, for torches and candles.
    #[serde(default)]
    pub light: Option<PropLight>,
    /// Fixed rotations applied to named nodes of the model once it loads, so one
    /// mesh can serve as both a closed and an open chest.
    #[serde(default)]
    pub poses: Vec<NodePose>,
}

/// A rotation applied to every model node whose name ends with `suffix`.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodePose {
    pub suffix: String,
    pub axis: PoseAxis,
    /// Degrees about the node's own axis, added to its authored rotation.
    pub degrees: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
pub enum PoseAxis {
    X,
    Y,
    Z,
}

impl NodePose {
    pub fn rotation(&self) -> bevy::math::Quat {
        let radians = self.degrees.to_radians();
        match self.axis {
            PoseAxis::X => bevy::math::Quat::from_rotation_x(radians),
            PoseAxis::Y => bevy::math::Quat::from_rotation_y(radians),
            PoseAxis::Z => bevy::math::Quat::from_rotation_z(radians),
        }
    }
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
    /// The light casts shadows (costly; best kept to a few key lights).
    #[serde(default)]
    pub shadows: bool,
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

/// One model file in a [`PackManifest::kit`] entry.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct KitPart {
    /// Model file, by name (see [`Models`]); never another kit entry.
    pub model: String,
    /// Where the part's origin sits in the entry, applied last.
    #[serde(default)]
    pub offset: [f32; 3],
    /// Quarter turns about Y (each maps +X to -Z), applied after `rotation`.
    #[serde(default)]
    pub turns: u8,
    /// Free rotation in degrees about X, then Y, then Z, applied after
    /// `scale`, to lay a model on its side or tilt it.
    #[serde(default)]
    pub rotation: [f32; 3],
    /// The point (in the model's own space) that `rotation` turns about, such
    /// as the bottom edge of a wall tilted into a sloping ceiling.
    #[serde(default)]
    pub pivot: [f32; 3],
    /// Scale along the model's own X, Y and Z, applied first, to stretch a
    /// model to the grid (a stair to the storey height).
    #[serde(default = "unit_scale")]
    pub scale: [f32; 3],
    /// Material changes for this part only (by glTF material name), on top of
    /// the pack-wide `materials`, so one model can look different here.
    #[serde(default)]
    pub materials: BTreeMap<String, MaterialDef>,
    /// Repeats the part around a vertical axis, applied after everything
    /// else, to follow a curve with straight pieces.
    #[serde(default)]
    pub around: Option<Around>,
}

/// `count` copies of a kit part turned about the vertical axis through
/// `center` (x, z): copy `i` is turned by `from + (i + 0.5) * (to - from) /
/// count` degrees, positive mapping +X to -Z like `turns`. Author the part as
/// the piece at 0 degrees.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Around {
    pub center: [f32; 2],
    pub from: f32,
    pub to: f32,
    pub count: u32,
}

impl Around {
    /// The transforms turning the part into each copy.
    pub fn turns(&self) -> impl Iterator<Item = bevy::math::Mat4> {
        use bevy::math::{Mat4, Vec3};
        let center = Vec3::new(self.center[0], 0., self.center[1]);
        let step = (self.to - self.from) / self.count as f32;
        let from = self.from;
        (0..self.count).map(move |i| {
            let angle = (from + (i as f32 + 0.5) * step).to_radians();
            Mat4::from_translation(center)
                * Mat4::from_rotation_y(angle)
                * Mat4::from_translation(-center)
        })
    }
}

fn unit_scale() -> [f32; 3] {
    [1.; 3]
}

impl KitPart {
    /// The part's transform within its kit entry.
    pub fn transform(&self) -> bevy::math::Mat4 {
        use bevy::math::{EulerRot, Mat4, Quat, Vec3};
        let [x, y, z] = self.rotation.map(f32::to_radians);
        let pivot = Vec3::from_array(self.pivot);
        let tilt = Mat4::from_translation(pivot)
            * Mat4::from_quat(Quat::from_euler(EulerRot::ZYX, z, y, x))
            * Mat4::from_translation(-pivot);
        Mat4::from_rotation_translation(
            Quat::from_rotation_y(self.turns as f32 * std::f32::consts::FRAC_PI_2),
            Vec3::from_array(self.offset),
        ) * tilt
            * Mat4::from_scale(Vec3::from_array(self.scale))
    }
}

/// Axis-aligned model bounds, as (min, max).
pub type Bounds = (bevy::math::Vec3, bevy::math::Vec3);

/// Where the model files live. A model is named by its file stem when that is
/// unique anywhere below `dir`, or else by its path below `dir` without the
/// extension (`Walls/Wall_Straight`).
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Models {
    /// Directory holding the model files (searched recursively), relative to
    /// the manifest.
    pub dir: PathBuf,
    #[serde(default = "default_extension")]
    pub extension: String,
    /// Index of the glTF scene to spawn and collide with.
    #[serde(default)]
    pub scene: usize,
    /// Directories, relative to the manifest, searched by file name for any
    /// file a model references that is missing beside it (such as textures
    /// shipped in a separate folder).
    #[serde(default)]
    pub textures: Vec<PathBuf>,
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
    /// Plain walls as edge-centred sections joined by vertex models. Give
    /// either this or `sides`.
    #[serde(default, deserialize_with = "plain_some")]
    pub junctions: Option<Junctions>,
    /// Plain walls as models along the sides of the room cells.
    #[serde(default, deserialize_with = "plain_some")]
    pub sides: Option<Sides>,
    /// Section models an edge can be converted to, in editor order. The first
    /// entry is the plain wall, which means "no override".
    pub styles: Vec<WallStyleDef>,
}

impl Walls {
    /// Whether wall models stand along cell sides (`sides`) rather than
    /// centred on the edges (`junctions`).
    pub fn cell_sides(&self) -> bool {
        self.sides.is_some()
    }
}

/// Plain wall models for walls laid along cell sides. Each wall edge belongs to
/// the room cell beside it (the one with the larger coordinate when both are
/// room cells), and its models stand on that cell: their origin is the cell
/// centre at floor level. Unrotated, `straight` (and every wall style) runs
/// along the cell's north (-Z) side and faces +Z into the cell; the corners
/// run along its north and west sides.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Sides {
    /// One plain wall side.
    pub straight: String,
    /// Two plain wall sides meeting at a cell corner inside the room. Without
    /// it the corner gets two straights.
    #[serde(default, deserialize_with = "plain_some")]
    pub inner_corner: Option<String>,
    /// A room corner that juts out: plain walls on two sides of a cell outside
    /// the room, owned by two different room cells. The model stands on the
    /// outside cell and faces away from it. Without it the corner gets two
    /// straights.
    #[serde(default, deserialize_with = "plain_some")]
    pub outer_corner: Option<String>,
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
    /// With `walls.sides`: the corner model where two sides of a cell with
    /// this style meet (see [`Sides::inner_corner`]).
    #[serde(default, deserialize_with = "plain_some")]
    pub inner_corner: Option<String>,
    /// With `walls.sides`: the outer corner model for two sides of this style
    /// (see [`Sides::outer_corner`]).
    #[serde(default, deserialize_with = "plain_some")]
    pub outer_corner: Option<String>,
}

impl WallStyleDef {
    /// The style's corner models, with the field naming each.
    pub fn corners(&self) -> impl Iterator<Item = (&'static str, &str)> {
        [
            ("inner_corner", self.inner_corner.as_deref()),
            ("outer_corner", self.outer_corner.as_deref()),
        ]
        .into_iter()
        .filter_map(|(field, asset)| Some((field, asset?)))
    }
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

/// Stair models. Every stair rises one `grid.floor_step`; `styles` lists the
/// models a stair can use, in editor order. The older one-stair form (`asset`,
/// `ascent_offset`, `pick_half_height` and `ramp` directly in this section) is
/// still accepted and becomes a single style with the id "Stairs".
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Stairs {
    /// Floor model laid under each cell a stair covers.
    pub under_floor: String,
    /// Stair styles in editor order. The index is the protocol style, so
    /// entries are only ever appended. Style 0 is the default.
    #[serde(default)]
    pub styles: Vec<StairStyleEntry>,
    /// Legacy one-stair form: the stair model, used only when `styles` is empty.
    #[serde(default, deserialize_with = "plain_some")]
    pub asset: Option<String>,
    /// Legacy one-stair form: see [`StairStyleEntry::ascent_offset`].
    #[serde(default, deserialize_with = "plain_some")]
    pub ascent_offset: Option<f32>,
    /// Legacy one-stair form: see [`StairStyleEntry::pick_half_height`].
    #[serde(default, deserialize_with = "plain_some")]
    pub pick_half_height: Option<f32>,
    /// Legacy one-stair form: see [`StairStyleEntry::ramp`].
    #[serde(default)]
    pub ramp: Option<Ramp>,
}

/// Reads a field written as a plain value (as the legacy one-stair form wrote
/// it) into `Some`; an absent field stays `None` through `serde(default)`.
fn plain_some<'de, D, T>(deserializer: D) -> Result<Option<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    T::deserialize(deserializer).map(Some)
}

/// One stair style as written in the manifest. Unrotated, the model's high end
/// is at local Z=0 and its low end at Z=`run`; it is centred on local X.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StairStyleEntry {
    /// Stable protocol name.
    pub id: String,
    pub label: String,
    /// Stair model.
    pub asset: String,
    /// Cells the stair covers along its ascent (default 1).
    #[serde(default)]
    pub length: Option<u32>,
    /// Model width across the ascent, in world units (default `grid.tile`).
    #[serde(default)]
    pub width: Option<f32>,
    /// Model length along local Z, in world units (default `length * grid.tile`).
    #[serde(default)]
    pub run: Option<f32>,
    /// Distance from the base cell centre to the model origin, toward the
    /// ascent (default half a tile: the high end on the base cell's high edge).
    #[serde(default)]
    pub ascent_offset: Option<f32>,
    /// Half height of the box used to pick the stair with the mouse.
    pub pick_half_height: f32,
    /// The model overhangs its cells across the ascent, so the cells beside it
    /// must be floor of the same room and stay clear of props and walls.
    #[serde(default)]
    pub clear_sides: bool,
    /// Simplified collision ramp; without it the stair collides with its mesh.
    #[serde(default)]
    pub ramp: Option<Ramp>,
}

/// A validated stair style, with every default filled in.
#[derive(Clone, Debug, PartialEq)]
pub struct StairStyleDef {
    pub id: String,
    pub label: String,
    pub asset: String,
    /// Cells covered along the ascent, starting at the base cell.
    pub length: u32,
    /// Model width across the ascent.
    pub width: f32,
    /// Model length along local Z.
    pub run: f32,
    /// Distance from the base cell centre to the model origin, toward the ascent.
    pub ascent_offset: f32,
    pub pick_half_height: f32,
    pub clear_sides: bool,
    pub ramp: Option<Ramp>,
}

/// Collision ramp in the stair model's local space. It rises `grid.floor_step`
/// from Z=run to Z=0.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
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
    /// When set, the rails are flat-topped side walls of this local height
    /// instead of following the slope (for walled stairs).
    #[serde(default)]
    pub rail_height: Option<f32>,
    /// Local y of the ramp's underside.
    pub bottom: f32,
}

/// Doors in door wall styles.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Doors {
    /// Model nodes whose name ends with this are the door leaves.
    pub leaf_suffix: String,
    /// Open leaf rotation about Y, in quarter turns (negative is clockwise).
    #[serde(default)]
    pub open_quarter_turns: i8,
    /// Open leaf translation in the leaf's own space, for sliding doors;
    /// applied after the rotation.
    #[serde(default)]
    pub slide: [f32; 3],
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

/// Ceilings: a model laid one storey above a room cell, under no floor of the
/// storey above.
#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Ceilings {
    /// Styles in editor order; the index is the protocol style, so entries are
    /// only ever appended.
    #[serde(default)]
    pub styles: Vec<CeilingStyleDef>,
}

/// One ceiling style. `label` is its stable protocol name.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CeilingStyleDef {
    pub label: String,
    /// Model whose origin is placed at the cell centre one `floor_step` up,
    /// such as a floor tile seen from below.
    pub asset: String,
}

/// One floor style. `label` is its stable protocol name.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FloorStyleDef {
    pub label: String,
    /// Players may spawn on this floor.
    pub safe_spawn: bool,
    pub recipe: FloorRecipe,
    /// The quarter-cell piece that cuts (or edges) a cell's corner diagonally.
    /// Without it the style cannot have corners.
    #[serde(default)]
    pub corner: Option<FloorCorner>,
}

impl FloorStyleDef {
    /// Every model the style can place, with the field naming it relative to
    /// the style (`recipe.small`, `corner.asset`, ...).
    pub fn assets(&self) -> Vec<(String, &str)> {
        let recipe = self
            .recipe
            .assets()
            .into_iter()
            .map(|(field, asset)| (format!("recipe.{field}"), asset));
        let corner = self.corner.iter().flat_map(|c| {
            std::iter::once(("corner.asset".to_string(), c.asset.as_str())).chain(
                c.quarters
                    .iter()
                    .map(|q| ("corner.quarters".to_string(), q.as_str())),
            )
        });
        recipe.chain(corner).collect()
    }
}

/// A diagonal corner for a floor style. A cornered cell is laid as four
/// quarter-cell (`tile / 2` square) pieces; the corner quarter uses `asset`,
/// turned so that its `cuts` corner lies at the cell's chosen corner.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FloorCorner {
    /// Quarter-cell model for the corner quarter.
    pub asset: String,
    /// The corner of the unrotated model that is cut away (`open`) or that
    /// shows the other material (not `open`).
    pub cuts: crate::rooms::Corner,
    /// True: the cut triangle has no floor, and the two wall edges meeting at
    /// the corner stay open. False: the piece fills its quarter (a material
    /// transition) and walls and collision are unchanged.
    #[serde(default = "yes")]
    pub open: bool,
    /// Quarter-cell model for the other three quarters. Required unless the
    /// recipe is `Mixed` with `subdivide: 2`, whose small pieces are used.
    #[serde(default)]
    pub quarters: Option<String>,
}

fn yes() -> bool {
    true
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
    /// Nothing at all: the cell is open air that belongs to the room, so its
    /// boundary still gets walls (a tall room with a balcony) but it has no
    /// floor and no collision. Such a style must be unsafe to spawn on.
    Open,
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
            FloorRecipe::Open => vec![],
        }
    }
}

/// Scene lighting and camera response. Every field has a default, so a pack can
/// leave the section out or spell out only what it changes.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Lighting {
    /// Clear colour behind the level, sRGB, each 0..=1.
    pub background: [f32; 3],
    /// Light that reaches every surface equally, filling in shadows.
    pub ambient: AmbientDef,
    /// The main directional light; casts shadows when `shadows` is set.
    pub sun: SunDef,
    /// An optional second directional light that never casts shadows.
    pub fill: Option<SunDef>,
    /// How HDR scene colour is mapped to the screen.
    pub tonemapping: Tonemap,
    /// Camera exposure as EV100; higher is darker (Blender's default is 9.7).
    pub exposure_ev100: f32,
    /// Optional glow around very bright pixels such as torch flames.
    pub bloom: Option<GlowDef>,
    /// Optional surroundings that every surface reflects and is lit by.
    /// Metallic materials look black without it.
    pub environment: Option<EnvironmentDef>,
    /// How the camera smooths jagged edges.
    pub anti_aliasing: AntiAliasing,
}

/// Anti-aliasing for the editor camera.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub enum AntiAliasing {
    /// 4x multisampling: smooth polygon edges.
    #[default]
    Msaa,
    /// Multisampling plus SMAA after tonemapping, which also smooths edges
    /// against very bright highlights.
    Smaa,
    /// Temporal anti-aliasing: blends jittered frames, which also calms
    /// sparkling highlights on detailed materials. Moving things can trail.
    Taa,
}

/// The editor's plain look, used for whatever a pack leaves out: a dark blue
/// backdrop, white ambient light and a single white shadow-casting sun, Bevy's
/// default tonemapping and Blender's default exposure, and no bloom. Pack-specific
/// tuning belongs in the manifest's `lighting` section.
impl Default for Lighting {
    fn default() -> Self {
        Lighting {
            background: [0.035, 0.045, 0.065],
            ambient: AmbientDef::default(),
            sun: SunDef::default(),
            fill: None,
            tonemapping: Tonemap::TonyMcMapface,
            exposure_ev100: 9.7,
            bloom: None,
            environment: None,
            anti_aliasing: AntiAliasing::Msaa,
        }
    }
}

/// An environment map fading from `sky` above through `horizon` to `ground`
/// below. Colours are linear RGB, each 0..=1; `intensity` is in cd/m².
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct EnvironmentDef {
    pub sky: [f32; 3],
    pub horizon: [f32; 3],
    pub ground: [f32; 3],
    pub intensity: f32,
}

impl Default for EnvironmentDef {
    fn default() -> Self {
        EnvironmentDef {
            sky: [1.0, 1.0, 1.0],
            horizon: [0.6, 0.6, 0.6],
            ground: [0.2, 0.2, 0.2],
            intensity: 500.,
        }
    }
}

/// Ambient light.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct AmbientDef {
    /// Linear RGB colour, each 0..=1.
    pub color: [f32; 3],
    /// Brightness in cd/m².
    pub brightness: f32,
}

impl Default for AmbientDef {
    fn default() -> Self {
        AmbientDef {
            color: [1.0, 1.0, 1.0],
            brightness: 400.,
        }
    }
}

/// A directional light.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct SunDef {
    /// Linear RGB colour, each 0..=1.
    pub color: [f32; 3],
    /// Illuminance in lux.
    pub illuminance: f32,
    /// Direction from the scene toward the light (need not be normalised).
    pub direction: [f32; 3],
    /// Whether the light casts shadows. Ignored for `fill`.
    pub shadows: bool,
}

impl Default for SunDef {
    fn default() -> Self {
        SunDef {
            color: [1.0, 1.0, 1.0],
            illuminance: 8000.,
            direction: [10., 20., 8.],
            shadows: true,
        }
    }
}

/// Bloom around bright pixels. Missing fields take a mild glow that only bright
/// light sources such as flames reach.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct GlowDef {
    /// Strength of the glow.
    pub intensity: f32,
    /// Pixels darker than this (in HDR scene units after exposure) do not glow.
    pub threshold: f32,
    /// How gradually the threshold cuts in, 0..=1.
    pub threshold_softness: f32,
}

impl Default for GlowDef {
    fn default() -> Self {
        GlowDef {
            intensity: 0.2,
            threshold: 1.8,
            threshold_softness: 0.3,
        }
    }
}

/// Bevy's tonemapping operators.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
pub enum Tonemap {
    None,
    Linear,
    Reinhard,
    ReinhardLuminance,
    AcesFitted,
    AgX,
    SomewhatBoringDisplayTransform,
    TonyMcMapface,
    BlenderFilmic,
    KhronosPbrNeutral,
}

#[derive(Debug)]
pub struct Pack {
    manifest: PackManifest,
    /// Directory containing the manifest; manifest paths are relative to it.
    root: PathBuf,
    /// Per-prop model bounds, read on first use. A missing or broken model
    /// disables only its own prop.
    prop_bounds: OnceLock<Vec<Result<Bounds, String>>>,
    /// Stair styles resolved from `stairs`, in editor order.
    stair_styles: Vec<StairStyleDef>,
    /// Model files below the models directory, read on first use.
    files: OnceLock<ModelIndex>,
}

/// The model files below [`Pack::models_dir`], by the names they can be given.
#[derive(Debug, Default)]
struct ModelIndex {
    /// Path below the models directory, by stem or by extensionless path.
    paths: BTreeMap<String, PathBuf>,
    /// Stems shared by several files, which must be named by path.
    ambiguous: BTreeMap<String, Vec<PathBuf>>,
}

impl ModelIndex {
    fn build(dir: &Path, extension: &str) -> ModelIndex {
        let mut files = vec![];
        let mut pending = vec![PathBuf::new()];
        while let Some(relative) = pending.pop() {
            let Ok(entries) = std::fs::read_dir(dir.join(&relative)) else {
                continue;
            };
            for entry in entries.flatten() {
                let path = relative.join(entry.file_name());
                if entry.file_type().is_ok_and(|t| t.is_dir()) {
                    pending.push(path);
                } else if path.extension().is_some_and(|e| e == extension) {
                    files.push(path);
                }
            }
        }
        files.sort();
        let mut index = ModelIndex::default();
        let mut stems: BTreeMap<String, Vec<PathBuf>> = BTreeMap::new();
        for file in files {
            let name = file.with_extension("");
            let key = name
                .components()
                .map(|c| c.as_os_str().to_string_lossy())
                .collect::<Vec<_>>()
                .join("/");
            if let Some(stem) = name.file_name() {
                stems
                    .entry(stem.to_string_lossy().into_owned())
                    .or_default()
                    .push(file.clone());
            }
            index.paths.insert(key, file);
        }
        for (stem, files) in stems {
            if files.len() == 1 {
                index.paths.entry(stem).or_insert_with(|| files[0].clone());
            } else if !index.paths.contains_key(&stem) {
                index.ambiguous.insert(stem, files);
            }
        }
        index
    }
}

/// One model file of a placed asset, with its transform within the asset.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AssetPart<'a> {
    pub model: &'a str,
    pub transform: bevy::math::Mat4,
    /// The part's own material changes, if it has any.
    pub materials: Option<&'a BTreeMap<String, MaterialDef>>,
    /// Index of the kit part this came from (copies made by `around` share it).
    pub source: usize,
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
        match (&manifest.walls.junctions, &manifest.walls.sides) {
            (Some(junctions), None) => validate_junctions(junctions)?,
            (None, Some(sides)) => validate_sides(sides)?,
            _ => return Err("walls: give exactly one of junctions or sides".into()),
        }
        if !manifest.doors.slide.iter().all(|v| v.is_finite()) {
            return Err("doors.slide must be finite".into());
        }
        validate_kit(&manifest.kit)?;
        validate_wall_styles(&manifest.walls)?;
        validate_floor_styles(&manifest.floors.styles)?;
        validate_ids(
            "ceilings.styles",
            "label",
            manifest.ceilings.styles.iter().map(|s| s.label.as_str()),
        )?;
        if let Some(i) = manifest
            .ceilings
            .styles
            .iter()
            .position(|s| s.asset.is_empty())
        {
            return Err(format!("ceilings.styles[{i}].asset must not be empty"));
        }
        validate_props(&manifest.props)?;
        validate_lighting(&manifest.lighting)?;
        validate_ids(
            "lighting_presets",
            "name",
            manifest.lighting_presets.keys().map(String::as_str),
        )?;
        for (name, lighting) in &manifest.lighting_presets {
            if normalize(name) == "default" {
                return Err(
                    "lighting_presets cannot use the name \"default\"; it means `lighting`".into(),
                );
            }
            validate_lighting(lighting).map_err(|e| format!("lighting_presets.\"{name}\": {e}"))?;
        }
        validate_materials("materials", &manifest.materials)?;
        let stair_styles = resolve_stair_styles(&manifest.stairs, &manifest.grid, &manifest.walls)?;
        Ok(Pack {
            manifest,
            root,
            prop_bounds: OnceLock::new(),
            stair_styles,
            files: OnceLock::new(),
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
        let junctions = pack.walls.junctions.iter().flat_map(|j| {
            j.entries()
                .map(|(name, def)| (format!("walls.junctions.{name}.asset"), &def.asset))
        });
        let sides = pack.walls.sides.iter().flat_map(|s| {
            [
                ("straight", Some(&s.straight)),
                ("inner_corner", s.inner_corner.as_ref()),
                ("outer_corner", s.outer_corner.as_ref()),
            ]
            .into_iter()
            .filter_map(|(name, asset)| Some((format!("walls.sides.{name}"), asset?)))
        });
        let styles = pack
            .walls
            .styles
            .iter()
            .enumerate()
            .filter(|(_, s)| !s.open)
            .flat_map(|(i, s)| {
                std::iter::once((format!("walls.styles[{i}].asset"), s.asset.as_str())).chain(
                    s.corners()
                        .map(move |(field, asset)| (format!("walls.styles[{i}].{field}"), asset)),
                )
            });
        let floors = pack.floors.styles.iter().enumerate().flat_map(|(i, s)| {
            s.assets()
                .into_iter()
                .map(move |(field, asset)| (format!("floors.styles[{i}].{field}"), asset))
        });
        let legacy = pack.stairs.styles.is_empty();
        let stairs = pack.stair_styles.iter().enumerate().map(|(i, s)| {
            let field = if legacy {
                "stairs.asset".to_string()
            } else {
                format!("stairs.styles[{i}].asset")
            };
            (field, s.asset.as_str())
        });
        for (field, asset) in [(
            "stairs.under_floor".to_string(),
            pack.stairs.under_floor.as_str(),
        )]
        .into_iter()
        .chain(stairs)
        .chain(junctions.map(|(f, a)| (f, a.as_str())))
        .chain(sides.map(|(f, a)| (f, a.as_str())))
        .chain(styles)
        .chain(floors)
        .chain(
            pack.ceilings
                .styles
                .iter()
                .enumerate()
                .map(|(i, s)| (format!("ceilings.styles[{i}].asset"), s.asset.as_str())),
        ) {
            pack.check_asset(asset)
                .map_err(|e| format!("{}: {field} {e}", path.display()))?;
        }
        for (name, parts) in &pack.kit {
            for (i, part) in parts.iter().enumerate() {
                pack.check_model(&part.model)
                    .map_err(|e| format!("{}: kit.\"{name}\"[{i}].model {e}", path.display()))?;
            }
        }
        let part_materials = pack.kit.iter().flat_map(|(entry, parts)| {
            parts.iter().enumerate().flat_map(move |(i, part)| {
                part.materials
                    .iter()
                    .map(move |(name, def)| (format!("kit.\"{entry}\"[{i}].materials"), name, def))
            })
        });
        for (list, name, def) in pack
            .materials
            .iter()
            .map(|(name, def)| ("materials".to_string(), name, def))
            .chain(part_materials)
        {
            for (field, texture) in def.textures() {
                if !std::iter::once(pack.models_dir())
                    .chain(pack.texture_dirs())
                    .any(|dir| dir.join(texture).is_file())
                {
                    return Err(format!(
                        "{}: {list}.\"{name}\".{field} {texture} is not beside the models or in models.textures",
                        path.display()
                    ));
                }
            }
        }
        for dir in &pack.models.textures {
            if !pack.root.join(dir).is_dir() {
                return Err(format!(
                    "{}: models.textures {} is not a directory",
                    path.display(),
                    pack.root.join(dir).display()
                ));
            }
        }
        Ok(pack)
    }

    /// Checks that every model file `asset` places exists.
    fn check_asset(&self, asset: &str) -> Result<(), String> {
        self.parts(asset)
            .iter()
            .try_for_each(|part| self.check_model(part.model))
    }

    /// Checks that the model file named `model` exists and is named unambiguously.
    fn check_model(&self, model: &str) -> Result<(), String> {
        if let Some(files) = self.index().ambiguous.get(model) {
            let files: Vec<_> = files.iter().map(|f| f.display().to_string()).collect();
            return Err(format!(
                "model \"{model}\" matches several files ({}); name it by its path below models.dir",
                files.join(", ")
            ));
        }
        let file = self.model_file(model);
        if !file.is_file() {
            return Err(format!("model {} does not exist", file.display()));
        }
        Ok(())
    }

    fn index(&self) -> &ModelIndex {
        self.files
            .get_or_init(|| ModelIndex::build(&self.models_dir(), &self.models.extension))
    }

    /// The model files `asset` places: the parts of the kit entry of that
    /// name, or else the single model file named `asset`.
    pub fn parts<'a>(&'a self, asset: &'a str) -> Vec<AssetPart<'a>> {
        match self.kit.get(asset) {
            Some(parts) => parts
                .iter()
                .enumerate()
                .flat_map(|(source, p)| {
                    let base = p.transform();
                    let copies: Vec<_> = match &p.around {
                        Some(around) => around.turns().map(|turn| turn * base).collect(),
                        None => vec![base],
                    };
                    copies.into_iter().map(move |transform| AssetPart {
                        model: &p.model,
                        transform,
                        materials: (!p.materials.is_empty()).then_some(&p.materials),
                        source,
                    })
                })
                .collect(),
            None => vec![AssetPart {
                model: asset,
                transform: bevy::math::Mat4::IDENTITY,
                materials: None,
                source: 0,
            }],
        }
    }

    /// Bounds of everything `asset` places, in the asset's own space.
    pub fn asset_bounds(&self, asset: &str) -> Result<Bounds, String> {
        let mut min = bevy::math::Vec3::INFINITY;
        let mut max = bevy::math::Vec3::NEG_INFINITY;
        for part in self.parts(asset) {
            let (lo, hi) = crate::physics::model_bounds(self, &self.model_file(part.model))?;
            for x in [lo.x, hi.x] {
                for y in [lo.y, hi.y] {
                    for z in [lo.z, hi.z] {
                        let p = part
                            .transform
                            .transform_point3(bevy::math::Vec3::new(x, y, z));
                        min = min.min(p);
                        max = max.max(p);
                    }
                }
            }
        }
        Ok((min, max))
    }

    /// The lighting preset named `name` (compared ignoring case and
    /// punctuation), or the pack's `lighting` for `None` or "default".
    pub fn lighting_named(&self, name: Option<&str>) -> Option<&Lighting> {
        let Some(name) = name.filter(|n| normalize(n) != "default") else {
            return Some(&self.lighting);
        };
        let wanted = normalize(name);
        self.lighting_presets
            .iter()
            .find(|(n, _)| normalize(n) == wanted)
            .map(|(_, l)| l)
    }

    /// The preset's name as the manifest spells it, or `None` for the default.
    pub fn lighting_name(&self, name: &str) -> Option<&str> {
        let wanted = normalize(name);
        self.lighting_presets
            .keys()
            .find(|n| normalize(n) == wanted)
            .map(String::as_str)
    }

    /// Whether any material changes exist, pack-wide or on a kit part.
    pub fn changes_materials(&self) -> bool {
        !self.materials.is_empty()
            || self
                .kit
                .values()
                .flatten()
                .any(|part| !part.materials.is_empty())
    }

    /// Absolute directories searched for files missing beside a model.
    pub fn texture_dirs(&self) -> Vec<PathBuf> {
        self.models
            .textures
            .iter()
            .map(|dir| self.root.join(dir))
            .collect()
    }

    pub fn models_dir(&self) -> PathBuf {
        self.root.join(&self.models.dir)
    }

    /// Path below [`Pack::models_dir`] of the model file named `model`.
    fn model_path(&self, model: &str) -> PathBuf {
        self.index()
            .paths
            .get(model)
            .cloned()
            .unwrap_or_else(|| PathBuf::from(format!("{model}.{}", self.models.extension)))
    }

    /// Path on disk of the model file named `model` (not a kit entry).
    pub fn model_file(&self, model: &str) -> PathBuf {
        self.models_dir().join(self.model_path(model))
    }

    /// Stair styles in editor order; style 0 is the default.
    pub fn stair_styles(&self) -> &[StairStyleDef] {
        &self.stair_styles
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

    /// An open door leaf's transform relative to its closed one.
    pub fn door_open(&self) -> bevy::math::Mat4 {
        bevy::math::Mat4::from_rotation_translation(
            bevy::math::Quat::from_rotation_y(self.door_open_angle()),
            bevy::math::Vec3::from_array(self.doors.slide),
        )
    }

    /// Bevy asset path (relative to [`Pack::models_dir`]) of the scene in the
    /// model file named `model`.
    pub fn scene_path(&self, model: &str) -> String {
        let path = self.model_path(model);
        let path: Vec<_> = path
            .components()
            .map(|c| c.as_os_str().to_string_lossy())
            .collect();
        format!("{}#Scene{}", path.join("/"), self.models.scene)
    }

    /// Model bounds of prop `kind`, or `None` for an unknown kind or a model
    /// that cannot be read. Each unreadable model is reported once.
    pub fn prop_bounds(&self, kind: usize) -> Option<Bounds> {
        self.prop_bounds
            .get_or_init(|| {
                self.props
                    .iter()
                    .map(|def| {
                        let bounds = self.asset_bounds(def.model());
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
        if let Some(hang) = prop.hang {
            if prop.mount.is_some() {
                return Err(format!("props[{i}] cannot both hang and mount on a wall"));
            }
            if !(hang.is_finite() && hang >= 0.) {
                return Err(format!("props[{i}].hang must be at least 0, got {hang}"));
            }
        }
        if let Some(mount) = prop.mount
            && !(mount.height.is_finite() && mount.inset.is_finite())
        {
            return Err(format!(
                "props[{i}].mount must have finite height and inset"
            ));
        }
        for (j, pose) in prop.poses.iter().enumerate() {
            if pose.suffix.is_empty() {
                return Err(format!("props[{i}].poses[{j}].suffix must not be empty"));
            }
            if !pose.degrees.is_finite() {
                return Err(format!("props[{i}].poses[{j}].degrees must be finite"));
            }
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
fn validate_lighting(lighting: &Lighting) -> Result<(), String> {
    fn color(field: &str, c: [f32; 3]) -> Result<(), String> {
        if c.iter().all(|v| (0. ..=1.).contains(v)) {
            Ok(())
        } else {
            Err(format!("{field} components must be in 0..=1, got {c:?}"))
        }
    }
    fn non_negative(field: &str, v: f32) -> Result<(), String> {
        if v.is_finite() && v >= 0. {
            Ok(())
        } else {
            Err(format!("{field} must be finite and at least 0, got {v}"))
        }
    }
    fn direction(field: &str, d: [f32; 3]) -> Result<(), String> {
        let length = d.iter().map(|v| v * v).sum::<f32>().sqrt();
        if length.is_finite() && length > 1e-4 {
            Ok(())
        } else {
            Err(format!(
                "{field} must be a finite non-zero vector, got {d:?}"
            ))
        }
    }
    fn light(name: &str, def: &SunDef) -> Result<(), String> {
        color(&format!("lighting.{name}.color"), def.color)?;
        non_negative(&format!("lighting.{name}.illuminance"), def.illuminance)?;
        direction(&format!("lighting.{name}.direction"), def.direction)
    }
    color("lighting.background", lighting.background)?;
    color("lighting.ambient.color", lighting.ambient.color)?;
    non_negative("lighting.ambient.brightness", lighting.ambient.brightness)?;
    light("sun", &lighting.sun)?;
    if let Some(fill) = &lighting.fill {
        light("fill", fill)?;
    }
    if !lighting.exposure_ev100.is_finite() {
        return Err(format!(
            "lighting.exposure_ev100 must be finite, got {}",
            lighting.exposure_ev100
        ));
    }
    if let Some(environment) = &lighting.environment {
        color("lighting.environment.sky", environment.sky)?;
        color("lighting.environment.horizon", environment.horizon)?;
        color("lighting.environment.ground", environment.ground)?;
        non_negative("lighting.environment.intensity", environment.intensity)?;
    }
    if let Some(bloom) = &lighting.bloom {
        non_negative("lighting.bloom.intensity", bloom.intensity)?;
        non_negative("lighting.bloom.threshold", bloom.threshold)?;
        non_negative(
            "lighting.bloom.threshold_softness",
            bloom.threshold_softness,
        )?;
    }
    Ok(())
}

fn validate_wall_styles(walls: &Walls) -> Result<(), String> {
    let styles = &walls.styles;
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
        for (field, asset) in style.corners() {
            if i == 0 {
                return Err(format!(
                    "walls.styles[0] is the plain wall; give its {field} in walls.sides"
                ));
            }
            if !walls.cell_sides() {
                return Err(format!(
                    "walls.styles[{i}].{field} needs the walls.sides layout"
                ));
            }
            if style.open || style.door {
                return Err(format!(
                    "walls.styles[{i}] is open or a door and cannot have an {field}"
                ));
            }
            if asset.is_empty() {
                return Err(format!("walls.styles[{i}].{field} must not be empty"));
            }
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
        for (name, asset) in style.assets() {
            if asset.is_empty() {
                return Err(format!("{field}.{name} must not be empty"));
            }
        }
        if matches!(style.recipe, FloorRecipe::Open) {
            if style.safe_spawn {
                return Err(format!("{field} is open air and cannot be safe_spawn"));
            }
            if style.corner.is_some() {
                return Err(format!("{field} is open air and cannot have a corner"));
            }
        }
        match &style.recipe {
            FloorRecipe::Open => {}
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
        if let Some(corner) = &style.corner {
            let quarter_pieces = matches!(style.recipe, FloorRecipe::Mixed { subdivide: 2, .. });
            if corner.quarters.is_none() && !quarter_pieces {
                return Err(format!(
                    "{field}.corner.quarters is required unless the recipe is Mixed with subdivide: 2"
                ));
            }
        }
    }
    Ok(())
}

/// Resolves the manifest's stair section into validated styles, filling in
/// defaults. Errors name the offending field.
fn resolve_stair_styles(
    stairs: &Stairs,
    grid: &Grid,
    walls: &Walls,
) -> Result<Vec<StairStyleDef>, String> {
    let tile = grid.tile;
    if stairs.under_floor.is_empty() {
        return Err("stairs.under_floor must not be empty".into());
    }
    let legacy = stairs.asset.is_some()
        || stairs.ascent_offset.is_some()
        || stairs.pick_half_height.is_some()
        || stairs.ramp.is_some();
    let styles: Vec<(String, StairStyleDef)> = match (legacy, stairs.styles.is_empty()) {
        (true, false) => {
            return Err(
                "stairs: give either asset (one stair) or styles, not both; move ascent_offset, \
                 pick_half_height and ramp into each style"
                    .into(),
            );
        }
        (false, true) => return Err("stairs.styles must not be empty".into()),
        (true, true) => {
            let asset = stairs
                .asset
                .clone()
                .ok_or("stairs.asset is required for the one-stair form")?;
            let ascent_offset = stairs
                .ascent_offset
                .ok_or("stairs.ascent_offset is required with stairs.asset")?;
            let pick_half_height = stairs
                .pick_half_height
                .ok_or("stairs.pick_half_height is required with stairs.asset")?;
            vec![(
                "stairs".into(),
                StairStyleDef {
                    id: "Stairs".into(),
                    label: "Stairs".into(),
                    asset,
                    length: 1,
                    width: tile,
                    run: tile,
                    ascent_offset,
                    pick_half_height,
                    clear_sides: false,
                    ramp: stairs.ramp,
                },
            )]
        }
        (false, false) => stairs
            .styles
            .iter()
            .enumerate()
            .map(|(i, s)| {
                let length = s.length.unwrap_or(1);
                (
                    format!("stairs.styles[{i}]"),
                    StairStyleDef {
                        id: s.id.clone(),
                        label: s.label.clone(),
                        asset: s.asset.clone(),
                        length,
                        width: s.width.unwrap_or(tile),
                        run: s.run.unwrap_or(length as f32 * tile),
                        ascent_offset: s.ascent_offset.unwrap_or(tile / 2.),
                        pick_half_height: s.pick_half_height,
                        clear_sides: s.clear_sides,
                        ramp: s.ramp,
                    },
                )
            })
            .collect(),
    };
    if styles.len() > u16::MAX as usize {
        return Err(format!(
            "stairs.styles has {} entries, more than {}",
            styles.len(),
            u16::MAX
        ));
    }
    for (field, s) in &styles {
        if s.asset.is_empty() {
            return Err(format!("{field}.asset must not be empty"));
        }
        if !(1..=4).contains(&s.length) {
            return Err(format!(
                "{field}.length must be 1 to 4 cells, got {}",
                s.length
            ));
        }
        if !(s.width.is_finite() && s.width > 0.) {
            return Err(format!(
                "{field}.width must be greater than 0, got {}",
                s.width
            ));
        }
        if s.width > 3. * tile {
            return Err(format!(
                "{field}.width must be at most three tiles ({}), got {}",
                3. * tile,
                s.width
            ));
        }
        let cells = s.length as f32 * tile;
        if !(s.run.is_finite() && s.run > cells - tile && s.run <= cells) {
            return Err(format!(
                "{field}.run must be more than {} and at most {cells} (length {} cells), got {}",
                cells - tile,
                s.length,
                s.run
            ));
        }
        if !s.ascent_offset.is_finite() {
            return Err(format!("{field}.ascent_offset must be finite"));
        }
        if !(s.pick_half_height.is_finite() && s.pick_half_height > 0.) {
            return Err(format!(
                "{field}.pick_half_height must be greater than 0, got {}",
                s.pick_half_height
            ));
        }
        if let Some(r) = s.ramp {
            let finite = [
                r.half_width,
                r.tread_half_width,
                r.tread_lift,
                r.rail_lift,
                r.bottom,
            ]
            .iter()
            .chain(r.rail_height.iter())
            .all(|v| v.is_finite());
            if !finite {
                return Err(format!("{field}.ramp numbers must be finite"));
            }
            if !(r.tread_half_width > 0. && r.tread_half_width <= r.half_width) {
                return Err(format!(
                    "{field}.ramp.tread_half_width must be greater than 0 and at most half_width"
                ));
            }
            if r.rail_height.is_some_and(|h| h <= 0.) {
                return Err(format!("{field}.ramp.rail_height must be greater than 0"));
            }
        }
        let overhang = s.width / 2. - tile / 2.;
        if overhang > walls.pick_half_depth && !s.clear_sides {
            return Err(format!(
                "{field}.clear_sides must be true: the model overhangs its cells by {overhang}, \
                 more than walls.pick_half_depth {}",
                walls.pick_half_depth
            ));
        }
    }
    validate_ids(
        "stairs.styles",
        "id",
        styles.iter().map(|(_, s)| s.id.as_str()),
    )?;
    Ok(styles.into_iter().map(|(_, s)| s).collect())
}

/// Checks that material changes are in range; `list` names the map in errors.
fn validate_materials(list: &str, materials: &BTreeMap<String, MaterialDef>) -> Result<(), String> {
    for (name, def) in materials {
        let field = |f: &str| format!("{list}.\"{name}\".{f}");
        let unit = |v: &f32| (0. ..=1.).contains(v);
        if def.base_color.is_some_and(|c| !c.iter().all(unit)) {
            return Err(format!(
                "{} components must be in 0..=1",
                field("base_color")
            ));
        }
        for (f, v) in [
            ("metallic", def.metallic),
            ("roughness", def.roughness),
            ("reflectance", def.reflectance),
        ] {
            if v.is_some_and(|v| !unit(&v)) {
                return Err(format!("{} must be in 0..=1", field(f)));
            }
        }
        if let Some(AlphaDef::Mask(cutoff)) = def.alpha
            && !unit(&cutoff)
        {
            return Err(format!("{} cutoff must be in 0..=1", field("alpha")));
        }
        if def
            .uv_scale
            .is_some_and(|s| !s.iter().all(|v| v.is_finite() && *v > 0.))
        {
            return Err(format!("{} must be greater than 0", field("uv_scale")));
        }
        if def
            .emissive
            .is_some_and(|c| !c.iter().all(|v| v.is_finite() && *v >= 0.))
        {
            return Err(format!(
                "{} components must be at least 0",
                field("emissive")
            ));
        }
        for (f, texture) in def.textures() {
            if texture.is_empty() {
                return Err(format!("{} must not be empty", field(f)));
            }
        }
    }
    Ok(())
}

/// Checks that the cell-side wall models are named.
fn validate_sides(sides: &Sides) -> Result<(), String> {
    for (name, asset) in [
        ("straight", Some(&sides.straight)),
        ("inner_corner", sides.inner_corner.as_ref()),
        ("outer_corner", sides.outer_corner.as_ref()),
    ] {
        if asset.is_some_and(|a| a.is_empty()) {
            return Err(format!("walls.sides.{name} must not be empty"));
        }
    }
    Ok(())
}

/// Checks that kit entries have parts naming model files, with sane transforms.
fn validate_kit(kit: &BTreeMap<String, Vec<KitPart>>) -> Result<(), String> {
    for (name, parts) in kit {
        if name.is_empty() {
            return Err("kit entry names must not be empty".into());
        }
        if parts.is_empty() {
            return Err(format!("kit.\"{name}\" must have at least one part"));
        }
        for (i, part) in parts.iter().enumerate() {
            let field = format!("kit.\"{name}\"[{i}]");
            if part.model.is_empty() {
                return Err(format!("{field}.model must not be empty"));
            }
            if kit.contains_key(&part.model) {
                return Err(format!(
                    "{field}.model \"{}\" is a kit entry; parts must name model files",
                    part.model
                ));
            }
            if part.turns > 3 {
                return Err(format!("{field}.turns must be 0 to 3, got {}", part.turns));
            }
            if !part
                .offset
                .iter()
                .chain(&part.rotation)
                .chain(&part.pivot)
                .all(|v| v.is_finite())
            {
                return Err(format!("{field}.offset, rotation and pivot must be finite"));
            }
            if !part.scale.iter().all(|v| v.is_finite() && *v > 0.) {
                return Err(format!("{field}.scale must be greater than 0"));
            }
            validate_materials(&format!("{field}.materials"), &part.materials)?;
            if let Some(around) = &part.around {
                if !(1..=64).contains(&around.count) {
                    return Err(format!(
                        "{field}.around.count must be 1 to 64, got {}",
                        around.count
                    ));
                }
                if !around
                    .center
                    .iter()
                    .chain([&around.from, &around.to])
                    .all(|v| v.is_finite())
                {
                    return Err(format!("{field}.around numbers must be finite"));
                }
            }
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

/// The manifest the tests run against, one of the packs bundled with the repository.
#[cfg(test)]
pub fn test_manifest() -> PathBuf {
    crate::project_root().join("packs/dungeon_pack.ron")
}

/// Installs the process-wide pack. Call once, before anything reads [`get`].
pub fn install(pack: Pack) -> Result<(), String> {
    PACK.set(pack)
        .map_err(|_| "The asset pack is already installed".to_string())
}

/// The installed pack. Tests, which install nothing, get [`test_manifest`]
/// on first use; they never read `DUNGEON_PACK`, so they stay hermetic.
pub fn get() -> &'static Pack {
    #[cfg(test)]
    return PACK.get_or_init(|| Pack::load(&test_manifest()).unwrap_or_else(|e| panic!("{e}")));
    #[cfg(not(test))]
    PACK.get()
        .expect("the asset pack is installed at startup, before anything reads it")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kaykit_text() -> String {
        std::fs::read_to_string(test_manifest()).unwrap()
    }

    #[test]
    fn kaykit_manifest_parses() {
        let pack = Pack::load(&test_manifest()).unwrap();
        assert_eq!(pack.name, "KayKit Dungeon Remastered");
        assert_eq!(pack.grid.tile, 4.0);
        assert_eq!(pack.half_tile(), 2.0);
        assert_eq!(pack.grid.floor_step, 4);
    }

    /// Checks a pack's grid and stair numbers against its model bounds. The
    /// stair under-floor is tile-sized and the straight junction is one wall high.
    fn check_manifest_against_models(p: &Pack) {
        let close = |a: f32, b: f32| (a - b).abs() < 1e-4;
        let bounds = |asset: &str| p.asset_bounds(asset).unwrap_or_else(|e| panic!("{e}"));
        let (min, max) = bounds(&p.stairs.under_floor);
        assert!(
            close(max.x - min.x, p.grid.tile),
            "stairs.under_floor vs grid.tile: {min} {max}"
        );
        assert!(
            close(max.y, p.grid.floor_surface),
            "stairs.under_floor vs grid.floor_surface: {min} {max}"
        );
        let straight = match (&p.walls.junctions, &p.walls.sides) {
            (Some(junctions), _) => &junctions.straight.asset,
            (_, Some(sides)) => &sides.straight,
            _ => unreachable!(),
        };
        let (_, max) = bounds(straight);
        assert!(
            close(max.y, p.walls.height),
            "plain straight wall {straight} vs walls.height: {max}"
        );
        for (i, s) in p.stair_styles().iter().enumerate() {
            let (min, max) = bounds(&s.asset);
            let name = format!("stairs.styles[{i}] {}", s.id);
            // A side wall may overhang the run at both ends, so the model is at
            // least as deep as its run.
            assert!(
                max.z - min.z >= s.run - 1e-3,
                "{name}: model depth vs run {}: {min} {max}",
                s.run
            );
            assert!(
                (max.x - min.x - s.width).abs() < 1e-3,
                "{name}: model width vs width {}: {min} {max}",
                s.width
            );
            assert!(
                (max.y - 2. * s.pick_half_height).abs() < 1e-3,
                "{name}: pick_half_height: {min} {max}"
            );
            assert!(
                s.run <= s.length as f32 * p.grid.tile + 1e-3,
                "{name}: run {} is longer than its {} cells",
                s.run,
                s.length
            );
            if let Some(ramp) = &s.ramp {
                assert!(
                    (ramp.half_width - max.x).abs() < 1e-3,
                    "{name}: ramp.half_width: {min} {max}"
                );
            }
        }
        for (i, style) in p.floors.styles.iter().enumerate() {
            let Some(corner) = &style.corner else {
                continue;
            };
            for asset in std::iter::once(&corner.asset).chain(&corner.quarters) {
                let (min, max) = bounds(asset);
                assert!(
                    close(max.x - min.x, p.half_tile()) && close(max.z - min.z, p.half_tile()),
                    "floors.styles[{i}] corner model {asset} is not a tile/2 square: {min} {max}"
                );
            }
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
        assert_eq!(p.walls.junctions.as_ref().unwrap().straight.asset, "wall");
        check_manifest_against_models(p);
    }

    fn scifi_path() -> PathBuf {
        crate::project_root().join("packs/scifi_pack.ron")
    }

    #[test]
    fn scifi_manifest_matches_models() {
        let p = Pack::load(&scifi_path()).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(p.name, "Quaternius Modular SciFi MegaKit");
        assert!(p.walls.cell_sides());
        // Models are found in the kit's category folders.
        assert_eq!(
            p.scene_path("WallBand_Straight"),
            "Walls/WallBand_Straight.gltf#Scene0"
        );
        assert_eq!(
            p.scene_path("Walls/WallBand_Straight"),
            p.scene_path("WallBand_Straight")
        );
        check_manifest_against_models(&p);
    }

    #[test]
    fn kit_entries_compose_their_parts() {
        let p = Pack::load(&scifi_path()).unwrap();
        let parts = p.parts("door");
        assert_eq!(
            parts.iter().map(|part| part.model).collect::<Vec<_>>(),
            ["Door_Frame_Square", "Door_Simple", "Door_Simple"]
        );
        // The mirrored leaf is turned half way round about the wall line.
        let leaf = parts[2]
            .transform
            .transform_point3(bevy::math::Vec3::new(-1., 0., 0.));
        assert!(
            leaf.abs_diff_eq(bevy::math::Vec3::new(1., 0., -2.), 1e-5),
            "{leaf}"
        );
        // A model file that is not a kit entry is its own single part.
        assert_eq!(p.parts("Prop_Chest").len(), 1);
        // The straight wall turns onto the north side of its cell.
        let (min, max) = p.asset_bounds("wall").unwrap();
        assert!((min.z + 2.2).abs() < 0.01 && max.z < -1.7, "{min} {max}");
        assert!(
            (min.x + 2.).abs() < 0.01 && (max.x - 2.).abs() < 0.01,
            "{min} {max}"
        );
    }

    #[test]
    fn lighting_presets_resolve_by_name() {
        let p = Pack::load(&scifi_path()).unwrap();
        let interior = p.lighting_named(Some("interior")).unwrap();
        assert_eq!(interior, &p.lighting_presets["Interior"]);
        assert_eq!(p.lighting_name("specimen-LAB"), Some("Specimen lab"));
        assert_eq!(p.lighting_named(Some("Default")), Some(&p.lighting));
        assert_eq!(p.lighting_named(None), Some(&p.lighting));
        assert_eq!(p.lighting_named(Some("disco")), None);

        let tiny = tiny_text();
        let parse = |presets: &str| {
            let text = tiny.replacen(
                "props: [",
                &format!("lighting_presets: {{{presets}}}, props: ["),
                1,
            );
            assert_ne!(text, tiny);
            Pack::parse(&text, PathBuf::new()).unwrap_err()
        };
        let error = parse("\"Default\": ()");
        assert!(error.contains("default"), "{error}");
        let error = parse("\"Night\": (exposure_ev100: inf)");
        assert!(
            error.contains("lighting_presets.\"Night\": lighting.exposure_ev100"),
            "{error}"
        );
    }

    #[test]
    fn material_validation_errors() {
        let tiny = tiny_text();
        let parse = |materials: &str| {
            let text = tiny.replacen(
                "props: [",
                &format!("materials: {{{materials}}}, props: ["),
                1,
            );
            assert_ne!(text, tiny);
            Pack::parse(&text, PathBuf::new())
        };
        parse("\"glass\": (alpha: Some(Blend), base_color: Some((1.0, 1.0, 1.0, 0.3)))").unwrap();
        for (def, field) in [
            ("(base_color: Some((2.0, 0.0, 0.0, 1.0)))", "base_color"),
            ("(roughness: Some(-1.0))", "roughness"),
            ("(alpha: Some(Mask(1.5)))", "alpha"),
            ("(emissive: Some((-1.0, 0.0, 0.0)))", "emissive"),
            ("(emissive_texture: Some(\"\"))", "emissive_texture"),
        ] {
            let error = parse(&format!("\"m\": {def}")).unwrap_err();
            assert!(
                error.contains(&format!("materials.\"m\".{field}")),
                "{def}: {error}"
            );
        }
    }

    #[test]
    fn kit_part_rotation_turns_before_quarter_turns() {
        let part = KitPart {
            model: "barrel".into(),
            offset: [0., 0., 0.],
            turns: 1,
            rotation: [0., 0., 90.],
            pivot: [0.; 3],
            scale: [1.; 3],
            materials: BTreeMap::new(),
            around: None,
        };
        // About Z, +Y goes to -X; a quarter turn then takes -X to +Z.
        let up = part.transform().transform_vector3(bevy::math::Vec3::Y);
        assert!(up.abs_diff_eq(bevy::math::Vec3::Z, 1e-5), "{up}");
        // Turning about a pivot leaves the pivot in place.
        let tilted = KitPart {
            turns: 0,
            pivot: [-2., 0., 0.],
            rotation: [0., 0., -50.],
            ..part
        };
        let base = tilted
            .transform()
            .transform_point3(bevy::math::Vec3::new(-2., 0., 1.));
        assert!(
            base.abs_diff_eq(bevy::math::Vec3::new(-2., 0., 1.), 1e-5),
            "{base}"
        );
    }

    #[test]
    fn around_repeats_a_part_along_an_arc() {
        let around = Around {
            center: [2., 2.],
            from: 0.,
            to: -90.,
            count: 3,
        };
        // A point 4 west of the centre swings round toward the north.
        let start = bevy::math::Vec3::new(-2., 0., 2.);
        let points: Vec<_> = around.turns().map(|t| t.transform_point3(start)).collect();
        assert_eq!(points.len(), 3);
        for (point, degrees) in points.iter().zip([15f32, 45., 75.]) {
            let (sin, cos) = degrees.to_radians().sin_cos();
            let expected = bevy::math::Vec3::new(2. - 4. * cos, 0., 2. - 4. * sin);
            assert!(point.abs_diff_eq(expected, 1e-4), "{point} vs {expected}");
        }
        let tiny = tiny_text();
        let text = tiny.replacen(
            "props: [",
            "kit: {\"arc\": [(model: \"chest\", around: Some((center: (0.0, 0.0), from: 0.0, to: 90.0, count: 4)))]}, props: [",
            1,
        );
        let pack = Pack::parse(&text, PathBuf::new()).unwrap();
        let parts = pack.parts("arc");
        assert_eq!(parts.len(), 4);
        assert!(parts.iter().all(|p| p.source == 0 && p.model == "chest"));
        let error = Pack::parse(&text.replace("count: 4", "count: 0"), PathBuf::new()).unwrap_err();
        assert!(error.contains("kit.\"arc\"[0].around.count"), "{error}");
    }

    #[test]
    fn kit_validation_errors() {
        let tiny = tiny_text();
        let parse = |kit: &str| {
            let text = tiny.replacen("props: [", &format!("kit: {{{kit}}}, props: ["), 1);
            assert_ne!(text, tiny);
            Pack::parse(&text, PathBuf::new()).unwrap_err()
        };
        let error = parse("\"a\": []");
        assert!(
            error.contains("kit.\"a\" must have at least one part"),
            "{error}"
        );
        let error = parse("\"a\": [(model: \"chest\", turns: 4)]");
        assert!(error.contains("kit.\"a\"[0].turns"), "{error}");
        let error = parse("\"a\": [(model: \"b\")], \"b\": [(model: \"chest\")]");
        assert!(error.contains("is a kit entry"), "{error}");
        let error = parse("\"a\": [(model: \"chest\", scale: (1.0, 0.0, 1.0))]");
        assert!(error.contains("kit.\"a\"[0].scale"), "{error}");
        let error =
            parse("\"a\": [(model: \"chest\", materials: {\"glass\": (roughness: Some(2.0))})]");
        assert!(
            error.contains("kit.\"a\"[0].materials.\"glass\".roughness"),
            "{error}"
        );
        let error = parse("\"a\": [(model: \"chest\", pivot: (inf, 0.0, 0.0))]");
        assert!(
            error.contains("kit.\"a\"[0].offset, rotation and pivot"),
            "{error}"
        );
    }

    #[test]
    fn wall_layout_is_junctions_or_sides() {
        let both = tiny_text().replacen(
            "styles: [\n            (id: \"Plain\"",
            "sides: (straight: \"wall\"),\n        styles: [\n            (id: \"Plain\"",
            1,
        );
        assert_ne!(both, tiny_text());
        let error = Pack::parse(&both, PathBuf::new()).unwrap_err();
        assert!(
            error.contains("exactly one of junctions or sides"),
            "{error}"
        );
        let start = both.find("        junctions: (").unwrap();
        let end = start + both[start..].find("        ),\n").unwrap() + "        ),\n".len();
        let sides = format!("{}{}", &both[..start], &both[end..]);
        let pack = Pack::parse(&sides, PathBuf::new()).unwrap();
        assert!(pack.walls.cell_sides());
        assert_eq!(pack.walls.sides.as_ref().unwrap().inner_corner, None);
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
    fn kaykit_stair_styles_match_editor_order() {
        let ids: Vec<_> = get().stair_styles().iter().map(|s| s.id.as_str()).collect();
        assert_eq!(
            ids,
            [
                "Narrow",
                "Stone",
                "Wide",
                "Long",
                "Wood",
                "Walled",
                "WallLeft",
                "WallRight"
            ]
        );
        let narrow = &get().stair_styles()[0];
        assert_eq!(narrow.asset, "stairs_narrow");
        assert_eq!((narrow.length, narrow.width, narrow.run), (1, 4., 4.));
        assert_eq!(narrow.ascent_offset, 2.);
        let wide = &get().stair_styles()[2];
        assert!(wide.clear_sides);
        let long = &get().stair_styles()[3];
        assert_eq!((long.length, long.run), (2, 8.));
    }

    #[test]
    fn legacy_one_stair_form_resolves_to_one_style() {
        let tiny = Pack::parse(&tiny_text(), PathBuf::new()).unwrap();
        let styles = tiny.stair_styles();
        assert_eq!(styles.len(), 1);
        assert_eq!(styles[0].id, "Stairs");
        assert_eq!(styles[0].asset, "stairs_wood");
        assert_eq!(
            (styles[0].length, styles[0].width, styles[0].run),
            (1, 2., 2.)
        );
        assert_eq!(styles[0].ascent_offset, 1.);
        assert_eq!(styles[0].ramp, None);
    }

    #[test]
    fn stair_style_validation_errors() {
        let parse = |text: &str| Pack::parse(text, PathBuf::new()).unwrap_err();
        let kaykit = kaykit_text();
        let text = kaykit.replace(
            "under_floor: \"floor_tile_large\",",
            "under_floor: \"floor_tile_large\",\n        asset: \"stairs\",",
        );
        assert_ne!(text, kaykit);
        let error = parse(&text);
        assert!(error.contains("either asset"), "{error}");

        let text = kaykit.replace("id: \"Stone\",", "id: \"narrow\",");
        assert_ne!(text, kaykit);
        let error = parse(&text);
        assert!(error.contains("stairs.styles[1].id"), "{error}");

        let text = kaykit.replace("clear_sides: true,", "");
        assert_ne!(text, kaykit);
        let error = parse(&text);
        assert!(error.contains("stairs.styles[2].clear_sides"), "{error}");

        let text = kaykit.replace("length: Some(2),", "length: Some(0),");
        assert_ne!(text, kaykit);
        let error = parse(&text);
        assert!(error.contains("stairs.styles[3].length"), "{error}");

        let text = kaykit.replace("run: Some(6.0),", "run: Some(3.0),");
        assert_ne!(text, kaykit);
        let error = parse(&text);
        assert!(error.contains("stairs.styles[4].run"), "{error}");

        let start = kaykit
            .find("        styles: [\n            (\n                id: \"Narrow\"")
            .unwrap();
        let end = start + kaykit[start..].find("        ],\n").unwrap() + "        ],\n".len();
        let text = format!("{}{}", &kaykit[..start], &kaykit[end..]);
        let error = parse(&text);
        assert!(error.contains("stairs.styles must not be empty"), "{error}");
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
        let root = test_manifest().parent().unwrap().to_path_buf();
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
                "Spikes",
                "Air"
            ]
        );
        let unsafe_: Vec<_> = get()
            .floors
            .styles
            .iter()
            .filter(|s| !s.safe_spawn)
            .map(|s| s.label.as_str())
            .collect();
        assert_eq!(unsafe_, ["Open grate", "Spikes", "Air"]);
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

    #[test]
    fn kaykit_corner_pieces_parse() {
        use crate::rooms::Corner;
        let styles = &get().floors.styles;
        // Every floor that places tiles has a corner piece; open air has none.
        assert!(
            styles
                .iter()
                .all(|s| s.corner.is_some() == !matches!(s.recipe, FloorRecipe::Open))
        );
        let stone = styles[0].corner.as_ref().unwrap();
        assert_eq!(
            (
                stone.asset.as_str(),
                stone.cuts,
                stone.open,
                &stone.quarters
            ),
            ("floor_tile_small_corner", Corner::SW, true, &None)
        );
        let dirt = styles[1].corner.as_ref().unwrap();
        assert_eq!(
            (dirt.asset.as_str(), dirt.cuts, dirt.open),
            ("floor_dirt_small_corner", Corner::NE, false)
        );
        let grate = styles[4].corner.as_ref().unwrap();
        assert!(grate.open);
        assert_eq!(grate.quarters.as_deref(), Some("floor_tile_small"));
        let fields: Vec<_> = styles[4].assets().into_iter().map(|(f, _)| f).collect();
        assert_eq!(
            fields,
            [
                "recipe.block",
                "recipe.single",
                "corner.asset",
                "corner.quarters"
            ]
        );
    }

    #[test]
    fn corner_without_quarters_on_a_block_style_is_an_error() {
        let text = kaykit_text().replacen(
            "cuts: SW, quarters: Some(\"floor_tile_small\")",
            "cuts: SW",
            1,
        );
        let error = Pack::parse(&text, PathBuf::new()).unwrap_err();
        assert!(
            error.contains("floors.styles[4].corner.quarters is required"),
            "{error}"
        );
    }

    #[test]
    fn empty_corner_asset_is_an_error() {
        let text = kaykit_text().replacen(
            "corner: Some((asset: \"floor_tile_small_corner\"",
            "corner: Some((asset: \"\"",
            1,
        );
        let error = Pack::parse(&text, PathBuf::new()).unwrap_err();
        assert!(
            error.contains("floors.styles[0].corner.asset must not be empty"),
            "{error}"
        );
    }

    #[test]
    fn missing_corner_model_is_reported_by_field() {
        let models = test_manifest().with_extension("").join("Assets/gltf");
        let text = tiny_text()
            .replace(
                "\"../../../../packs/dungeon_pack/Assets/gltf\"",
                &format!("{:?}", models.display().to_string()),
            )
            .replace(
                "recipe: Single(asset: \"floor_tile_small\", rotate: false),",
                "recipe: Single(asset: \"floor_tile_small\", rotate: false),\n\
                 corner: Some((asset: \"no_such_corner\", cuts: SW, quarters: Some(\"floor_tile_small\"))),",
            );
        assert!(text.contains("no_such_corner"));
        let path =
            std::env::temp_dir().join(format!("tiny_pack_corner_{}.ron", std::process::id()));
        std::fs::write(&path, &text).unwrap();
        let error = Pack::load(&path).unwrap_err();
        std::fs::remove_file(&path).unwrap();
        assert!(error.contains("floors.styles[0].corner.asset"), "{error}");
        assert!(error.contains("no_such_corner.gltf"), "{error}");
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
            layers: Default::default(),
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
            &BTreeSet::new(),
        );
        let junction_assets: BTreeSet<_> = plain.iter().map(|p| p.asset.as_str()).collect();
        assert_eq!(
            junction_assets,
            BTreeSet::from(["wall_corner_small", "wall_half"])
        );
        assert!(plain.iter().all(|p| p.role == Role::Wall));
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
            .filter(|p| p.role == Role::Wall)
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
    fn lighting_defaults_when_absent() {
        let tiny = Pack::parse(&tiny_text(), PathBuf::new()).unwrap();
        assert!(!tiny_text().contains("lighting"));
        assert_eq!(tiny.lighting, Lighting::default());
    }

    #[test]
    fn lighting_defaults_are_the_plain_editor_look() {
        let defaults = Lighting::default();
        assert_eq!(defaults.background, [0.035, 0.045, 0.065]);
        assert_eq!(defaults.ambient.brightness, 400.);
        assert_eq!(defaults.sun.illuminance, 8000.);
        assert_eq!(defaults.fill, None);
        assert_eq!(defaults.tonemapping, Tonemap::TonyMcMapface);
        assert_eq!(defaults.exposure_ev100, 9.7);
        assert_eq!(defaults.bloom, None);
        assert_eq!(defaults.environment, None);
        assert!(validate_lighting(&defaults).is_ok());
    }

    #[test]
    fn kaykit_pack_tunes_its_own_lighting() {
        let pack = Pack::load(&test_manifest()).unwrap();
        let lighting = &pack.lighting;
        assert_ne!(*lighting, Lighting::default());
        assert!(lighting.fill.is_some());
        assert!(lighting.bloom.is_some());
        assert_eq!(lighting.tonemapping, Tonemap::KhronosPbrNeutral);
    }

    #[test]
    fn partial_lighting_section_fills_defaults() {
        let tiny = tiny_text();
        let text = tiny.replacen(
            "props: [",
            "lighting: (exposure_ev100: 11.0, sun: (illuminance: 5000.0), \
             bloom: Some((threshold: 2.0))), props: [",
            1,
        );
        assert_ne!(text, tiny);
        let lighting = &Pack::parse(&text, PathBuf::new()).unwrap().lighting;
        let defaults = Lighting::default();
        assert_eq!(lighting.exposure_ev100, 11.);
        assert_eq!(lighting.sun.illuminance, 5000.);
        assert_eq!(lighting.sun.direction, defaults.sun.direction);
        assert_eq!(lighting.ambient, defaults.ambient);
        assert_eq!(lighting.background, defaults.background);
        let bloom = lighting.bloom.as_ref().unwrap();
        assert_eq!(bloom.threshold, 2.);
        assert_eq!(bloom.intensity, GlowDef::default().intensity);
    }

    #[test]
    fn lighting_validation_errors() {
        let tiny = tiny_text();
        let parse = |section: &str| {
            let text = tiny.replacen("props: [", &format!("lighting: ({section}), props: ["), 1);
            assert_ne!(text, tiny);
            Pack::parse(&text, PathBuf::new()).unwrap_err()
        };
        for (section, field) in [
            ("sun: (illuminance: -1.0)", "lighting.sun.illuminance"),
            (
                "sun: (direction: (0.0, 0.0, 0.0))",
                "lighting.sun.direction",
            ),
            (
                "fill: Some((direction: (0.0, 0.0, 0.0)))",
                "lighting.fill.direction",
            ),
            ("background: (1.5, 0.0, 0.0)", "lighting.background"),
            (
                "ambient: (color: (0.0, -0.1, 0.0))",
                "lighting.ambient.color",
            ),
            ("ambient: (brightness: -5.0)", "lighting.ambient.brightness"),
            ("exposure_ev100: inf", "lighting.exposure_ev100"),
            ("bloom: Some((intensity: -0.1))", "lighting.bloom.intensity"),
            (
                "environment: Some((ground: (2.0, 0.0, 0.0)))",
                "lighting.environment.ground",
            ),
            (
                "environment: Some((intensity: -1.0))",
                "lighting.environment.intensity",
            ),
        ] {
            let error = parse(section);
            assert!(error.contains(field), "{section}: {error}");
        }
        let error = parse("glow: 1.0");
        assert!(error.contains("glow"), "{error}");
        let error = parse("sun: (brightness: 1.0)");
        assert!(error.contains("brightness"), "{error}");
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
        let models = test_manifest().with_extension("").join("Assets/gltf");
        let text = tiny
            .replace(
                "\"../../../../packs/dungeon_pack/Assets/gltf\"",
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
