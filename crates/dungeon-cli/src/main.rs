//! Command line client for the dungeon editor's remote protocol.
//!
//! Every subcommand maps onto one `editor.*`, `view.*`, `play.*`, `input.*` or
//! `app.*` JSON-RPC method served by the game (see `crates/game/src/remote`),
//! so an agent or a script can build a level, poke the UI and grab screenshots
//! while a person watches or edits in the same window.
use clap::{Args, CommandFactory, FromArgMatches, Parser, Subcommand};
use serde_json::{Value, json};
use std::{
    path::{Path, PathBuf},
    process::ExitCode,
    thread::sleep,
    time::{Duration, Instant},
};

const CONVENTIONS: &str = "\
Coordinates:
  Cells are integer [X Z] tiles of tile_size world units on the current floor.
  Cell (x, z) is centred at world (tile_size*x, y, tile_size*z). Floors are
  floor_step units apart: --height 0, floor_step, 2*floor_step... or
  `height --level N`. Prop positions are world units (floats) on the floor.
  tile_size and floor_step come from the asset pack; see `dungeon-cli catalog`.
  Sides: 0/north = -Z, 1/east = +X, 2/south = +Z, 3/west = -X.
  Rotations are quarter turns 0-3 (90, 180, 270 also accepted).

Output is JSON on stdout. Failures print {\"error\": ...} on stderr and exit 1.
Run `dungeon-cli catalog` for prop kinds and wall, floor and stair styles.";

#[derive(Parser)]
#[command(
    name = "dungeon-cli",
    version,
    about = "Drive a running dungeon editor over the Bevy Remote Protocol",
    after_long_help = CONVENTIONS
)]
struct Cli {
    /// Remote protocol URL of the running game
    #[arg(
        long,
        global = true,
        env = "DUNGEON_REMOTE_URL",
        default_value = "http://127.0.0.1:15702"
    )]
    url: String,
    /// Floor elevation (multiple of floor_step, see `dungeon-cli catalog`) for cell arguments; defaults to the editor's current floor
    #[arg(long, global = true)]
    height: Option<i32>,
    /// Print results as a single line of JSON
    #[arg(long, global = true)]
    compact: bool,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Full state: level, selection, camera, playtest and window
    State {
        /// Print only one section: editor, selection, view, playtest or window
        #[arg(long)]
        section: Option<String>,
    },
    /// Prop kinds, wall, floor and stair styles, and coordinate conventions
    Catalog,
    /// Create or remove rectangular room floor
    Room {
        #[command(subcommand)]
        action: RoomCmd,
    },
    /// Add, remove, rotate or restyle a stair to the floor above
    Stairs {
        #[command(subcommand)]
        action: StairsCmd,
    },
    /// Set or clear the playtest spawn point
    Spawn {
        #[command(subcommand)]
        action: SpawnCmd,
    },
    /// Paint a floor style onto room cells (see `dungeon-cli catalog`; e.g. Dirt in the bundled KayKit pack)
    Floor {
        /// Floor style name or index
        style: String,
        #[command(flatten)]
        rect: Rect,
    },
    /// Give room cells a ceiling style, or none (see `dungeon-cli catalog`; the bundled KayKit pack has none)
    Ceiling {
        /// Ceiling style name or index, or none
        style: String,
        #[command(flatten)]
        rect: Rect,
    },
    /// Cut a diagonal corner off a room cell (ne/se/sw/nw/none; omit to cycle)
    Corner {
        /// Cell x
        x: i32,
        /// Cell z
        z: i32,
        /// ne (+X/-Z), se (+X/+Z), sw (-X/+Z), nw (-X/-Z) or none; omit to cycle to the next allowed corner
        corner: Option<String>,
        /// Cycle backwards
        #[arg(long)]
        left: bool,
    },
    /// Replace one wall section with a style (see `dungeon-cli catalog`; e.g. Door in the bundled KayKit pack)
    Wall {
        /// Cell x next to the wall
        x: i32,
        /// Cell z next to the wall
        z: i32,
        /// Which side of the cell: 0-3 or north/east/south/west
        side: String,
        /// Wall style name or index; Plain restores the original wall
        style: String,
    },
    /// Place, move, rotate, remove or check props
    Prop {
        #[command(subcommand)]
        action: PropCmd,
    },
    /// Make, list and place reusable prefabs of rooms, walls, floors, stairs and props
    Prefab {
        #[command(subcommand)]
        action: PrefabCmd,
    },
    /// Work on a placed prefab copy: edit its prefab, revert or apply its local overrides, move, unpack or remove it
    Instance {
        #[command(subcommand)]
        action: InstanceCmd,
    },
    /// Undo the last edit (or several)
    Undo {
        /// Number of steps to undo
        #[arg(default_value_t = 1)]
        steps: u32,
    },
    /// Switch the floor being edited, like the 1-9 keys
    Height {
        /// Elevation in world units (multiple of floor_step, see `dungeon-cli catalog`)
        height: Option<i32>,
        /// Floor number 1-9 instead of an elevation
        #[arg(long, conflicts_with = "height")]
        level: Option<i32>,
    },
    /// Show every floor instead of only the current one and below, like the H key
    ShowAll {
        /// on or off; omit to toggle
        state: Option<OnOff>,
    },
    /// Use one of the pack's lighting presets for this level (see `dungeon-cli catalog`), or default
    Lighting {
        /// Preset name, or default for the pack's own lighting
        preset: String,
    },
    /// Show ceilings in the orbit camera too, like the V key (the free camera and playtest always show them)
    ShowCeilings {
        /// on or off; omit to toggle
        state: Option<OnOff>,
    },
    /// Select floor cells, a wall or a prop so the inspector panels show, like clicking
    Select {
        #[command(subcommand)]
        target: SelectCmd,
    },
    /// Export, import or clear the whole level
    Level {
        #[command(subcommand)]
        action: LevelCmd,
    },
    /// Editor camera: get, set or reset
    View {
        #[command(subcommand)]
        action: ViewCmd,
    },
    /// First-person playtest controls
    Play {
        #[command(subcommand)]
        action: PlayCmd,
    },
    /// Inject cursor, mouse and keyboard input to exercise the real UI
    Input {
        #[command(subcommand)]
        action: InputCmd,
    },
    /// Current frame number
    Frame,
    /// Block until the game has rendered N more frames
    Wait {
        frames: u32,
        /// Give up after this many seconds
        #[arg(long, default_value_t = 10.)]
        timeout: f64,
    },
    /// Save a screenshot of the editor view (PNG, JPEG, BMP or TGA by extension)
    Screenshot {
        /// Output file; relative paths are resolved against the current directory
        path: PathBuf,
        /// Frames to wait before capturing so models have loaded
        #[arg(long, default_value_t = 6)]
        after: u32,
        /// Give up after this many seconds
        #[arg(long, default_value_t = 15.)]
        timeout: f64,
        /// Hide the grid, gizmos and help text while capturing
        #[arg(long)]
        clean: bool,
    },
    /// Show or hide the editor overlays (grid, gizmos, help text); omit to toggle
    Overlays { state: Option<OnOff> },
    /// Ask the game to exit
    Quit,
    /// Call any remote method directly, including Bevy's built-in world.* methods
    Raw {
        /// Method name, for example editor.state or world.query
        method: String,
        /// Parameters as a JSON object
        params: Option<String>,
    },
}

#[derive(Args)]
struct Rect {
    /// Cell x of one corner
    x0: i32,
    /// Cell z of one corner
    z0: i32,
    /// Cell x of the opposite corner (defaults to x0)
    x1: Option<i32>,
    /// Cell z of the opposite corner (defaults to z0)
    z1: Option<i32>,
}

impl Rect {
    fn params(&self, height: Option<i32>) -> Result<Value, String> {
        if self.x1.is_some() != self.z1.is_some() {
            return Err("give both X1 and Z1 for a rectangle, or neither for one cell".into());
        }
        let mut p = json!({
            "start": [self.x0, self.z0],
            "end": [self.x1.unwrap_or(self.x0), self.z1.unwrap_or(self.z0)],
        });
        with_height(&mut p, height);
        Ok(p)
    }
}

#[derive(Subcommand)]
enum RoomCmd {
    /// Create room floor over a rectangle of empty cells
    Create {
        #[command(flatten)]
        rect: Rect,
    },
    /// Remove room floor inside a rectangle
    Remove {
        #[command(flatten)]
        rect: Rect,
    },
}

#[derive(Subcommand)]
enum StairsCmd {
    /// Turn a room tile into stairs rising to the floor above (the tile is the
    /// stair's high end; longer styles also cover the tiles behind it)
    Add {
        x: i32,
        z: i32,
        /// Direction of ascent in quarter turns (0 = toward -Z)
        #[arg(long, default_value_t = 0)]
        rotation: i32,
        /// Stair style name or index (see `dungeon-cli catalog`, e.g. Wide or Long in the bundled KayKit pack); defaults to the first style
        #[arg(long)]
        style: Option<String>,
    },
    /// Change the style of the stairs on a tile, keeping their base and rotation
    Style {
        x: i32,
        z: i32,
        /// Stair style name or index (see `dungeon-cli catalog`)
        style: String,
    },
    /// Turn stairs back into floor
    Remove { x: i32, z: i32 },
    /// Rotate stairs (defaults to one quarter turn right)
    Rotate {
        x: i32,
        z: i32,
        #[arg(long, conflicts_with_all = ["right", "to"])]
        left: bool,
        #[arg(long)]
        right: bool,
        /// Absolute rotation in quarter turns
        #[arg(long, conflicts_with = "right")]
        to: Option<i32>,
    },
}

#[derive(Subcommand)]
enum PrefabCmd {
    /// Prefabs, their instances and each instance's local overrides
    List,
    /// Make a prefab from the rooms touching a rectangle; they become its first instance
    Create {
        #[command(flatten)]
        rect: Rect,
        /// Prefab name (defaults to "Prefab N")
        #[arg(long)]
        name: Option<String>,
    },
    /// Place a copy with its origin (the first copy's lowest x and z cell) at a cell
    Place {
        /// Prefab id or name
        prefab: String,
        x: i32,
        z: i32,
        /// Quarter turns (each maps +X to -Z)
        #[arg(long, default_value_t = 0)]
        rotation: i32,
    },
    /// Dry run of place: the cells a copy would cover and why it would not fit
    Check {
        prefab: String,
        x: i32,
        z: i32,
        #[arg(long, default_value_t = 0)]
        rotation: i32,
    },
    /// Start placing a prefab with the mouse, as clicking it in the panel does; omit to stop
    Pick {
        prefab: Option<String>,
        #[arg(long, default_value_t = 0)]
        rotation: i32,
    },
    Rename {
        prefab: String,
        name: String,
    },
    /// Delete a prefab that has no instances
    Delete {
        prefab: String,
    },
}

/// An instance, by a cell it covers or by id.
#[derive(Args)]
struct InstanceTarget {
    /// Cell x of any cell of the instance
    x: Option<i32>,
    /// Cell z of any cell of the instance
    z: Option<i32>,
    /// Instance id instead of a cell
    #[arg(long, conflicts_with_all = ["x", "z"])]
    id: Option<u32>,
}

/// Which overrides to revert or apply; none means all of the instance's.
#[derive(Args)]
struct OverrideFilter {
    /// Only the override of this wall
    #[arg(long, num_args = 3, value_names = ["X", "Z", "SIDE"], allow_negative_numbers = true)]
    wall: Option<Vec<String>>,
    /// Only the overrides of this cell: its room cell, floor and stairs
    #[arg(long, num_args = 2, value_names = ["X", "Z"], allow_negative_numbers = true)]
    floor: Option<Vec<i32>>,
    /// Only the override of this prop index
    #[arg(long)]
    prop: Option<u32>,
}

#[derive(Subcommand)]
enum InstanceCmd {
    /// Open the instance's prefab: edits to this copy then change every copy
    Edit {
        #[command(flatten)]
        target: InstanceTarget,
    },
    /// Stop editing the prefab; edits to copies are local overrides again
    Done,
    /// Drop local overrides so the copy matches its prefab again
    Revert {
        #[command(flatten)]
        target: InstanceTarget,
        #[command(flatten)]
        only: OverrideFilter,
    },
    /// Move local overrides into the prefab, so every copy gets them
    Apply {
        #[command(flatten)]
        target: InstanceTarget,
        #[command(flatten)]
        only: OverrideFilter,
    },
    /// Move or turn a copy, overrides and all
    Move {
        #[command(flatten)]
        target: InstanceTarget,
        /// New origin cell
        #[arg(long, num_args = 2, value_names = ["X", "Z"], allow_negative_numbers = true)]
        to: Option<Vec<i32>>,
        /// New quarter turns
        #[arg(long)]
        rotation: Option<i32>,
    },
    /// Turn a copy into the level's own content, cut loose from its prefab
    Unpack {
        #[command(flatten)]
        target: InstanceTarget,
    },
    /// Remove a copy
    Remove {
        #[command(flatten)]
        target: InstanceTarget,
    },
}

impl InstanceTarget {
    fn params(&self, height: Option<i32>) -> Result<Value, String> {
        let mut p = match (self.id, self.x, self.z) {
            (Some(id), _, _) => json!({ "instance": id }),
            (None, Some(x), Some(z)) => json!({ "cell": [x, z] }),
            (None, None, None) => json!({}),
            _ => return Err("give both X and Z of a cell of the instance, or --id".into()),
        };
        with_height(&mut p, height);
        Ok(p)
    }
}

impl OverrideFilter {
    fn merge_into(&self, p: &mut Value) {
        if let Some(wall) = &self.wall {
            let side = &wall[2];
            p["wall"] = json!({
                "cell": [wall[0].parse::<i32>().unwrap_or(0), wall[1].parse::<i32>().unwrap_or(0)],
                "side": side.parse::<u8>().map_or(json!(side), Value::from),
            });
        }
        if let Some(floor) = &self.floor {
            p["floor"] = json!(floor);
        }
        if let Some(prop) = self.prop {
            p["prop"] = json!(prop);
        }
    }
}

#[derive(Subcommand)]
enum SpawnCmd {
    /// Put the spawn point on a safe room tile
    Set { x: i32, z: i32 },
    /// Remove the spawn point
    Clear,
}

#[derive(Subcommand)]
enum PropCmd {
    /// Place a new prop at a world position on the current floor
    Place {
        /// Prop kind name or index (see `dungeon-cli catalog`; e.g. chest in the bundled KayKit pack)
        kind: String,
        x: f32,
        z: f32,
        /// Quarter turns about Y; fractions turn freely (0.5 is 45 degrees)
        #[arg(long, default_value_t = 0., allow_negative_numbers = true)]
        rotation: f32,
        /// Rotation in degrees instead of quarter turns
        #[arg(long, conflicts_with = "rotation", allow_negative_numbers = true)]
        degrees: Option<f32>,
        /// Uniform scale relative to the model (default 1)
        #[arg(long)]
        scale: Option<f32>,
        /// Stand on top of the prop with this index instead of on the floor
        #[arg(long)]
        on: Option<usize>,
        /// Place freely: may run into walls and other props
        #[arg(long)]
        free: bool,
    },
    /// Hang a wall-mounted prop (banner, torch, shelf...) on the wall beside a cell
    Mount {
        kind: String,
        /// Cell x beside the wall
        x: i32,
        /// Cell z beside the wall
        z: i32,
        /// Which side of the cell: 0-3 or north/east/south/west
        side: String,
        /// Offset along the wall section from its centre, in world units
        #[arg(long, default_value_t = 0.)]
        along: f32,
    },
    /// Move an existing prop (by index) to a new position
    Move {
        index: usize,
        x: f32,
        z: f32,
        /// New rotation in quarter turns; keeps the current one if omitted
        #[arg(long)]
        rotation: Option<i32>,
        /// Stand on top of the prop with this index instead of on the floor
        #[arg(long)]
        on: Option<usize>,
        /// For wall props: treat X Z as a cell and rehang on this side of it
        #[arg(long)]
        side: Option<String>,
        /// With --side: offset along the wall section from its centre
        #[arg(long, default_value_t = 0.)]
        along: f32,
    },
    /// Rotate an existing prop (defaults to one quarter turn right)
    Rotate {
        index: usize,
        #[arg(long, conflicts_with_all = ["right", "to"])]
        left: bool,
        #[arg(long)]
        right: bool,
        #[arg(long, conflicts_with = "right")]
        to: Option<i32>,
    },
    /// Remove a prop by index
    Remove { index: usize },
    /// Dry run: report whether a placement would be accepted and why not
    Check {
        kind: String,
        x: f32,
        z: f32,
        #[arg(long, default_value_t = 0)]
        rotation: i32,
        /// Ignore this existing prop index, as when moving it
        #[arg(long)]
        ignore: Option<usize>,
    },
    /// Arm free placement of a kind, like choosing a gallery card
    Pick {
        kind: String,
        #[arg(long, default_value_t = 0)]
        rotation: i32,
    },
    /// Cancel placement or prop selection
    Cancel,
}

#[derive(Clone, Copy, clap::ValueEnum)]
enum OnOff {
    On,
    Off,
}

#[derive(Subcommand)]
enum SelectCmd {
    /// Select a rectangle of floor cells
    Floor {
        #[command(flatten)]
        rect: Rect,
    },
    /// Select a wall section
    Wall { x: i32, z: i32, side: String },
    /// Select a prop by index
    Prop { index: usize },
    /// Clear every selection
    None,
}

#[derive(Subcommand)]
enum LevelCmd {
    /// Write the level as JSON to a file or stdout
    Export { file: Option<PathBuf> },
    /// Replace the level with JSON from a file (undoable)
    Import { file: PathBuf },
    /// Remove everything (undoable)
    Clear,
}

#[derive(Subcommand)]
enum ViewCmd {
    /// Camera target, yaw and distance
    Get,
    /// Orbit camera: change target, yaw (radians) and/or distance. Free camera:
    /// give --position with --yaw/--pitch or --look-at; --orbit returns to the orbit
    Set {
        #[arg(long, num_args = 3, value_names = ["X", "Y", "Z"])]
        target: Option<Vec<f32>>,
        #[arg(long)]
        yaw: Option<f32>,
        #[arg(long)]
        distance: Option<f32>,
        /// Free camera position in world units (like the F key)
        #[arg(long, num_args = 3, value_names = ["X", "Y", "Z"])]
        position: Option<Vec<f32>>,
        /// Free camera pitch in radians (negative looks down)
        #[arg(long)]
        pitch: Option<f32>,
        /// Point the free camera at this world position
        #[arg(long, num_args = 3, value_names = ["X", "Y", "Z"])]
        look_at: Option<Vec<f32>>,
        /// Free camera vertical field of view in degrees (default 45; small = long lens)
        #[arg(long)]
        fov: Option<f32>,
        /// Leave free camera mode
        #[arg(long)]
        orbit: bool,
    },
    /// Back to the default view, like the Home key
    Reset,
}

#[derive(Subcommand)]
enum PlayCmd {
    /// Enter first-person playtest from the spawn point, like F5
    Start,
    /// Return to the editor, like Escape
    Stop,
    /// Character position and view
    State,
    /// Set the view direction in radians
    Look {
        #[arg(long)]
        yaw: Option<f32>,
        #[arg(long)]
        pitch: Option<f32>,
        /// Add to the current direction instead of replacing it
        #[arg(long)]
        relative: bool,
    },
    /// Hold movement keys for a number of frames
    Move {
        /// forward, back, left, right (several allowed)
        #[arg(default_value = "forward")]
        direction: Vec<String>,
        #[arg(long, default_value_t = 30)]
        frames: u32,
        #[arg(long)]
        sprint: bool,
        #[arg(long)]
        jump: bool,
    },
    /// Jump, like Space
    Jump,
    /// Teleport back to the spawn point, like R
    Respawn,
    /// Open or close the door in front of the character, like E
    Interact,
}

#[derive(Subcommand)]
enum InputCmd {
    /// Move the cursor to window coordinates (moves the real mouse in windowed mode)
    Cursor { x: f32, y: f32 },
    /// Click at window coordinates
    Click {
        x: f32,
        y: f32,
        #[arg(long, default_value = "left")]
        button: String,
        /// Frames to hold the button
        #[arg(long, default_value_t = 1)]
        frames: u32,
    },
    /// Press or release a mouse button where the cursor is
    Mouse {
        /// press or release
        action: String,
        #[arg(long, default_value = "left")]
        button: String,
    },
    /// Tap a key (Bevy KeyCode names or short forms: w, 5, tab, esc, f5, ctrl)
    Key {
        key: String,
        /// Press without releasing
        #[arg(long, conflicts_with = "release")]
        hold: bool,
        /// Release a key pressed earlier
        #[arg(long)]
        release: bool,
        /// Frames to hold a tapped key
        #[arg(long, default_value_t = 1)]
        frames: u32,
    },
    /// Scroll the mouse wheel (positive zooms in)
    Scroll {
        y: f32,
        #[arg(long, default_value_t = 0.)]
        x: f32,
    },
    /// Relative mouse motion, used for looking around in playtest
    Motion { x: f32, y: f32 },
}

fn with_height(p: &mut Value, height: Option<i32>) {
    if let (Some(h), Some(map)) = (height, p.as_object_mut()) {
        map.insert("height".into(), json!(h));
    }
}

fn turn(left: bool, to: Option<i32>) -> Value {
    match to {
        Some(rotation) => json!({ "rotation": rotation }),
        None if left => json!({ "direction": "left" }),
        None => json!({ "direction": "right" }),
    }
}

enum Failure {
    Usage(String),
    Transport(String),
    Rpc(Value),
    Timeout(String),
}

impl From<String> for Failure {
    fn from(message: String) -> Self {
        Failure::Usage(message)
    }
}

struct Client {
    url: String,
    agent: ureq::Agent,
}

impl Client {
    fn new(url: &str) -> Self {
        let config = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(10)))
            .http_status_as_error(false)
            .build();
        Self {
            url: url.to_owned(),
            agent: config.new_agent(),
        }
    }

    fn call(&self, method: &str, params: Value) -> Result<Value, Failure> {
        let mut request = json!({ "jsonrpc": "2.0", "id": 1, "method": method });
        if !params.is_null() {
            request["params"] = params;
        }
        let mut response = self
            .agent
            .post(&self.url)
            .send_json(&request)
            .map_err(|e| {
                Failure::Transport(format!(
                    "Cannot reach the game at {}: {e}. Start it with `cargo run` (remote protocol on by default) or `cargo run -- --headless`.",
                    self.url
                ))
            })?;
        let body: Value = response
            .body_mut()
            .read_json()
            .map_err(|e| Failure::Transport(format!("Bad response from {}: {e}", self.url)))?;
        if let Some(error) = body.get("error") {
            return Err(Failure::Rpc(error.clone()));
        }
        Ok(body.get("result").cloned().unwrap_or(Value::Null))
    }

    fn frame(&self) -> Result<u32, Failure> {
        let frame = self.call("app.frame", Value::Null)?;
        frame["frame"]
            .as_u64()
            .map(|f| f as u32)
            .ok_or_else(|| Failure::Transport("app.frame returned no frame".into()))
    }

    fn wait_frames(&self, frames: u32, timeout: f64) -> Result<Value, Failure> {
        let start = self.frame()?;
        let target = start.wrapping_add(frames);
        let deadline = Instant::now() + Duration::from_secs_f64(timeout);
        loop {
            let now = self.frame()?;
            if now.wrapping_sub(start) >= frames {
                return Ok(json!({ "frame": now, "waited": now.wrapping_sub(start) }));
            }
            if Instant::now() > deadline {
                return Err(Failure::Timeout(format!(
                    "Game is at frame {now}, still waiting for frame {target}; is it rendering?"
                )));
            }
            sleep(Duration::from_millis(8));
        }
    }

    fn screenshot(&self, path: &Path, after: u32, timeout: f64) -> Result<Value, Failure> {
        let path = if path.is_absolute() {
            path.to_path_buf()
        } else {
            std::env::current_dir()
                .map_err(|e| Failure::Usage(format!("Cannot resolve path: {e}")))?
                .join(path)
        };
        if after > 0 {
            self.wait_frames(after, timeout)?;
        }
        if path.exists() {
            std::fs::remove_file(&path)
                .map_err(|e| Failure::Usage(format!("Cannot replace {}: {e}", path.display())))?;
        }
        let queued = self.call("app.screenshot", json!({ "path": path }))?;
        let deadline = Instant::now() + Duration::from_secs_f64(timeout);
        loop {
            if let Ok(metadata) = std::fs::metadata(&path) {
                return Ok(json!({
                    "path": path,
                    "bytes": metadata.len(),
                    "frame": queued["frame"],
                }));
            }
            if Instant::now() > deadline {
                return Err(Failure::Timeout(format!(
                    "Screenshot {} did not appear; check the game log for render errors",
                    path.display()
                )));
            }
            sleep(Duration::from_millis(16));
        }
    }
}

fn run(cli: Cli) -> Result<Value, Failure> {
    let client = Client::new(&cli.url);
    let height = cli.height;
    let cell = |x: i32, z: i32| {
        let mut p = json!({ "cell": [x, z] });
        with_height(&mut p, height);
        p
    };
    let edge = |x: i32, z: i32, side: &str| {
        let mut p =
            json!({ "cell": [x, z], "side": side.parse::<u8>().map_or(json!(side), Value::from) });
        with_height(&mut p, height);
        p
    };
    match cli.command {
        Command::State { section } => {
            let state = client.call("editor.state", Value::Null)?;
            match section {
                None => Ok(state),
                Some(name) => state.get(&name).cloned().ok_or_else(|| {
                    Failure::Usage(format!(
                        "No section {name}; use editor, selection, view, playtest or window"
                    ))
                }),
            }
        }
        Command::Catalog => client.call("editor.catalog", Value::Null),
        Command::Room { action } => match action {
            RoomCmd::Create { rect } => client.call("editor.room.create", rect.params(height)?),
            RoomCmd::Remove { rect } => client.call("editor.room.remove", rect.params(height)?),
        },
        Command::Stairs { action } => match action {
            StairsCmd::Add {
                x,
                z,
                rotation,
                style,
            } => {
                let mut p = cell(x, z);
                p["rotation"] = json!(rotation);
                if let Some(style) = style {
                    p["style"] = style_value(&style);
                }
                client.call("editor.stairs.add", p)
            }
            StairsCmd::Style { x, z, style } => {
                let mut p = cell(x, z);
                p["style"] = style_value(&style);
                client.call("editor.stairs.style", p)
            }
            StairsCmd::Remove { x, z } => client.call("editor.stairs.remove", cell(x, z)),
            StairsCmd::Rotate { x, z, left, to, .. } => {
                let mut p = cell(x, z);
                merge(&mut p, turn(left, to));
                client.call("editor.stairs.rotate", p)
            }
        },
        Command::Prefab { action } => match action {
            PrefabCmd::List => client.call("editor.prefab.list", Value::Null),
            PrefabCmd::Create { rect, name } => {
                let mut p = rect.params(height)?;
                if let Some(name) = name {
                    p["name"] = json!(name);
                }
                client.call("editor.prefab.create", p)
            }
            PrefabCmd::Place {
                prefab,
                x,
                z,
                rotation,
            } => {
                let mut p = cell(x, z);
                p["prefab"] = style_value(&prefab);
                p["rotation"] = json!(rotation);
                client.call("editor.prefab.place", p)
            }
            PrefabCmd::Check {
                prefab,
                x,
                z,
                rotation,
            } => {
                let mut p = cell(x, z);
                p["prefab"] = style_value(&prefab);
                p["rotation"] = json!(rotation);
                client.call("editor.prefab.check", p)
            }
            PrefabCmd::Pick { prefab, rotation } => client.call(
                "editor.prefab.pick",
                json!({ "prefab": prefab.as_deref().map(style_value), "rotation": rotation }),
            ),
            PrefabCmd::Rename { prefab, name } => client.call(
                "editor.prefab.rename",
                json!({ "prefab": style_value(&prefab), "name": name }),
            ),
            PrefabCmd::Delete { prefab } => client.call(
                "editor.prefab.delete",
                json!({ "prefab": style_value(&prefab) }),
            ),
        },
        Command::Instance { action } => match action {
            InstanceCmd::Edit { target } => {
                client.call("editor.instance.edit", target.params(height)?)
            }
            InstanceCmd::Done => client.call("editor.instance.done", Value::Null),
            InstanceCmd::Revert { target, only } => {
                let mut p = target.params(height)?;
                only.merge_into(&mut p);
                client.call("editor.instance.revert", p)
            }
            InstanceCmd::Apply { target, only } => {
                let mut p = target.params(height)?;
                only.merge_into(&mut p);
                client.call("editor.instance.apply", p)
            }
            InstanceCmd::Move {
                target,
                to,
                rotation,
            } => {
                let mut p = target.params(height)?;
                if let Some(to) = to {
                    p["to"] = json!(to);
                }
                if let Some(rotation) = rotation {
                    p["rotation"] = json!(rotation);
                }
                client.call("editor.instance.move", p)
            }
            InstanceCmd::Unpack { target } => {
                client.call("editor.instance.unpack", target.params(height)?)
            }
            InstanceCmd::Remove { target } => {
                client.call("editor.instance.remove", target.params(height)?)
            }
        },
        Command::Spawn { action } => match action {
            SpawnCmd::Set { x, z } => client.call("editor.spawn.set", cell(x, z)),
            SpawnCmd::Clear => client.call("editor.spawn.clear", Value::Null),
        },
        Command::Floor { style, rect } => {
            let mut p = rect.params(height)?;
            p["style"] = style_value(&style);
            client.call("editor.floor.paint", p)
        }
        Command::Ceiling { style, rect } => {
            let mut p = rect.params(height)?;
            p["style"] = style_value(&style);
            client.call("editor.ceiling.paint", p)
        }
        Command::Corner { x, z, corner, left } => {
            let mut p = cell(x, z);
            if let Some(corner) = corner {
                p["corner"] = corner.parse::<u8>().map_or(json!(corner), Value::from);
            }
            if left {
                p["direction"] = json!("left");
            }
            client.call("editor.floor.corner", p)
        }
        Command::Wall { x, z, side, style } => {
            let mut p = edge(x, z, &side);
            p["style"] = style_value(&style);
            client.call("editor.wall.set", p)
        }
        Command::Prop { action } => match action {
            PropCmd::Place {
                kind,
                x,
                z,
                rotation,
                degrees,
                scale,
                on,
                free,
            } => {
                let mut p = json!({ "kind": style_value(&kind), "position": [x, z], "on": on, "scale": scale, "free": free.then_some(true) });
                match degrees {
                    Some(degrees) => p["rotation_degrees"] = json!(degrees),
                    None => p["rotation"] = json!(rotation.rem_euclid(4.)),
                }
                with_height(&mut p, height);
                client.call("editor.prop.place", p)
            }
            PropCmd::Mount {
                kind,
                x,
                z,
                side,
                along,
            } => {
                let mut p = json!({ "kind": style_value(&kind), "wall": edge(x, z, &side), "along": along });
                with_height(&mut p, height);
                client.call("editor.prop.place", p)
            }
            PropCmd::Move {
                index,
                x,
                z,
                rotation,
                on,
                side,
                along,
            } => {
                let mut p = match side {
                    Some(side) => {
                        json!({ "index": index, "wall": edge(x as i32, z as i32, &side), "along": along })
                    }
                    None => {
                        json!({ "index": index, "position": [x, z], "rotation": rotation, "on": on })
                    }
                };
                with_height(&mut p, height);
                client.call("editor.prop.move", p)
            }
            PropCmd::Rotate {
                index, left, to, ..
            } => {
                let mut p = json!({ "index": index });
                merge(&mut p, turn(left, to));
                client.call("editor.prop.rotate", p)
            }
            PropCmd::Remove { index } => {
                client.call("editor.prop.remove", json!({ "index": index }))
            }
            PropCmd::Check {
                kind,
                x,
                z,
                rotation,
                ignore,
            } => {
                let mut p = json!({ "kind": style_value(&kind), "position": [x, z], "rotation": rotation, "ignore": ignore });
                with_height(&mut p, height);
                client.call("editor.prop.check", p)
            }
            PropCmd::Pick { kind, rotation } => client.call(
                "editor.prop.pick",
                json!({ "kind": style_value(&kind), "rotation": rotation }),
            ),
            PropCmd::Cancel => client.call("editor.prop.cancel", Value::Null),
        },
        Command::Undo { steps } => {
            let mut last = Value::Null;
            for _ in 0..steps.max(1) {
                last = client.call("editor.undo", Value::Null)?;
            }
            Ok(last)
        }
        Command::Height { height, level } => match (height, level) {
            (Some(h), _) => client.call("editor.height.set", json!({ "height": h })),
            (None, Some(l)) => client.call("editor.height.set", json!({ "level": l })),
            (None, None) => Err(Failure::Usage("give an elevation or --level N".into())),
        },
        Command::ShowAll { state } => client.call(
            "editor.show_all",
            json!({ "enabled": state.map(|s| matches!(s, OnOff::On)) }),
        ),
        Command::Lighting { preset } => client.call("editor.lighting", json!({ "preset": preset })),
        Command::ShowCeilings { state } => client.call(
            "editor.show_ceilings",
            json!({ "enabled": state.map(|s| matches!(s, OnOff::On)) }),
        ),
        Command::Select { target } => match target {
            SelectCmd::Floor { rect } => {
                client.call("editor.select", json!({ "floor": rect.params(height)? }))
            }
            SelectCmd::Wall { x, z, side } => {
                client.call("editor.select", json!({ "wall": edge(x, z, &side) }))
            }
            SelectCmd::Prop { index } => client.call("editor.select", json!({ "prop": index })),
            SelectCmd::None => client.call("editor.select", json!({ "clear": true })),
        },
        Command::Level { action } => match action {
            LevelCmd::Export { file } => {
                let state = client.call("editor.state", Value::Null)?;
                let level = state.get("editor").cloned().unwrap_or(Value::Null);
                match file {
                    Some(file) => {
                        let text = serde_json::to_string_pretty(&level).unwrap_or_default();
                        std::fs::write(&file, text + "\n").map_err(|e| {
                            Failure::Usage(format!("Cannot write {}: {e}", file.display()))
                        })?;
                        Ok(
                            json!({ "path": file, "rooms": level["rooms"].as_array().map_or(0, Vec::len) }),
                        )
                    }
                    None => Ok(level),
                }
            }
            LevelCmd::Import { file } => {
                let text = std::fs::read_to_string(&file)
                    .map_err(|e| Failure::Usage(format!("Cannot read {}: {e}", file.display())))?;
                let level: Value = serde_json::from_str(&text).map_err(|e| {
                    Failure::Usage(format!("{} is not valid JSON: {e}", file.display()))
                })?;
                client.call("editor.level.import", json!({ "level": level }))
            }
            LevelCmd::Clear => client.call("editor.level.clear", Value::Null),
        },
        Command::View { action } => match action {
            ViewCmd::Get => client.call("view.get", Value::Null),
            ViewCmd::Set {
                target,
                yaw,
                distance,
                position,
                pitch,
                look_at,
                fov,
                orbit,
            } => client.call(
                "view.set",
                json!({
                    "target": target, "yaw": yaw, "distance": distance,
                    "position": position, "pitch": pitch, "look_at": look_at, "fov": fov,
                    "free": if orbit { Some(false) } else { None },
                }),
            ),
            ViewCmd::Reset => client.call("view.reset", Value::Null),
        },
        Command::Play { action } => match action {
            PlayCmd::Start => client.call("play.start", Value::Null),
            PlayCmd::Stop => client.call("play.stop", Value::Null),
            PlayCmd::State => client.call("play.state", Value::Null),
            PlayCmd::Look {
                yaw,
                pitch,
                relative,
            } => client.call(
                "play.look",
                json!({ "yaw": yaw, "pitch": pitch, "relative": relative }),
            ),
            PlayCmd::Move {
                direction,
                frames,
                sprint,
                jump,
            } => client.call(
                "play.move",
                json!({ "direction": direction, "frames": frames, "sprint": sprint, "jump": jump }),
            ),
            PlayCmd::Jump => client.call("play.jump", Value::Null),
            PlayCmd::Respawn => client.call("play.respawn", Value::Null),
            PlayCmd::Interact => client.call("play.interact", Value::Null),
        },
        Command::Input { action } => match action {
            InputCmd::Cursor { x, y } => client.call("input.cursor", json!({ "x": x, "y": y })),
            InputCmd::Click {
                x,
                y,
                button,
                frames,
            } => client.call(
                "input.mouse",
                json!({ "action": "click", "x": x, "y": y, "button": button, "frames": frames }),
            ),
            InputCmd::Mouse { action, button } => {
                client.call("input.mouse", json!({ "action": action, "button": button }))
            }
            InputCmd::Key {
                key,
                hold,
                release,
                frames,
            } => {
                let action = if hold {
                    "press"
                } else if release {
                    "release"
                } else {
                    "tap"
                };
                client.call(
                    "input.key",
                    json!({ "key": key, "action": action, "frames": frames }),
                )
            }
            InputCmd::Scroll { y, x } => client.call("input.scroll", json!({ "x": x, "y": y })),
            InputCmd::Motion { x, y } => client.call("input.motion", json!({ "x": x, "y": y })),
        },
        Command::Frame => client.call("app.frame", Value::Null),
        Command::Wait { frames, timeout } => client.wait_frames(frames, timeout),
        Command::Screenshot {
            path,
            after,
            timeout,
            clean,
        } => {
            if clean {
                client.call("editor.overlays", json!({ "enabled": false }))?;
            }
            let result = client.screenshot(&path, after, timeout);
            if clean {
                client.call("editor.overlays", json!({ "enabled": true }))?;
            }
            result
        }
        Command::Overlays { state } => client.call(
            "editor.overlays",
            json!({ "enabled": state.map(|s| matches!(s, OnOff::On)) }),
        ),
        Command::Quit => client.call("app.quit", Value::Null),
        Command::Raw { method, params } => {
            let params = match params {
                Some(text) => serde_json::from_str(&text)
                    .map_err(|e| Failure::Usage(format!("params is not valid JSON: {e}")))?,
                None => Value::Null,
            };
            client.call(&method, params)
        }
    }
}

/// Names stay strings; digits become indices.
fn style_value(text: &str) -> Value {
    text.parse::<u64>()
        .map_or_else(|_| json!(text), Value::from)
}

fn merge(target: &mut Value, extra: Value) {
    if let (Some(target), Value::Object(extra)) = (target.as_object_mut(), extra) {
        target.extend(extra);
    }
}

/// Cells and positions are often negative, so every subcommand accepts `-3` as a value.
fn allow_negatives(command: clap::Command) -> clap::Command {
    let command = command.allow_negative_numbers(true);
    let names: Vec<String> = command
        .get_subcommands()
        .map(|c| c.get_name().to_owned())
        .collect();
    names.into_iter().fold(command, |command, name| {
        command.mut_subcommand(name, allow_negatives)
    })
}

fn main() -> ExitCode {
    let matches = allow_negatives(Cli::command()).get_matches();
    let cli = Cli::from_arg_matches(&matches).unwrap_or_else(|error| error.exit());
    let compact = cli.compact;
    let print = |value: &Value| {
        if compact {
            serde_json::to_string(value).unwrap_or_default()
        } else {
            serde_json::to_string_pretty(value).unwrap_or_default()
        }
    };
    match run(cli) {
        Ok(value) => {
            println!("{}", print(&value));
            ExitCode::SUCCESS
        }
        Err(failure) => {
            let error = match failure {
                Failure::Usage(message) => json!({ "kind": "usage", "message": message }),
                Failure::Transport(message) => json!({ "kind": "transport", "message": message }),
                Failure::Timeout(message) => json!({ "kind": "timeout", "message": message }),
                Failure::Rpc(error) => {
                    json!({ "kind": "rejected", "code": error["code"], "message": error["message"], "data": error.get("data") })
                }
            };
            eprintln!("{}", print(&json!({ "error": error })));
            ExitCode::FAILURE
        }
    }
}
