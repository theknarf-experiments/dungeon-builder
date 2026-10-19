//! Scene lighting and camera response, driven by the pack manifest's `lighting`
//! section (or the level's chosen `lighting_presets` entry): clear colour,
//! ambient light, a shadow-casting sun, an optional fill light, an environment
//! map, tonemapping, exposure and bloom.
use crate::pack::{self, AntiAliasing, EnvironmentDef, GlowDef, Lighting, SunDef, Tonemap};
use bevy::{
    anti_alias::{smaa::Smaa, taa::TemporalAntiAliasing},
    camera::Exposure,
    core_pipeline::tonemapping::Tonemapping,
    ecs::system::EntityCommands,
    light::{
        AmbientLight, CascadeShadowConfigBuilder, DirectionalLightShadowMap, EnvironmentMapLight,
        GlobalAmbientLight,
    },
    post_process::bloom::{Bloom, BloomCompositeMode, BloomPrefilter},
    prelude::*,
};

/// Width and height of each sun shadow cascade.
const SHADOW_MAP_SIZE: usize = 4096;
/// Ambient brightness in the prop gallery thumbnails at Blender's exposure. The
/// thumbnails have their own point light and do not follow the scene's ambient.
const THUMBNAIL_AMBIENT: f32 = 400.;

pub(crate) struct LightingPlugin;

impl Plugin for LightingPlugin {
    fn build(&self, app: &mut App) {
        let lighting = &pack::get().lighting;
        let [r, g, b] = lighting.background;
        app.insert_resource(ClearColor(Color::srgb(r, g, b)))
            .insert_resource(GlobalAmbientLight {
                color: linear(lighting.ambient.color),
                brightness: lighting.ambient.brightness,
                ..default()
            })
            .insert_resource(DirectionalLightShadowMap {
                size: SHADOW_MAP_SIZE,
            })
            .init_resource::<Preset>()
            .add_systems(Startup, (spawn_lights, build_environment))
            .add_systems(
                Update,
                (
                    apply_preset.run_if(resource_changed::<Preset>),
                    light_cameras,
                ),
            );
    }
}

/// The lighting preset the level uses, by its manifest name; `None` is the
/// pack's own `lighting`.
#[derive(Resource, Clone, Debug, Default, PartialEq)]
pub(crate) struct Preset(pub Option<String>);

impl Preset {
    pub(crate) fn lighting(&self) -> &'static Lighting {
        let pack = pack::get();
        pack.lighting_named(self.0.as_deref())
            .unwrap_or(&pack.lighting)
    }
}

/// Gives the scene and the editor camera the chosen preset's look. Gallery
/// thumbnails keep the pack's own `lighting`.
#[allow(clippy::too_many_arguments)]
fn apply_preset(
    preset: Res<Preset>,
    mut commands: Commands,
    mut clear: ResMut<ClearColor>,
    mut ambient: ResMut<GlobalAmbientLight>,
    mut images: ResMut<Assets<Image>>,
    mut suns: Query<(&mut DirectionalLight, &mut Transform), With<Sun>>,
    fills: Query<Entity, With<Fill>>,
    cameras: Query<Entity, With<crate::EditorCamera>>,
) {
    let lighting = preset.lighting();
    let [r, g, b] = lighting.background;
    clear.0 = Color::srgb(r, g, b);
    ambient.color = linear(lighting.ambient.color);
    ambient.brightness = lighting.ambient.brightness;
    for (mut light, mut transform) in &mut suns {
        *light = directional(&lighting.sun, lighting.sun.shadows);
        *transform = sun_transform(lighting.sun.direction);
    }
    for fill in &fills {
        commands.entity(fill).despawn();
    }
    if let Some(fill) = &lighting.fill {
        commands.spawn((
            Fill,
            directional(fill, false),
            sun_transform(fill.direction),
        ));
    }
    for camera in &cameras {
        let mut camera = commands.entity(camera);
        camera.remove::<(Bloom, Smaa, TemporalAntiAliasing)>();
        configure_camera(&mut camera, lighting);
        match &lighting.environment {
            Some(def) => camera.insert(environment_light(&mut images, def)),
            None => camera.remove::<EnvironmentMapLight>(),
        };
    }
}

/// The manifest's environment map, shared by every 3D camera.
#[derive(Resource)]
struct Environment(EnvironmentMapLight);

fn build_environment(mut commands: Commands, mut images: ResMut<Assets<Image>>) {
    if let Some(def) = &pack::get().lighting.environment {
        commands.insert_resource(Environment(environment_light(&mut images, def)));
    }
}

pub(crate) fn environment_light(
    images: &mut Assets<Image>,
    def: &EnvironmentDef,
) -> EnvironmentMapLight {
    EnvironmentMapLight::hemispherical_gradient(
        images,
        linear(def.sky),
        linear(def.horizon),
        linear(def.ground),
    )
    .with_intensity(def.intensity)
}

/// 3D cameras other than the editor's that have no environment map yet.
type UnlitThumbnails = (
    With<Camera3d>,
    Without<EnvironmentMapLight>,
    Without<crate::EditorCamera>,
);

/// Gives new gallery thumbnail cameras the environment map; the editor
/// camera gets its preset's in [`apply_preset`].
fn light_cameras(
    mut commands: Commands,
    environment: Option<Res<Environment>>,
    cameras: Query<Entity, UnlitThumbnails>,
) {
    let Some(environment) = environment else {
        return;
    };
    for camera in &cameras {
        commands.entity(camera).insert(environment.0.clone());
    }
}

/// The shadow-casting main light.
#[derive(Component)]
pub(crate) struct Sun;

/// The optional shadowless fill light.
#[derive(Component)]
pub(crate) struct Fill;

fn linear([r, g, b]: [f32; 3]) -> Color {
    Color::linear_rgb(r, g, b)
}

pub(crate) fn spawn_lights(mut commands: Commands) {
    let lighting = &pack::get().lighting;
    commands.spawn((
        Sun,
        directional(&lighting.sun, lighting.sun.shadows),
        sun_transform(lighting.sun.direction),
        // The orbit camera sits 38-150 units from the level, so the default
        // 10/150 split wastes resolution up close and drops far shadows.
        CascadeShadowConfigBuilder {
            num_cascades: 4,
            first_cascade_far_bound: 30.,
            maximum_distance: 250.,
            ..default()
        }
        .build(),
    ));
    if let Some(fill) = &lighting.fill {
        commands.spawn((
            Fill,
            directional(fill, false),
            sun_transform(fill.direction),
        ));
    }
}

/// A transform for a directional light shining from `direction` (pointing from
/// the scene toward the light) onto the scene.
pub(crate) fn sun_transform(direction: [f32; 3]) -> Transform {
    let toward = Vec3::from_array(direction).normalize_or(Vec3::Y);
    let up = if toward.cross(Vec3::Y).length_squared() < 1e-6 {
        Vec3::Z
    } else {
        Vec3::Y
    };
    Transform::default().looking_to(-toward, up)
}

fn directional(def: &SunDef, shadows: bool) -> DirectionalLight {
    DirectionalLight {
        color: linear(def.color),
        illuminance: def.illuminance,
        shadow_maps_enabled: shadows,
        ..default()
    }
}

pub(crate) fn tonemapping(tonemap: Tonemap) -> Tonemapping {
    match tonemap {
        Tonemap::None => Tonemapping::None,
        Tonemap::Linear => Tonemapping::Linear,
        Tonemap::Reinhard => Tonemapping::Reinhard,
        Tonemap::ReinhardLuminance => Tonemapping::ReinhardLuminance,
        Tonemap::AcesFitted => Tonemapping::AcesFitted,
        Tonemap::AgX => Tonemapping::AgX,
        Tonemap::SomewhatBoringDisplayTransform => Tonemapping::SomewhatBoringDisplayTransform,
        Tonemap::TonyMcMapface => Tonemapping::TonyMcMapface,
        Tonemap::BlenderFilmic => Tonemapping::BlenderFilmic,
        Tonemap::KhronosPbrNeutral => Tonemapping::KhronosPbrNeutral,
    }
}

pub(crate) fn bloom(glow: &GlowDef) -> Bloom {
    Bloom {
        intensity: glow.intensity,
        prefilter: BloomPrefilter {
            threshold: glow.threshold,
            threshold_softness: glow.threshold_softness,
        },
        // A thresholded bloom only adds glow; energy conserving would dim the rest.
        composite_mode: if glow.threshold > 0. {
            BloomCompositeMode::Additive
        } else {
            BloomCompositeMode::EnergyConserving
        },
        ..Bloom::NATURAL
    }
}

/// Gives the editor camera the manifest's tonemapping, exposure and bloom.
/// Bloom brings in HDR rendering.
pub(crate) fn configure_camera(camera: &mut EntityCommands, lighting: &Lighting) {
    camera.insert((
        tonemapping(lighting.tonemapping),
        Exposure {
            ev100: lighting.exposure_ev100,
        },
    ));
    if let Some(glow) = &lighting.bloom {
        camera.insert(bloom(glow));
    }
    match lighting.anti_aliasing {
        AntiAliasing::Msaa => {
            camera.insert(Msaa::Sample4);
        }
        AntiAliasing::Smaa => {
            camera.insert((Msaa::Sample4, Smaa::default()));
        }
        // Temporal anti-aliasing requires multisampling off.
        AntiAliasing::Taa => {
            camera.insert((Msaa::Off, TemporalAntiAliasing::default()));
        }
    }
}

/// How much brighter thumbnail lights must be to look the same under the
/// manifest's exposure as under Blender's default exposure.
pub(crate) fn thumbnail_light_scale(lighting: &Lighting) -> f32 {
    (lighting.exposure_ev100 - Exposure::EV100_BLENDER).exp2()
}

/// Tonemapping, exposure and a fixed ambient level for the gallery thumbnail
/// camera, so its cards share the scene's response but keep a steady look.
pub(crate) fn thumbnail_components(lighting: &Lighting) -> (Tonemapping, Exposure, AmbientLight) {
    (
        tonemapping(lighting.tonemapping),
        Exposure {
            ev100: lighting.exposure_ev100,
        },
        AmbientLight {
            color: linear(lighting.ambient.color),
            brightness: THUMBNAIL_AMBIENT * thumbnail_light_scale(lighting),
            ..default()
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::camera::Hdr;

    #[test]
    fn sun_transform_faces_away_from_direction() {
        for direction in [
            [10., 20., 8.],
            [0.55, 1.4, 0.9],
            [0., 1., 0.],
            [0., -3., 0.],
        ] {
            let forward = sun_transform(direction).forward();
            let expected = -Vec3::from_array(direction).normalize();
            assert!(!forward.is_nan(), "{direction:?}");
            assert!(
                forward.distance(expected) < 1e-4,
                "{direction:?}: {forward:?}"
            );
        }
    }

    #[test]
    fn tonemap_variants_map_one_to_one() {
        let all = [
            Tonemap::None,
            Tonemap::Linear,
            Tonemap::Reinhard,
            Tonemap::ReinhardLuminance,
            Tonemap::AcesFitted,
            Tonemap::AgX,
            Tonemap::SomewhatBoringDisplayTransform,
            Tonemap::TonyMcMapface,
            Tonemap::BlenderFilmic,
            Tonemap::KhronosPbrNeutral,
        ];
        let mapped: Vec<Tonemapping> = all.iter().map(|&t| tonemapping(t)).collect();
        for (i, a) in mapped.iter().enumerate() {
            for b in &mapped[i + 1..] {
                assert_ne!(a, b);
            }
        }
        assert_eq!(tonemapping(Tonemap::TonyMcMapface), Tonemapping::default());
    }

    #[test]
    fn configure_camera_adds_bloom_only_when_configured() {
        let mut world = World::new();
        let plain = Lighting {
            bloom: None,
            exposure_ev100: 9.7,
            tonemapping: Tonemap::TonyMcMapface,
            ..Lighting::default()
        };
        let glowing = Lighting {
            bloom: Some(GlowDef {
                intensity: 0.1,
                threshold: 2.,
                threshold_softness: 0.5,
            }),
            exposure_ev100: 11.,
            tonemapping: Tonemap::AgX,
            ..Lighting::default()
        };
        let mut commands = world.commands();
        let a = commands.spawn_empty().id();
        configure_camera(&mut commands.entity(a), &plain);
        let b = commands.spawn_empty().id();
        configure_camera(&mut commands.entity(b), &glowing);
        world.flush();

        assert_eq!(world.get::<Exposure>(a).unwrap().ev100, 9.7);
        assert_eq!(
            *world.get::<Tonemapping>(a).unwrap(),
            Tonemapping::TonyMcMapface
        );
        assert!(world.get::<Bloom>(a).is_none());
        assert!(world.get::<Hdr>(a).is_none());

        assert_eq!(world.get::<Exposure>(b).unwrap().ev100, 11.);
        assert_eq!(*world.get::<Tonemapping>(b).unwrap(), Tonemapping::AgX);
        let bloom = world.get::<Bloom>(b).unwrap();
        assert_eq!(bloom.prefilter.threshold, 2.);
        assert_eq!(bloom.composite_mode, BloomCompositeMode::Additive);
        assert!(world.get::<Hdr>(b).is_some());
        assert_eq!(*world.get::<Msaa>(a).unwrap(), Msaa::Sample4);
        assert!(world.get::<TemporalAntiAliasing>(a).is_none());
    }

    #[test]
    fn anti_aliasing_picks_its_camera_components() {
        let mut world = World::new();
        let mut commands = world.commands();
        let [smaa, taa] = [AntiAliasing::Smaa, AntiAliasing::Taa].map(|anti_aliasing| {
            let id = commands.spawn_empty().id();
            configure_camera(
                &mut commands.entity(id),
                &Lighting {
                    anti_aliasing,
                    ..Lighting::default()
                },
            );
            id
        });
        world.flush();
        assert_eq!(*world.get::<Msaa>(smaa).unwrap(), Msaa::Sample4);
        assert!(world.get::<Smaa>(smaa).is_some());
        // Temporal anti-aliasing needs multisampling off.
        assert_eq!(*world.get::<Msaa>(taa).unwrap(), Msaa::Off);
        assert!(world.get::<TemporalAntiAliasing>(taa).is_some());
    }

    #[test]
    fn thumbnail_components_override_ambient() {
        let lighting = Lighting {
            exposure_ev100: 10.5,
            ..Lighting::default()
        };
        let (tonemap, exposure, ambient) = thumbnail_components(&lighting);
        assert_eq!(tonemap, tonemapping(lighting.tonemapping));
        assert_eq!(exposure.ev100, 10.5);
        assert!((ambient.brightness - THUMBNAIL_AMBIENT * 0.8_f32.exp2()).abs() < 1e-2);
        let blender = Lighting {
            exposure_ev100: Exposure::EV100_BLENDER,
            ..Lighting::default()
        };
        assert_eq!(thumbnail_light_scale(&blender), 1.);
        assert_eq!(ambient.color, linear(lighting.ambient.color));
    }
}
