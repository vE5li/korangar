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
  - Only send the character-selection request when Enter Game is activated for
    an occupied slot.
- [x] **2. Rebuild the selection layout**
  - Use a three-column grid with distinct occupied/empty cards.
  - Highlight the active slot and keep the existing right-click delete/switch
    menu for occupied characters.
- [x] **3. Add the details panel**
  - Show the selected character's class, levels, map, six base stats, maximum
    HP/SP, and zeny.
  - Show a neutral placeholder when the selected slot is empty.
- [x] **4. Add bottom actions**
  - Keep logout available.
  - Enable create only for an empty selected slot.
  - Enable delete and enter only for an occupied selected slot, and validate
    those actions again when processing their input events.
- [x] **5. Localize new selection-screen text**
  - Add English and German strings for the window, actions, and detail labels.
- [x] **6. Verify code**
  - `cargo fmt --all`
  - `cargo check -p korangar --all-targets`
- [ ] **7. In-game smoke test**
  - Check first-character auto-selection, occupied/empty slot selection, stats
    updates, create/delete actions, logout, and entering the selected character.
  - Check the layout with both an empty account and the largest slot count
    supported by the server.

## Current data and UI limits

The character-list packet supplies the base stats, max HP/SP, zeny, job ID,
appearance/equipment IDs, and last map, so the detail panel can use server data
without additional requests. Job names come from the client's loaded
`JobIdentity` table.

The packet does not contain a guild name, and this screen does not yet render
character sprites or 3D previews. Account-specific locked slots also are not
reported to this UI. Keyboard grid navigation and a delete-confirmation dialog
remain follow-up work; current navigation is click-based, and deletion uses the
existing right-click menu or the bottom action.

## Implementation notes

`CharacterSlots` owns the server-provided slot list in `korangar/src/state/`.
The selected slot lives in `ClientState`. The screen is implemented in
`korangar/src/interface/windows/character_selection.rs`; input actions are
handled in `korangar/src/lib.rs`. Keep selection-only clicks separate from
`EnterSelectedCharacter` so choosing a card never sends a network request.
