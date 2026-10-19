//! Mipmaps and anisotropic filtering for loaded textures.
//!
//! Bevy loads PNG textures, including those a glTF model references, with a
//! single mip level. Seen from a distance or at a grazing angle, a texture
//! then samples only a few of its texels per pixel: thin lines break into
//! stair steps and highlights sparkle, which MSAA (it smooths only polygon
//! edges) cannot help. Each 8-bit RGBA texture gets a full mip chain, built
//! on a background thread once it loads, and its sampler blends between mips
//! and filters anisotropically.
use bevy::{
    asset::AssetEvent,
    image::{ImageFilterMode, ImageSampler, ImageSamplerDescriptor},
    prelude::*,
    render::render_resource::{TextureDimension, TextureFormat, TextureUsages},
    tasks::{AsyncComputeTaskPool, Task, block_on, poll_once},
};

/// The most texels a sample may blend along a surface seen at an angle.
const ANISOTROPY: u16 = 16;

pub(crate) struct MipmapsPlugin;

impl Plugin for MipmapsPlugin {
    fn build(&self, app: &mut App) {
        app.add_message::<MipmapsBuilt>()
            .add_systems(PostUpdate, (start_mipmaps, finish_mipmaps).chain());
    }
}

/// Mip chains being built, by texture.
#[derive(Default)]
struct Building(Vec<(AssetId<Image>, Task<Image>)>);

fn start_mipmaps(
    mut events: MessageReader<AssetEvent<Image>>,
    images: Res<Assets<Image>>,
    mut building: Local<Building>,
    mut finished: MessageWriter<MipmapsBuilt>,
) {
    for event in events.read() {
        let AssetEvent::Added { id } = event else {
            continue;
        };
        let Some(image) = images.get(*id).filter(|i| needs_mipmaps(i)) else {
            continue;
        };
        let mut copy = image.clone();
        let task = AsyncComputeTaskPool::get().spawn(async move {
            generate(&mut copy);
            copy
        });
        building.0.push((*id, task));
    }
    building
        .0
        .retain_mut(|(id, task)| match block_on(poll_once(task)) {
            Some(image) => {
                finished.write(MipmapsBuilt(*id, Box::new(image)));
                false
            }
            None => true,
        });
}

/// A texture with its mip chain built, ready to replace the loaded one.
#[derive(Message)]
struct MipmapsBuilt(AssetId<Image>, Box<Image>);

fn finish_mipmaps(mut built: MessageReader<MipmapsBuilt>, mut images: ResMut<Assets<Image>>) {
    for MipmapsBuilt(id, image) in built.read() {
        // Skip a texture that was replaced or unloaded meanwhile.
        if !images.get(*id).is_some_and(needs_mipmaps) {
            continue;
        }
        if let Some(mut target) = images.get_mut(*id) {
            target.data.clone_from(&image.data);
            target.texture_descriptor.mip_level_count = image.texture_descriptor.mip_level_count;
            target.sampler = image.sampler.clone();
        }
    }
}

/// A plain 8-bit RGBA 2D texture with one mip level, and its pixels at hand.
fn needs_mipmaps(image: &Image) -> bool {
    let d = &image.texture_descriptor;
    matches!(
        d.format,
        TextureFormat::Rgba8Unorm | TextureFormat::Rgba8UnormSrgb
    ) && d.dimension == TextureDimension::D2
        && d.mip_level_count == 1
        && d.size.depth_or_array_layers == 1
        && !d.usage.contains(TextureUsages::RENDER_ATTACHMENT)
        && (d.size.width > 1 || d.size.height > 1)
        && image.data.is_some()
}

/// Appends every mip level to `image`'s pixels and sets its sampler to use them.
pub(crate) fn generate(image: &mut Image) {
    let srgb = image.texture_descriptor.format == TextureFormat::Rgba8UnormSrgb;
    let (mut width, mut height) = (
        image.texture_descriptor.size.width as usize,
        image.texture_descriptor.size.height as usize,
    );
    let Some(data) = image.data.as_mut() else {
        return;
    };
    if data.len() != width * height * 4 {
        return;
    }
    let to_linear = to_linear_table(srgb);
    let mut level: Vec<u8> = data.clone();
    let mut levels = 1;
    while width > 1 || height > 1 {
        let (w, h) = ((width / 2).max(1), (height / 2).max(1));
        level = downsample(&level, width, height, w, h, &to_linear, srgb);
        data.extend_from_slice(&level);
        (width, height) = (w, h);
        levels += 1;
    }
    image.texture_descriptor.mip_level_count = levels;
    let mut sampler = match &image.sampler {
        ImageSampler::Descriptor(descriptor) => descriptor.clone(),
        ImageSampler::Default => ImageSamplerDescriptor::linear(),
    };
    sampler.mipmap_filter = ImageFilterMode::Linear;
    // Anisotropic filtering needs every filter to be linear.
    if sampler.mag_filter == ImageFilterMode::Linear
        && sampler.min_filter == ImageFilterMode::Linear
    {
        sampler.anisotropy_clamp = ANISOTROPY;
    }
    image.sampler = ImageSampler::Descriptor(sampler);
}

/// Each 8-bit channel value as linear light (colour channels of an sRGB
/// texture), or as itself scaled to 0..=1.
fn to_linear_table(srgb: bool) -> [f32; 256] {
    std::array::from_fn(|i| {
        let v = i as f32 / 255.;
        if !srgb {
            v
        } else if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    })
}

fn from_linear(v: f32, srgb: bool) -> u8 {
    let v = v.clamp(0., 1.);
    let encoded = if !srgb {
        v
    } else if v <= 0.003_130_8 {
        v * 12.92
    } else {
        1.055 * v.powf(1. / 2.4) - 0.055
    };
    (encoded * 255. + 0.5) as u8
}

/// A `w`x`h` level from a `width`x`height` one, each texel the average of the
/// (up to four) texels it covers. Colour averages in linear light; alpha and
/// the channels of non-colour textures average as they are.
fn downsample(
    src: &[u8],
    width: usize,
    height: usize,
    w: usize,
    h: usize,
    to_linear: &[f32; 256],
    srgb: bool,
) -> Vec<u8> {
    let mut out = vec![0; w * h * 4];
    for y in 0..h {
        let rows = [(2 * y).min(height - 1), (2 * y + 1).min(height - 1)];
        for x in 0..w {
            let columns = [(2 * x).min(width - 1), (2 * x + 1).min(width - 1)];
            let mut sum = [0f32; 4];
            for row in rows {
                for column in columns {
                    let texel = &src[(row * width + column) * 4..][..4];
                    for c in 0..3 {
                        sum[c] += to_linear[texel[c] as usize];
                    }
                    sum[3] += texel[3] as f32 / 255.;
                }
            }
            let texel = &mut out[(y * w + x) * 4..][..4];
            for c in 0..3 {
                texel[c] = from_linear(sum[c] / 4., srgb);
            }
            texel[3] = from_linear(sum[3] / 4., false);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::render::render_resource::{Extent3d, TextureDescriptor};

    fn image(width: u32, height: u32, format: TextureFormat, pixels: Vec<u8>) -> Image {
        let mut image = Image::default();
        image.texture_descriptor = TextureDescriptor {
            size: Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            format,
            ..image.texture_descriptor
        };
        image.data = Some(pixels);
        image
    }

    #[test]
    fn a_full_mip_chain_is_appended_and_the_sampler_uses_it() {
        // 4x2: a white left half and a black right half.
        let white = [255, 255, 255, 255];
        let black = [0, 0, 0, 255];
        let row = [white, white, black, black].concat();
        let mut texture = image(4, 2, TextureFormat::Rgba8Unorm, [row.clone(), row].concat());
        assert!(needs_mipmaps(&texture));
        generate(&mut texture);
        // 4x2, 2x1 and 1x1.
        assert_eq!(texture.texture_descriptor.mip_level_count, 3);
        let data = texture.data.as_ref().unwrap();
        assert_eq!(data.len(), (8 + 2 + 1) * 4);
        assert_eq!(&data[32..40], &[white, black].concat());
        assert_eq!(&data[40..44], &[128, 128, 128, 255]);
        let ImageSampler::Descriptor(sampler) = &texture.sampler else {
            panic!("no sampler");
        };
        assert_eq!(sampler.mipmap_filter, ImageFilterMode::Linear);
        assert_eq!(sampler.anisotropy_clamp, ANISOTROPY);
        // Already done.
        assert!(!needs_mipmaps(&texture));
    }

    #[test]
    fn srgb_colour_averages_in_linear_light() {
        let pixels = [[255, 255, 255, 255], [0, 0, 0, 255]].concat();
        let mut texture = image(2, 1, TextureFormat::Rgba8UnormSrgb, pixels);
        generate(&mut texture);
        // Half of white's light is sRGB 188, not 128; alpha stays linear.
        assert_eq!(
            &texture.data.as_ref().unwrap()[8..12],
            &[188, 188, 188, 255]
        );
    }

    #[test]
    fn render_targets_and_other_formats_are_left_alone() {
        let mut target = image(4, 4, TextureFormat::Rgba8UnormSrgb, vec![0; 64]);
        target.texture_descriptor.usage |= TextureUsages::RENDER_ATTACHMENT;
        assert!(!needs_mipmaps(&target));
        let float = image(4, 4, TextureFormat::Rgba32Float, vec![0; 256]);
        assert!(!needs_mipmaps(&float));
    }
}
