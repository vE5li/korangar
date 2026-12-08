# Multi-tab chat

This page tracks the multi-tab chat feature from
`.idea/Multichat Description`. The C++ pseudocode in that document is a
behavioral reference; Korangar implements the feature with Rust state, window
elements, and its existing settings persistence.

## Plan and progress

- [x] **1. Model and route messages**
  - Add chat channel metadata and a bounded message history.
  - Classify message sources where the current packet events provide enough
    information.
- [x] **2. Add tab state and persistence**
  - Keep `General` pinned at index zero and enforce a tab limit.
  - Persist tab titles and channel filters in the existing interface settings.
- [x] **3. Build the multi-tab UI**
  - Select, add, and close tabs.
  - Show channel filters and render only messages accepted by the active tab.
  - Track unread counts for inactive tabs and clear them when selected.
- [x] **4. Add navigation**
  - `Ctrl+Tab` and `Ctrl+Shift+Tab` cycle tabs while chat is open.
- [x] **5. Verify code**
  - `cargo test -p korangar --lib`
  - `cargo test -p korangar-networking --lib`
  - `cargo clippy -p korangar --all-targets` (passes with existing warnings in
    `ragnarok-packets/src/lib.rs`)
- [ ] **6. In-game smoke test**
  - Verify adding/selecting/closing tabs, channel filters, unread badges, and
    `Ctrl+Tab` navigation in a running client.

## Current protocol limits

The current networking layer exposes several server messages as a single text
and color pair. Public speech, broadcasts, and server messages can be assigned
channels from their packet type. Party, guild, and whisper messages do not yet
have distinct packet events in the current client, so those filters cannot be
populated reliably without a separate networking change. Item-pickup messages
are generated client-side and can be categorized directly. The generic entity
message packet is currently routed to `Public`; refining that classification
requires more packet context. Battle-log events, dedicated whisper tabs, tab
renaming/reordering, overflow navigation, detached windows, and per-tab scroll
anchors are follow-up work. The filter controls are shown directly beneath the
tab bar rather than in a separate checklist dialog. They use emerald pills:
enabled filters have a filled primary-green background and light border;
disabled filters have a panel-matched fill and dark-green border, with a lime
hover accent.

## Implementation notes

Keep the chat view as a projection of message history rather than deleting
messages when tabs are closed or filters change. `General` remains the fallback
view, with a 2,000-message cap. Up to ten tabs can be created, selected, and
closed (except `General`); channel filters update the active view and matching
messages increment unread badges on inactive tabs. Tab names and filter masks
are stored in `client/interface_settings.ron` and saved when tab configuration
changes. Unread counts are session-only. Tab/filter changes do not affect the
network send path.
