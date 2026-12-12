# Architecture

> [!NOTE]
> This page is for developers who want to change the client. It explains how the
> crates fit together and follows one feature through the code so that new work
> can start from the right file. Read it together with [Developing](Contributing.md).

## 📦 Crates

The workspace holds one application crate and a set of libraries. The crates
prefixed with `ragnarok-` do not depend on Korangar and can be used on their
own.

| Crate | Purpose |
| --- | --- |
| `korangar` | The client itself: game loop, loading, state, user interface, rendering. |
| `korangar-interface` | User interface framework: elements, layout, windows, events, tooltips. Does not know about the game. |
| `korangar-components` | Proc macros that build the elements of `korangar-interface`, for example `window!` and `text!`. |
| `korangar-loaders` | Loaders for files such as archives, textures and fonts. |
| `korangar-networking` | Turns server packets into network events. |
| `korangar-container`, `korangar-collision`, `korangar-audio`, `korangar-video`, `korangar-debug` | Supporting libraries. |
| `ragnarok-packets`, `ragnarok-bytes`, `ragnarok-formats`, `ragnarok-macros` | Packet definitions, byte reading and file formats, independent of the client. |

## 🗺️ The `korangar` crate

| Folder | Holds |
| --- | --- |
| `src/lib.rs` | The application. Owns the loaders, the library, the state and the interface, and processes input and network events. |
| `src/world/` | Game data: the `Library` with the tables read from the game files, entities, maps, resources. |
| `src/loaders/` | Loaders for game files and the `AsyncLoader` that fetches resources in the background. |
| `src/state/` | The client state: inventory, skills, hotbar, chat, themes and localization. |
| `src/input/` | Mouse and keyboard handling and the `InputEvent` list. |
| `src/world/cameras/` | Camera implementations, including the player's orbital camera. |
| `src/interface/` | The game specific user interface: components, windows, resources. |
| `src/renderer/`, `src/graphics/` | Rendering. |

## 🔁 How a user interface feature flows through the code

The description tooltips and the description window are a complete example.
Each step names the file that does the work.

### 1. Read the game data into the library

Game data is read once at start up into `Library`
(`src/world/library/mod.rs`). Every table implements the `Table` trait there:
`load` reads the Lua or text file, `get` and `try_get` look up one entry.

Example: item descriptions in `src/world/library/item_description.rs` and
skill descriptions in `src/world/library/skill_description.rs`. A new table
needs three things: a `mod` and a `pub use` in `library/mod.rs`, a field on
`Library` that is filled in `Library::new`, and the `Table` implementation.

Notes:

- Lua files are executed with `mlua`. `Lua::load_from_game_files` stops the
  client when a file is missing, so optional files should be checked with
  `GameFileLoader::file_exists` first.
- Paths are looked up without regard to case.
- Text from the game data is passed through `fix_encoding`.
- Entries that are missing get a placeholder through the static default value
  of the table.

### 2. Bring the data into the state

The user interface only reads from the state, never from the library. Data is
copied into the state when it is loaded:

- `AsyncLoader` (`src/loaders/async/mod.rs`) builds the `ResourceMetadata` of
  items and the `LearnableSkill` entries of the skill tree.
- Network events in `src/lib.rs` build `LearnedSkill` entries from packets.

The structs live in `src/state/` and derive `RustState` and `StateElement`.

> [!IMPORTANT]
> Text shown in a tooltip must already exist in the state. A tooltip borrows
> its text for as long as the window is laid out, so a string that is built
> while laying out does not live long enough. Build the text when the entry is
> created and store it, as `tooltip_text` does on `ResourceMetadata`.

### 3. Show it: components

Components are the building blocks of windows. The item and skill boxes are in
`src/interface/components/`. A component implements `Element<ClientState>` with:

- `create_layout_info`, which reserves space,
- `lay_out`, which draws and registers handlers.

Inside `lay_out`:

| To show or register | Call |
| --- | --- |
| A tooltip | `layout.add_tooltip(text, MyTooltip.tooltip_id())` with a `struct MyTooltip;` declared in place |
| A click action | `layout.register_click_handler(MouseButton::Right, &handler)` |
| A drop target | `layout.register_drop_handler(&handler)` |

Handlers are small structs in the same file that implement `ClickHandler` or
`DropHandler`. They receive the state and add an event to the queue.

Tooltips accept line breaks and color codes: `^RRGGBB` sets a color,
`^000000` returns to the normal color and `^000001` uses the highlight color
of the tooltip theme.

### 4. React: input events

A handler does not change the game itself. It queues an `InputEvent`
(`src/input/event.rs`), which `src/lib.rs` processes in one place. Adding an
action means adding a variant there and a match arm in `src/lib.rs`.

Example: `InputEvent::ShowDescription` carries a name, an optional summary and
a description. Its match arm closes an open description window and opens a new
one.

### 5. Windows

A window is a struct that implements `CustomWindow<ClientState>` in
`src/interface/windows/`. `to_window` builds it with the `window!` macro and
the elements of `korangar_interface::prelude::*`.

- A window with a `WindowClass` exists at most once. Opening it again does
  nothing until it is closed, so replace content with
  `close_window_with_class` followed by `open_window`.
- The class also makes the client remember the position and size of the
  window in the window cache.
- New windows need a `mod` and a `pub use` in `windows/mod.rs`. Windows with a
  class also need a variant on `WindowClass`.
- The interface framework also has `StateWindow` for windows that are opened with `open_state_window` and read their content from a state path. No window of the client uses it yet, so the description window and the other `CustomWindow` windows are the examples to follow.

Example: `src/interface/windows/description.rs`, used for items and skills.

### 6. Mouse buttons

Mouse clicks are produced in `src/input/mod.rs` and sent to the interface
when a window is under the cursor, or to the world otherwise. A click on a
window therefore never reaches the camera or the player.

On macOS and iOS a click with the option key held is reported as a right click,
because many devices there have no right button. This is decided in
`update_delta` in `src/input/mod.rs` and applies to the whole client.

The player camera also uses mouse input. Its controls, limits, and input flow
are described in [Player Camera Controls](Camera.md).

### 7. Themes and text

Colors, font sizes and paddings of the interface come from the theme in
`src/state/theme/interface.rs`. Text wraps when its `OverflowBehavior` is
`LineBreak`. User facing strings of the client itself are in the localization
in `src/state/localization/`.

## 🧭 Common tasks

| I want to | Start at |
| --- | --- |
| Read a new value from the game data | `src/world/library/mod.rs` and the table files next to it |
| Show a new value in the interface | The state struct in `src/state/` and the loader or event that fills it |
| Add a tooltip | `lay_out` of the component |
| Add a click or right click action | A handler in the component, then `src/input/event.rs` and `src/lib.rs` |
| Add a window | `src/interface/windows/` |
| Change character selection | `src/interface/windows/character_selection.rs` and [Character selection](Character-selection.md) |
| Change chat behavior | `src/interface/windows/chat.rs` and [Multi-tab chat](Multi-tab-chat.md) |
| Change colors or sizes | `src/state/theme/interface.rs` |
| Handle a new server packet | `korangar-networking`, then the network events in `src/lib.rs` |

## ✅ Before opening a pull request

Run these from the root of the repository:

```
cargo fmt --all
cargo clippy -p korangar --all-targets
cargo test -p korangar --lib
```

Loading and text functions are pure and easy to cover with unit tests next to
the code. The interface itself has no tests, so start the client and check the
change in the running game.

## 📝 Keeping this page current

Change this page in the same pull request as the code when any of the
following changes: the purpose of a crate, the place where a kind of change is
made, or the rules marked as important. Details inside one file do not belong
here, the file itself explains those.
