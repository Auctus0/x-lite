<p align="center">
  <img src="assets/icon_256.png" width="112" alt="X-Lite icon">
</p>

<h1 align="center">X-Lite</h1>

A native SQLite database browser and editor written in Rust and built with egui.
X-Lite is a single desktop executable for Windows: no Electron, no web view, no
external SQLite installation.

The interface is in Turkish.

## Features

- Open, create, and reopen recent SQLite databases
- Read-only mode with `PRAGMA query_only`
- Table browser with views, indexes, and triggers
- Virtualized data grid with paging, sorting, and column filters
- Inline cell editing, row insertion, and row deletion with stale-row guards
- SQL console with multiple statements, execution plans, and query cancellation
- Schema inspector for columns, primary keys, indexes, and foreign keys
- Schema editing: rename table, add/rename/drop column, create/drop index,
  apply DDL, and rebuild a table while preserving data
- Automatic backup before a table rebuild
- Database backup through `VACUUM INTO`
- Integrity check, foreign key check, `ANALYZE`, `VACUUM`, and `PRAGMA optimize`
- Dark and light themes with persisted preferences
- Database work runs on a background thread so the UI stays responsive

## Download

Download the latest portable `x-lite.exe` from
[Releases](https://github.com/Auctus0/x-lite/releases). Windows 10 or newer is
required.

## Build from source

Requirements:

- Rust stable (`rustup`)
- MSVC Build Tools on Windows

```powershell
cargo build --release
```

The executable is written to `target\release\x-lite.exe`. SQLite is bundled, so
the build does not need a system SQLite library.

## Usage

1. Open a database with `Dosya > Veritabanı aç...`, or create one with
   `Dosya > Yeni veritabanı...`.
2. Double-click a table in the sidebar to browse its rows.
3. Right-click a table and choose `Yapı` to inspect or edit its schema.
4. Press `+ SQL` to open the SQL console. Run the current script with
   `Ctrl+Enter`.

Writes are disabled while read-only mode is active. Table rebuilds always create
a timestamped backup next to the database file before replacing the table.

## Scope

X-Lite targets local SQLite files. It does not connect to SQLite servers and does
not bundle a migration framework. CSV import/export, undo/redo, ATTACH support,
and multi-database sessions are planned for a later release.

## Development

```powershell
cargo fmt --all --check
cargo clippy --all-targets -- -D warnings
cargo test
cargo run
```

## License

MIT. See [LICENSE](LICENSE).
