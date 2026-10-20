//! Remote control over the Bevy Remote Protocol (JSON-RPC over HTTP).
//!
//! Every editor action the UI offers is exposed as an `editor.*`, `view.*` or
//! `play.*` method that calls the same `Editor`/`Playtest` code the mouse and
//! keyboard paths use. `input.*` methods inject synthetic cursor, mouse and key
//! events for exercising the real UI, `app.screenshot` captures the rendered
//! frame, and `--headless` runs the whole editor without an OS window.
mod methods;

use crate::*;
use bevy::{
    camera::RenderTarget,
    diagnostic::FrameCount,
    input::{
        ButtonState, InputSystems,
        keyboard::{Key, KeyboardInput, NativeKey},
        mouse::{MouseButtonInput, MouseMotion, MouseScrollUnit, MouseWheel},
        touch::TouchPhase,
    },
    reflect::{
        TypeInfo, Typed,
        enums::{DynamicEnum, DynamicVariant},
    },
    remote::{BrpError, BrpResult, RemotePlugin, error_codes, http::RemoteHttpPlugin},
    render::{
        render_resource::{TextureFormat, TextureUsages},
        view::screenshot::{Screenshot, ScreenshotCaptured, save_to_disk},
    },
    window::{CursorOptions, PrimaryWindow, WindowResolution},
};
use serde_json::{Value, json};

/// JSON-RPC error code for an action the editor refused (invalid placement etc.).
pub const REJECTED: i16 = -32000;

/// Command line options for the game binary.
#[derive(Clone, Debug, PartialEq)]
pub struct Options {
    pub headless: bool,
    pub size: UVec2,
    pub port: Option<u16>,
    /// Asset pack manifest to load instead of `DUNGEON_PACK` or the bundled pack.
    pub pack: Option<PathBuf>,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            headless: false,
            size: UVec2::new(1440, 960),
            port: Some(bevy::remote::http::DEFAULT_PORT),
            pack: None,
        }
    }
}

impl Options {
    pub const USAGE: &str = "Usage: game [--headless] [--size WxH] [--port N] [--no-remote]
            [--pack FILE]

  --headless    Run without a window; the editor renders to an offscreen image.
  --size WxH    Window or offscreen resolution (default 1440x960).
  --port N      Bevy Remote Protocol port (default 15702).
  --no-remote   Do not start the remote protocol server.
  --pack FILE   Asset pack manifest (default: $DUNGEON_PACK, else the bundled
                packs/dungeon_pack.ron).";

    pub fn parse(args: impl IntoIterator<Item = String>) -> Result<Self, String> {
        let mut options = Self::default();
        let mut args = args.into_iter();
        while let Some(arg) = args.next() {
            match arg.as_str() {
                "--headless" => options.headless = true,
                "--no-remote" => options.port = None,
                "--size" => {
                    let value = args.next().ok_or("--size needs WxH")?;
                    let (w, h) = value.split_once('x').ok_or("--size needs WxH")?;
                    let w: u32 = w.parse().map_err(|_| "--size needs WxH")?;
                    let h: u32 = h.parse().map_err(|_| "--size needs WxH")?;
                    if w == 0 || h == 0 || w > 8192 || h > 8192 {
                        return Err("--size must be between 1x1 and 8192x8192".into());
                    }
                    options.size = UVec2::new(w, h);
                }
                "--port" => {
                    let value = args.next().ok_or("--port needs a number")?;
                    options.port = Some(value.parse().map_err(|_| "--port needs a number")?);
                }
                "--pack" => {
                    let value = args.next().ok_or("--pack needs a manifest path")?;
                    options.pack = Some(PathBuf::from(value));
                }
                "--help" | "-h" => return Err(Self::USAGE.into()),
                other => return Err(format!("Unknown argument {other}\n{}", Self::USAGE)),
            }
        }
        Ok(options)
    }
}

/// Runtime mode, readable by remote clients through `app.info`.
#[derive(Resource, Clone, Debug)]
pub struct Mode {
    pub headless: bool,
    pub size: UVec2,
    pub port: Option<u16>,
}

/// The image the editor camera renders to in headless mode.
#[derive(Resource)]
struct Offscreen(Handle<Image>);

pub struct RemoteControlPlugin(pub Options);

impl Plugin for RemoteControlPlugin {
    fn build(&self, app: &mut App) {
        let Options {
            headless,
            size,
            port,
            pack: _,
        } = self.0.clone();
        app.insert_resource(Mode {
            headless,
            size,
            port,
        })
        .init_resource::<InputQueue>()
        .add_systems(PreUpdate, flush_input.before(InputSystems));
        if headless {
            app.add_systems(PreStartup, spawn_stand_in_window)
                .add_systems(Startup, attach_offscreen_target.after(setup));
        }
        if let Some(port) = port {
            let remote = methods::register(
                RemotePlugin::default()
                    .with_method_main("app.info", info)
                    .with_method_main("app.frame", frame)
                    .with_method_main("app.screenshot", screenshot)
                    .with_method_main("app.quit", quit)
                    .with_method_main("input.cursor", input_cursor)
                    .with_method_main("input.mouse", input_mouse)
                    .with_method_main("input.key", input_key)
                    .with_method_main("input.scroll", input_scroll)
                    .with_method_main("input.motion", input_motion),
            );
            app.add_plugins((remote, RemoteHttpPlugin::default().with_port(port)));
        }
    }
}

/// Headless mode has no winit window, so a plain `Window` entity provides the
/// size, focus and cursor position the editor systems read.
fn spawn_stand_in_window(mut commands: Commands, mode: Res<Mode>) {
    commands.spawn((
        Window {
            title: "Dungeon builder / Level editor (headless)".into(),
            resolution: WindowResolution::new(mode.size.x, mode.size.y),
            ..default()
        },
        PrimaryWindow,
        CursorOptions::default(),
    ));
}

fn attach_offscreen_target(
    mut commands: Commands,
    mode: Res<Mode>,
    mut images: ResMut<Assets<Image>>,
    camera: Single<Entity, With<EditorCamera>>,
) {
    let mut image = Image::new_target_texture(
        mode.size.x,
        mode.size.y,
        TextureFormat::Bgra8UnormSrgb,
        None,
    );
    image.texture_descriptor.usage |= TextureUsages::COPY_SRC;
    let handle = images.add(image);
    commands
        .entity(*camera)
        .insert(RenderTarget::Image(handle.clone().into()));
    commands.insert_resource(Offscreen(handle));
}

// ---------------------------------------------------------------------------
// Synthetic input
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
enum Action {
    Key(KeyCode, ButtonState),
    Mouse(MouseButton, ButtonState),
    Cursor(Option<Vec2>),
    Scroll(Vec2),
    Motion(Vec2),
}

/// Actions scheduled by input frame. `frame` counts flushes, so an action
/// queued "now" lands in the next frame's input and a release queued `n`
/// frames later is seen as held for exactly `n` frames.
#[derive(Resource, Default)]
pub(crate) struct InputQueue {
    frame: u32,
    pending: Vec<(u32, Action)>,
}

impl InputQueue {
    fn push(&mut self, delay: u32, action: Action) -> u32 {
        let at = self.frame + 1 + delay;
        self.pending.push((at, action));
        at
    }
}

fn flush_input(
    mut queue: ResMut<InputQueue>,
    mut window: Single<(Entity, &mut Window), With<PrimaryWindow>>,
    mut keys: MessageWriter<KeyboardInput>,
    mut buttons: MessageWriter<MouseButtonInput>,
    mut wheel: MessageWriter<MouseWheel>,
    mut motion: MessageWriter<MouseMotion>,
) {
    queue.frame += 1;
    let now = queue.frame;
    let (entity, window) = &mut *window;
    let mut remaining = Vec::with_capacity(queue.pending.len());
    for (at, action) in std::mem::take(&mut queue.pending) {
        if at > now {
            remaining.push((at, action));
            continue;
        }
        match action {
            Action::Key(key_code, state) => {
                keys.write(KeyboardInput {
                    key_code,
                    logical_key: Key::Unidentified(NativeKey::Unidentified),
                    state,
                    text: None,
                    repeat: false,
                    window: *entity,
                });
            }
            Action::Mouse(button, state) => {
                buttons.write(MouseButtonInput {
                    button,
                    state,
                    window: *entity,
                });
            }
            Action::Cursor(position) => {
                let scale = window.scale_factor() as f64;
                window.set_physical_cursor_position(
                    position
                        .map(|p| bevy::math::DVec2::new(p.x as f64 * scale, p.y as f64 * scale)),
                );
            }
            Action::Scroll(delta) => {
                wheel.write(MouseWheel {
                    unit: MouseScrollUnit::Line,
                    x: delta.x,
                    y: delta.y,
                    window: *entity,
                    phase: TouchPhase::Started,
                });
            }
            Action::Motion(delta) => {
                motion.write(MouseMotion { delta });
            }
        }
    }
    queue.pending = remaining;
}

/// Parse a unit enum variant by name, case-insensitively, through reflection.
fn parse_variant<T: Typed + FromReflect>(name: &str) -> Option<T> {
    let TypeInfo::Enum(info) = T::type_info() else {
        return None;
    };
    let wanted = normalize(name);
    let variant = info.iter().find(|v| normalize(v.name()) == wanted)?;
    T::from_reflect(&DynamicEnum::new(variant.name(), DynamicVariant::Unit))
}

fn parse_key(name: &str) -> Result<KeyCode, BrpError> {
    let alias = match normalize(name).as_str() {
        "esc" => "Escape",
        "ctrl" | "control" => "ControlLeft",
        "shift" => "ShiftLeft",
        "alt" | "option" => "AltLeft",
        "cmd" | "super" | "meta" | "command" => "SuperLeft",
        "del" => "Delete",
        "return" => "Enter",
        "left" => "ArrowLeft",
        "right" => "ArrowRight",
        "up" => "ArrowUp",
        "down" => "ArrowDown",
        single if single.len() == 1 && single.as_bytes()[0].is_ascii_alphabetic() => {
            return parse_variant(&format!("Key{}", single.to_ascii_uppercase()))
                .ok_or_else(|| invalid(format!("Unknown key {name}")));
        }
        digit if digit.len() == 1 && digit.as_bytes()[0].is_ascii_digit() => {
            return parse_variant(&format!("Digit{digit}"))
                .ok_or_else(|| invalid(format!("Unknown key {name}")));
        }
        _ => name,
    };
    parse_variant(alias).ok_or_else(|| {
        invalid(format!(
            "Unknown key {name}; use Bevy KeyCode names such as KeyW, Digit1, F5, Tab, Escape"
        ))
    })
}

fn parse_button(name: &str) -> Result<MouseButton, BrpError> {
    parse_variant(name).ok_or_else(|| invalid(format!("Unknown mouse button {name}")))
}

fn input_cursor(In(params): In<Option<Value>>, mut queue: ResMut<InputQueue>) -> BrpResult {
    let p = params.unwrap_or(json!({}));
    let position = if p.get("clear").and_then(Value::as_bool) == Some(true) {
        None
    } else {
        Some(vec2_param(&p, "x", "y")?)
    };
    let at = queue.push(0, Action::Cursor(position));
    Ok(json!({ "queued": true, "input_frame": at }))
}

fn input_mouse(In(params): In<Option<Value>>, mut queue: ResMut<InputQueue>) -> BrpResult {
    let p = params.unwrap_or(json!({}));
    let button = match p.get("button").and_then(Value::as_str) {
        Some(name) => parse_button(name)?,
        None => MouseButton::Left,
    };
    let frames = u32_param(&p, "frames")?.unwrap_or(1).max(1);
    if p.get("x").is_some() || p.get("y").is_some() {
        let position = vec2_param(&p, "x", "y")?;
        queue.push(0, Action::Cursor(Some(position)));
    }
    let action = p.get("action").and_then(Value::as_str).unwrap_or("click");
    let last = match action {
        "press" => queue.push(0, Action::Mouse(button, ButtonState::Pressed)),
        "release" => queue.push(0, Action::Mouse(button, ButtonState::Released)),
        "click" => {
            queue.push(0, Action::Mouse(button, ButtonState::Pressed));
            queue.push(frames, Action::Mouse(button, ButtonState::Released))
        }
        other => return Err(invalid(format!("Unknown mouse action {other}"))),
    };
    Ok(json!({ "queued": true, "input_frame": last }))
}

fn input_key(In(params): In<Option<Value>>, mut queue: ResMut<InputQueue>) -> BrpResult {
    let p = params.unwrap_or(json!({}));
    let key = parse_key(
        p.get("key")
            .and_then(Value::as_str)
            .ok_or_else(|| invalid("key is required"))?,
    )?;
    let frames = u32_param(&p, "frames")?.unwrap_or(1).max(1);
    let action = p.get("action").and_then(Value::as_str).unwrap_or("tap");
    let last = match action {
        "press" => queue.push(0, Action::Key(key, ButtonState::Pressed)),
        "release" => queue.push(0, Action::Key(key, ButtonState::Released)),
        "tap" => {
            queue.push(0, Action::Key(key, ButtonState::Pressed));
            queue.push(frames, Action::Key(key, ButtonState::Released))
        }
        other => return Err(invalid(format!("Unknown key action {other}"))),
    };
    Ok(json!({ "queued": true, "key": format!("{key:?}"), "input_frame": last }))
}

fn input_scroll(In(params): In<Option<Value>>, mut queue: ResMut<InputQueue>) -> BrpResult {
    let p = params.unwrap_or(json!({}));
    let delta = Vec2::new(
        f32_param(&p, "x")?.unwrap_or(0.),
        f32_param(&p, "y")?.unwrap_or(0.),
    );
    let at = queue.push(0, Action::Scroll(delta));
    Ok(json!({ "queued": true, "input_frame": at }))
}

fn input_motion(In(params): In<Option<Value>>, mut queue: ResMut<InputQueue>) -> BrpResult {
    let p = params.unwrap_or(json!({}));
    let delta = vec2_param(&p, "x", "y")?;
    let at = queue.push(0, Action::Motion(delta));
    Ok(json!({ "queued": true, "input_frame": at }))
}

/// Hold a set of keys for `frames` frames, optionally tapping another key first.
pub(crate) fn hold_keys(queue: &mut InputQueue, keys: &[KeyCode], frames: u32) -> u32 {
    let mut last = queue.frame;
    for key in keys {
        queue.push(0, Action::Key(*key, ButtonState::Pressed));
        last = queue.push(frames.max(1), Action::Key(*key, ButtonState::Released));
    }
    last
}

// ---------------------------------------------------------------------------
// Application methods
// ---------------------------------------------------------------------------

fn info(
    _: In<Option<Value>>,
    mode: Res<Mode>,
    frame: Res<FrameCount>,
    queue: Res<InputQueue>,
    window: Query<&Window, With<PrimaryWindow>>,
) -> BrpResult {
    Ok(json!({
        "headless": mode.headless,
        "size": [mode.size.x, mode.size.y],
        "port": mode.port,
        "frame": frame.0,
        "input_frame": queue.frame,
        "window": window.single().ok().map(window_json),
    }))
}

pub(crate) fn window_json(window: &Window) -> Value {
    json!({
        "width": window.width(),
        "height": window.height(),
        "focused": window.focused,
        "cursor": window.cursor_position().map(|c| [c.x, c.y]),
    })
}

fn frame(_: In<Option<Value>>, frame: Res<FrameCount>, queue: Res<InputQueue>) -> BrpResult {
    Ok(json!({ "frame": frame.0, "input_frame": queue.frame }))
}

fn quit(_: In<Option<Value>>, mut exit: MessageWriter<AppExit>) -> BrpResult {
    exit.write(AppExit::Success);
    Ok(json!({ "quitting": true }))
}

/// Capture the rendered frame to `path` (PNG, JPEG, BMP or TGA by extension).
/// The file is written under a temporary name and renamed when complete, so a
/// client can wait for `path` to appear.
fn screenshot(
    In(params): In<Option<Value>>,
    mut commands: Commands,
    offscreen: Option<Res<Offscreen>>,
    frame: Res<FrameCount>,
) -> BrpResult {
    let p = params.unwrap_or(json!({}));
    let path = p
        .get("path")
        .and_then(Value::as_str)
        .ok_or_else(|| invalid("path is required"))?;
    let mut path = PathBuf::from(path);
    if !path.is_absolute() {
        path = std::env::current_dir()
            .map_err(|e| internal(format!("Cannot resolve path: {e}")))?
            .join(path);
    }
    let extension = path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .ok_or_else(|| invalid("path needs an image extension such as .png"))?;
    if !["png", "jpg", "jpeg", "bmp", "tga"].contains(&extension.as_str()) {
        return Err(invalid("path must end in .png, .jpg, .jpeg, .bmp or .tga"));
    }
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| invalid("path needs a file name"))?;
    let partial = path.with_file_name(format!(".{name}.partial.{extension}"));
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| internal(format!("Cannot create {}: {e}", parent.display())))?;
    }
    let target = match offscreen {
        Some(image) => Screenshot::image(image.0.clone()),
        None => Screenshot::primary_window(),
    };
    let final_path = path.clone();
    commands
        .spawn(target)
        .observe(move |captured: On<ScreenshotCaptured>| {
            let mut save = save_to_disk(&partial);
            save(captured);
            if partial.exists()
                && let Err(error) = std::fs::rename(&partial, &final_path)
            {
                error!("Cannot move screenshot into place: {error}");
            }
        });
    Ok(json!({ "path": path, "frame": frame.0 }))
}

// ---------------------------------------------------------------------------
// Parameter helpers shared with `methods`
// ---------------------------------------------------------------------------

pub(crate) fn invalid(message: impl Into<String>) -> BrpError {
    BrpError {
        code: error_codes::INVALID_PARAMS,
        message: message.into(),
        data: None,
    }
}

pub(crate) fn rejected(message: impl Into<String>) -> BrpError {
    BrpError {
        code: REJECTED,
        message: message.into(),
        data: None,
    }
}

pub(crate) fn internal(message: impl Into<String>) -> BrpError {
    BrpError {
        code: error_codes::INTERNAL_ERROR,
        message: message.into(),
        data: None,
    }
}

pub(crate) use crate::pack::normalize;

pub(crate) fn f32_param(p: &Value, key: &str) -> Result<Option<f32>, BrpError> {
    match p.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => v
            .as_f64()
            .map(|f| Some(f as f32))
            .ok_or_else(|| invalid(format!("{key} must be a number"))),
    }
}

pub(crate) fn i32_param(p: &Value, key: &str) -> Result<Option<i32>, BrpError> {
    match p.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => v
            .as_i64()
            .and_then(|i| i32::try_from(i).ok())
            .map(Some)
            .ok_or_else(|| invalid(format!("{key} must be an integer"))),
    }
}

pub(crate) fn u32_param(p: &Value, key: &str) -> Result<Option<u32>, BrpError> {
    match p.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => v
            .as_u64()
            .and_then(|i| u32::try_from(i).ok())
            .map(Some)
            .ok_or_else(|| invalid(format!("{key} must be a non-negative integer"))),
    }
}

pub(crate) fn vec2_param(p: &Value, x: &str, y: &str) -> Result<Vec2, BrpError> {
    Ok(Vec2::new(
        f32_param(p, x)?.ok_or_else(|| invalid(format!("{x} is required")))?,
        f32_param(p, y)?.ok_or_else(|| invalid(format!("{y} is required")))?,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn options_parse_flags_and_reject_bad_sizes() {
        fn args(s: &str) -> Vec<String> {
            s.split_whitespace().map(str::to_owned).collect()
        }
        assert_eq!(Options::parse(args("")).unwrap(), Options::default());
        let parsed = Options::parse(args("--headless --size 800x600 --port 9000")).unwrap();
        assert!(parsed.headless);
        assert_eq!(parsed.size, UVec2::new(800, 600));
        assert_eq!(parsed.port, Some(9000));
        assert_eq!(Options::parse(args("--no-remote")).unwrap().port, None);
        assert!(Options::parse(args("--size 0x10")).is_err());
        assert!(Options::parse(args("--bogus")).is_err());
        assert_eq!(
            Options::parse(args("--pack x.ron")).unwrap().pack,
            Some(PathBuf::from("x.ron"))
        );
        assert!(Options::parse(args("--pack")).is_err());
    }

    #[test]
    fn keys_and_buttons_parse_by_name_and_alias() {
        assert_eq!(parse_key("KeyW").unwrap(), KeyCode::KeyW);
        assert_eq!(parse_key("w").unwrap(), KeyCode::KeyW);
        assert_eq!(parse_key("5").unwrap(), KeyCode::Digit5);
        assert_eq!(parse_key("esc").unwrap(), KeyCode::Escape);
        assert_eq!(parse_key("f5").unwrap(), KeyCode::F5);
        assert_eq!(parse_key("tab").unwrap(), KeyCode::Tab);
        assert_eq!(parse_key("ctrl").unwrap(), KeyCode::ControlLeft);
        assert!(parse_key("nonsense").is_err());
        assert_eq!(parse_button("right").unwrap(), MouseButton::Right);
        assert_eq!(parse_button("Left").unwrap(), MouseButton::Left);
    }

    #[test]
    fn queued_input_is_delivered_on_later_frames_in_order() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, bevy::input::InputPlugin));
        app.init_resource::<InputQueue>();
        app.add_systems(PreUpdate, flush_input.before(InputSystems));
        app.world_mut()
            .spawn((Window::default(), PrimaryWindow, CursorOptions::default()));
        app.update();
        {
            let mut queue = app.world_mut().resource_mut::<InputQueue>();
            queue.push(0, Action::Cursor(Some(Vec2::new(10., 20.))));
            queue.push(0, Action::Key(KeyCode::F5, ButtonState::Pressed));
            queue.push(2, Action::Key(KeyCode::F5, ButtonState::Released));
            queue.push(0, Action::Mouse(MouseButton::Left, ButtonState::Pressed));
            queue.push(1, Action::Mouse(MouseButton::Left, ButtonState::Released));
        }
        app.update();
        let keys = app.world().resource::<ButtonInput<KeyCode>>();
        assert!(keys.just_pressed(KeyCode::F5));
        assert!(
            app.world()
                .resource::<ButtonInput<MouseButton>>()
                .just_pressed(MouseButton::Left)
        );
        let mut windows = app.world_mut().query::<&Window>();
        assert_eq!(
            windows.single(app.world()).unwrap().cursor_position(),
            Some(Vec2::new(10., 20.))
        );
        app.update();
        let keys = app.world().resource::<ButtonInput<KeyCode>>();
        assert!(keys.pressed(KeyCode::F5) && !keys.just_pressed(KeyCode::F5));
        assert!(
            app.world()
                .resource::<ButtonInput<MouseButton>>()
                .just_released(MouseButton::Left)
        );
        app.update();
        assert!(
            app.world()
                .resource::<ButtonInput<KeyCode>>()
                .just_released(KeyCode::F5)
        );
        assert!(app.world().resource::<InputQueue>().pending.is_empty());
    }
}
