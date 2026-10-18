Vendored box3d 0.3.1 from crates.io (MIT), upstream https://github.com/Tebarem/box3d-rs.

Local patch: cast MeshEdgeFlags constants and RecordingCommandKind fallback to i32.
macOS bindgen emits unsigned C enums; these casts make the safe wrapper portable.
This is the same build fix used in ../speedrun/vendor/box3d.
