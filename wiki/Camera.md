# Player Camera Controls

The player camera is an orbital camera centered on the player's position. Its
orientation is controlled by yaw (horizontal orbit) and pitch (elevation); its
distance from the player controls zoom. The camera smooths changes to all three
values.

## Controls

| Action | Input | Behavior |
| --- | --- | --- |
| Zoom in/out | Mouse wheel | Changes camera distance. Scrolling up zooms in. |
| Rotate | Hold right mouse button and move horizontally | Orbits around the player. |
| Zoom by dragging | Hold `Ctrl` + right mouse button and move vertically | Changes camera distance. |
| Tilt | Hold `Shift` + mouse wheel, or `Shift` + right mouse button and move vertically | Changes camera elevation within the standard range. |
| Extended tilt | Hold `Ctrl` + `Shift` with either tilt input | Allows a lower minimum elevation. |
| Extended zoom | `Alt` + `I` | Toggles the extended maximum camera distance. |
| Reset yaw | Double-click right mouse button | Restores the default horizontal orientation. |
| Reset pitch and zoom | Hold `Shift` and double-click right mouse button | Restores the default pitch and distance. |

On macOS and iOS, use `Option` + click as a right-click alternative. Hold
`Option` while moving the mouse to keep the camera drag active.

Mouse wheel and camera drag input are consumed by the interface while the
cursor is over a window. Camera controls are also blocked while dragging an
interface resource. A right-click on a window is handled by that window and
does not start camera rotation.

## Current camera limits

The current player-camera profile uses these values:

| Parameter | Value |
| --- | ---: |
| Default distance | 300 world units |
| Standard distance | 150–450 world units |
| Extended distance | 150–750 world units |
| Default pitch | 45° |
| Standard pitch | 25°–65° |
| Extended minimum pitch | 12° |

These are global player-camera limits. Although Ragnarok maps can require
different indoor and outdoor profiles, the client does not currently load
camera metadata such as `viewpointtable.txt` or `indoorRSWtable.txt`; indoor
distance and pitch overrides are therefore not applied.

## Implementation

- `korangar/src/input/mod.rs` tracks mouse motion, wheel input, modifiers, and
  double-clicks. On macOS and iOS, Option-click is reported as a right-click.
- `korangar/src/lib.rs` checks whether a window is hovered before forwarding
  camera input, then translates mouse actions into `InputEvent`s.
- `korangar/src/world/cameras/player.rs` clamps and smooths yaw, pitch, and
  distance, then builds the camera position around its focus point.

Camera distance only affects the client camera and rendering. It does not
change server interest ranges or entity visibility rules. Network AoI
adjustments and indoor map metadata are separate future work.

The camera already supplies its view direction to billboard generation. This
change does not introduce new sprite-specific compensation or alter terrain
clipping planes.
