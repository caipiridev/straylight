# TA desktop

See [the workspace guide](../../README.md) for setup and testing. Run `npm run desktop` here for development or `npm run bundle` for macOS. The Tauri window and Brave wallet client share src/App.svelte. The desktop uses the ta-core Rust crate for fuel projections. The optional ignored src/snapshot.json is bundled only in the desktop build.

## Layout and Settings

Refresh reads the section table on Sui. The layout validates section counts, component IDs and unique membership. Position and orientation are illustrative. Select a tile to expand its section. Drag or use arrow keys to swap positions. Edit Local name and leave the field to save. Reset positions preserves nicknames. Use the desktop for persistent arrangements because browser storage is specific to the temporary local port.

Module power shows the last settled grants. Open the Layout tab in Brave to request module changes. Generators and fuel bays are read-only. Settings opens directly in Brave for metadata editing. Name, description and URL become public if signed. Confirm the structure ID, edits and gas. Refresh after settlement to check the outcome. Unsigned simulation was tested, real signing was not.

Run node --test src/layout.test.mjs from apps/ta for section and metadata transaction tests.
