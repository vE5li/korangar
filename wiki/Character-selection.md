# Character selection

This page tracks the character-selection improvements described in
`.idea/Char selection`. The C++ pseudocode is a behavioral reference; the client
uses Korangar's Rust state, window elements, localization, and network events.

## Plan and progress

- [x] **1. Separate selection from entering**
  - Keep the currently highlighted slot in client state.
  - Select occupied and empty slots with one click.
  - Choose the first occupied slot when the character list arrives, falling
    back to slot zero when the account has no characters.
  - Only send the character-selection request when Join is activated for
    an occupied slot.
- [x] **2. Rebuild the selection layout**
  - Use a three-column grid with distinct occupied/empty cards.
  - Constrain the grid to a viewport and scroll it independently of the action
    bar.
  - Render a miniature of each occupied character from its loaded idle-frame
    sprite layers.
  - Highlight the active slot and keep the existing right-click delete/switch
    menu for occupied characters.
- [x] **3. Add the details panel**
  - Show the selected character's class, levels, map, six base stats, maximum
    HP/SP, and zeny.
  - Show a neutral placeholder when the selected slot is empty.
- [x] **4. Add bottom actions**
  - Add Cancel to return to login.
  - Use one primary action that says Create for an empty slot and Join for an
    occupied slot.
  - Keep deletion in the existing right-click menu and validate Join again
    when processing its input event.
- [x] **5. Add double-click actions**
  - Double-click an occupied card to select and join it.
  - Double-click an empty card to open character creation.
- [x] **6. Localize new selection-screen text**
  - Add English and German strings for the window, actions, and detail labels.
- [x] **7. Verify code**
  - `cargo fmt -p korangar`
  - `cargo check -p korangar --all-targets`
  - `cargo check -p korangar --all-targets --features debug`
  - `cargo test -p korangar --lib`
  - `cargo clippy -p korangar --all-targets` (only existing warnings in
    `ragnarok-packets/src/lib.rs`)
- [ ] **8. In-game smoke test**
  - Check first-character auto-selection, occupied/empty slot selection, stats
    updates, create/delete actions, Cancel, Join, and double-click actions.
  - Check the layout with both an empty account and the largest slot count
    supported by the server.

## Current data and UI limits

The character-list packet supplies the base stats, max HP/SP, zeny, job ID,
appearance/equipment IDs, and last map, so the detail panel can use server data
without additional requests. Job names come from the client's loaded
`JobIdentity` table. Character miniatures use the existing asynchronous
animation loader and render a static front-facing frame from the body/head
layers currently used by the player's renderer.

The packet does not contain a guild name, and this screen does not render a 3D
preview or add equipment layers not currently used by the player renderer.
Account-specific locked slots also are not reported to this UI. Keyboard grid
navigation and a delete-confirmation dialog remain follow-up work. Deletion
continues to use the existing right-click menu.

## Implementation notes

`CharacterSlots` owns the server-provided slot list in `korangar/src/state/`.
The selected slot lives in `ClientState`. The screen is implemented in
`korangar/src/interface/windows/character_selection.rs`; input actions are
handled in `korangar/src/lib.rs`. Keep selection-only clicks separate from
`EnterCharacter` so choosing a card never sends a network request.
