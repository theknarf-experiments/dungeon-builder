//! Applies the pack manifest's `materials` changes, and those of individual kit
//! parts, to glTF materials as their models load. Each changed material is
//! cloned once per set of changes and shared by every mesh that used the
//! original.
use crate::pack::{self, AlphaDef, MaterialDef};
use bevy::{
    gltf::GltfMaterialName,
    image::{ImageAddressMode, ImageLoaderSettings, ImageSampler, ImageSamplerDescriptor},
    platform::collections::HashMap,
    prelude::*,
};
use std::collections::BTreeMap;

pub(crate) struct MaterialsPlugin;

impl Plugin for MaterialsPlugin {
    fn build(&self, app: &mut App) {
        if pack::get().changes_materials() {
            app.add_systems(PostUpdate, change_materials);
        }
    }
}

/// A kit part's own material changes, on the entity holding its scene.
#[derive(Component)]
pub(crate) struct PartMaterials(pub &'static BTreeMap<String, MaterialDef>);

/// Changed copies of glTF materials, by original material and the changes
/// applied (by address: every set lives in the installed pack).
#[derive(Default)]
struct Changed(HashMap<(AssetId<StandardMaterial>, usize), Handle<StandardMaterial>>);

/// A newly spawned glTF mesh, with what a material change may touch.
type NewGltfMesh<'a> = (
    Entity,
    &'a GltfMaterialName,
    &'a mut MeshMaterial3d<StandardMaterial>,
    &'a mut Visibility,
    Option<&'a Mesh3d>,
);

fn change_materials(
    mut meshes: Query<NewGltfMesh, Added<GltfMaterialName>>,
    mut mesh_assets: ResMut<Assets<Mesh>>,
    parents: Query<&ChildOf>,
    scopes: Query<&PartMaterials>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    server: Res<AssetServer>,
    mut changed: Local<Changed>,
) {
    let global = &pack::get().materials;
    for (entity, name, mut material, mut visibility, mesh) in &mut meshes {
        // The nearest kit part above the mesh may change this material.
        let scope = parents
            .iter_ancestors(entity)
            .find_map(|ancestor| scopes.get(ancestor).ok());
        let Some(def) = scope
            .and_then(|s| s.0.get(&name.0))
            .or_else(|| global.get(&name.0))
        else {
            continue;
        };
        if def.hidden == Some(true) {
            *visibility = Visibility::Hidden;
            continue;
        }
        // Normal maps need tangents, which glTF meshes only carry when their
        // own material has a normal map.
        if def.normal_map_texture.is_some()
            && let Some(mut mesh) = mesh.and_then(|m| mesh_assets.get_mut(&m.0))
            && !mesh.contains_attribute(Mesh::ATTRIBUTE_TANGENT)
            && let Err(e) = mesh.generate_tangents()
        {
            warn!("Cannot give material \"{}\" a normal map: {e}", name.0);
        }
        let key = (material.0.id(), std::ptr::from_ref(def) as usize);
        let original = key.0;
        if let Some(copy) = changed.0.get(&key) {
            material.0 = copy.clone();
            continue;
        }
        let Some(source) = materials.get(original) else {
            continue;
        };
        let mut copy = source.clone();
        apply(&mut copy, def, |path, srgb| load_image(&server, path, srgb));
        let copy = materials.add(copy);
        changed.0.insert(key, copy.clone());
        material.0 = copy;
    }
}

/// Loads a texture by asset path as glTF textures load: repeating, so it can
/// be tiled, and in sRGB only for colour.
fn load_image(server: &AssetServer, path: &str, srgb: bool) -> Handle<Image> {
    server
        .load_builder()
        .with_settings(move |settings: &mut ImageLoaderSettings| {
            settings.is_srgb = srgb;
            settings.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
                address_mode_u: ImageAddressMode::Repeat,
                address_mode_v: ImageAddressMode::Repeat,
                ..ImageSamplerDescriptor::linear()
            });
        })
        .load(path.to_string())
}

/// Applies `def` to `material`; `load` loads an image by asset path, as
/// sRGB colour or linear data.
pub(crate) fn apply(
    material: &mut StandardMaterial,
    def: &MaterialDef,
    mut load: impl FnMut(&str, bool) -> Handle<Image>,
) {
    if let Some(texture) = &def.base_color_texture {
        material.base_color_texture = Some(load(texture, true));
    }
    if let Some(texture) = &def.normal_map_texture {
        material.normal_map_texture = Some(load(texture, false));
    }
    if let Some(texture) = &def.orm_texture {
        let orm = load(texture, false);
        material.metallic_roughness_texture = Some(orm.clone());
        material.occlusion_texture = Some(orm);
    }
    if let Some([r, g, b, a]) = def.base_color {
        let base = material.base_color.to_linear();
        material.base_color =
            Color::linear_rgba(base.red * r, base.green * g, base.blue * b, base.alpha * a);
    }
    if let Some(alpha) = def.alpha {
        material.alpha_mode = match alpha {
            AlphaDef::Opaque => AlphaMode::Opaque,
            AlphaDef::Blend => AlphaMode::Blend,
            AlphaDef::Mask(cutoff) => AlphaMode::Mask(cutoff),
        };
    }
    if let Some(metallic) = def.metallic {
        material.metallic = metallic;
    }
    if let Some(roughness) = def.roughness {
        material.perceptual_roughness = roughness;
    }
    if let Some(reflectance) = def.reflectance {
        material.reflectance = reflectance;
    }
    if let Some(unlit) = def.unlit {
        material.unlit = unlit;
    }
    if let Some([u, v]) = def.uv_scale {
        material.uv_transform =
            bevy::math::Affine2::from_scale(bevy::math::Vec2::new(u, v)) * material.uv_transform;
    }
    if let Some([r, g, b]) = def.emissive {
        material.emissive = LinearRgba::rgb(r, g, b);
    }
    if let Some(texture) = &def.emissive_texture {
        material.emissive_texture = Some(load(texture, true));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn apply_changes_only_the_given_fields() {
        let mut material = StandardMaterial {
            base_color: Color::linear_rgba(0.8, 0.8, 0.8, 1.),
            metallic: 0.3,
            perceptual_roughness: 0.6,
            ..default()
        };
        let def = MaterialDef {
            base_color: Some([0.5, 1., 0.25, 0.4]),
            alpha: Some(AlphaDef::Blend),
            roughness: Some(0.1),
            reflectance: Some(0.),
            unlit: Some(true),
            uv_scale: Some([2., 3.]),
            emissive: Some([0., 2., 0.5]),
            emissive_texture: Some("glow.png".into()),
            base_color_texture: Some("plain.png".into()),
            ..default()
        };
        let mut loaded = vec![];
        let handle = Handle::<Image>::default();
        apply(&mut material, &def, |path, _| {
            loaded.push(path.to_string());
            handle.clone()
        });
        let base = material.base_color.to_linear();
        assert!((base.red - 0.4).abs() < 1e-6 && (base.blue - 0.2).abs() < 1e-6);
        assert!((base.alpha - 0.4).abs() < 1e-6);
        assert_eq!(material.alpha_mode, AlphaMode::Blend);
        assert_eq!(material.metallic, 0.3);
        assert_eq!(material.perceptual_roughness, 0.1);
        assert_eq!(material.reflectance, 0.);
        assert_eq!(
            material
                .uv_transform
                .transform_point2(bevy::math::Vec2::ONE),
            bevy::math::Vec2::new(2., 3.)
        );
        assert!(material.unlit);
        assert_eq!(material.emissive, LinearRgba::rgb(0., 2., 0.5));
        assert_eq!(loaded, ["plain.png", "glow.png"]);
        assert!(material.base_color_texture.is_some());
        assert!(material.emissive_texture.is_some());

        let untouched = StandardMaterial::default();
        let mut copy = untouched.clone();
        apply(&mut copy, &MaterialDef::default(), |_, _| unreachable!());
        assert_eq!(copy.base_color, untouched.base_color);
        assert_eq!(copy.emissive, untouched.emissive);
    }

    #[test]
    fn a_kit_part_changes_only_the_meshes_below_it() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<StandardMaterial>()
            .init_asset::<Image>()
            .init_asset::<Mesh>()
            .add_systems(Update, change_materials);
        let original = app
            .world_mut()
            .resource_mut::<Assets<StandardMaterial>>()
            .add(StandardMaterial::default());
        let changes: &'static BTreeMap<String, MaterialDef> =
            Box::leak(Box::new(BTreeMap::from([
                (
                    "glass".to_string(),
                    MaterialDef {
                        metallic: Some(0.75),
                        ..default()
                    },
                ),
                (
                    "frame".to_string(),
                    MaterialDef {
                        hidden: Some(true),
                        ..default()
                    },
                ),
            ])));
        let mesh = |world: &mut World, name: &str| {
            world
                .spawn((
                    GltfMaterialName(name.into()),
                    MeshMaterial3d(original.clone()),
                    Visibility::default(),
                ))
                .id()
        };
        let part = app.world_mut().spawn(PartMaterials(changes)).id();
        let node = app.world_mut().spawn(ChildOf(part)).id();
        let inside = mesh(app.world_mut(), "glass");
        app.world_mut().entity_mut(inside).insert(ChildOf(node));
        let other_name = mesh(app.world_mut(), "metal");
        app.world_mut().entity_mut(other_name).insert(ChildOf(node));
        let outside = mesh(app.world_mut(), "glass");
        let frame = mesh(app.world_mut(), "frame");
        app.world_mut().entity_mut(frame).insert(ChildOf(node));
        app.update();
        let world = app.world();
        let metallic = |e: Entity| {
            let handle = &world.get::<MeshMaterial3d<StandardMaterial>>(e).unwrap().0;
            world
                .resource::<Assets<StandardMaterial>>()
                .get(handle)
                .unwrap()
                .metallic
        };
        assert_eq!(metallic(inside), 0.75);
        assert_eq!(metallic(other_name), StandardMaterial::default().metallic);
        assert_eq!(metallic(outside), StandardMaterial::default().metallic);
        assert_eq!(world.get::<Visibility>(frame), Some(&Visibility::Hidden));
        assert_eq!(
            world.get::<Visibility>(inside),
            Some(&Visibility::default())
        );
    }
}
