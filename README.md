<p align="center">
  <img src="assets/icon_256.png" width="112" alt="X-Lite icon">
</p>

<h1 align="center">X-Lite</h1>

<p align="center">
  <a href="https://github.com/Auctus0/x-lite/releases"><img src="https://img.shields.io/github/v/release/Auctus0/x-lite?style=flat-square&color=blue" alt="Release"></a>
  <img src="https://img.shields.io/badge/Rust-1.85+-dea584?style=flat-square&logo=rust&logoColor=white" alt="Rust">
  <img src="https://img.shields.io/badge/Platform-Windows%2010%2F11-0078d4?style=flat-square" alt="Windows">
  <a href="LICENSE"><img src="https://img.shields.io/badge/License-MIT-green?style=flat-square" alt="MIT License"></a>
</p>

<p align="center">
  A native SQLite database browser and editor written in Rust and built with egui.<br/>
  Single desktop executable for Windows — no Electron, no WebView, no external SQLite installation.
</p>

The interface is in Turkish.

## Architecture

Database operations run on a dedicated background worker thread so the egui interface remains responsive during heavy queries or schema rebuilds.

```mermaid
flowchart LR
    subgraph UI["UI Thread (egui / eframe)"]
        Sidebar["Sidebar<br/>tables · views · indexes · triggers"]
        Grid["Data Grid<br/>virtualized · paging · filters"]
        Struct["Structure View<br/>columns · keys · rebuild"]
        Console["SQL Console<br/>multi-stmt · EXPLAIN · cancel"]
    end

    subgraph Worker["Background Worker (worker.rs)"]
        Queue["Command Channel<br/>& Query Cancellation"]
    end

    subgraph DB["SQLite Layer (src/db/*)"]
        Catalog["catalog.rs & schema.rs"]
        Query["query.rs & sql.rs"]
        Edit["edit.rs (stale-row guards)"]
        SQLite[("rusqlite<br/>(bundled SQLite)")]
    end

    UI -- "Commands" --> Queue
    Queue -- "Results" --> UI
    Queue --> Catalog
    Queue --> Query
    Queue --> Edit
    Catalog --> SQLite
    Query --> SQLite
    Edit --> SQLite
```

## Features

| Area | Capabilities |
| --- | --- |
| **Database & Safety** | Open, create, and reopen recent databases; read-only mode (`PRAGMA query_only`); automatic timestamped backup before table rebuilds; `VACUUM INTO` backup |
| **Data Browser** | Table browser (views, indexes, triggers); virtualized data grid with paging, sorting, and column filters; inline editing, row insert/delete with stale-row guards |
| **Schema Editor** | Inspect columns, primary keys, indexes, and foreign keys; rename table; add/rename/drop columns; create/drop indexes; apply DDL and rebuild tables preserving data |
| **SQL & Maintenance** | Multi-statement SQL console with execution plans and query cancellation; integrity check, foreign key check, `ANALYZE`, `VACUUM`, `PRAGMA optimize` |
| **UI & UX** | Dark and light themes with persisted preferences; non-blocking background database worker |

## Download

Download the latest portable `x-lite.exe` from [Releases](https://github.com/Auctus0/x-lite/releases). Windows 10 or newer is required.

## Build from source

Requirements:
- Rust stable (`rustup`)
- MSVC Build Tools on Windows

```powershell
cargo build --release
```

The executable is written to `target\release\x-lite.exe`. SQLite is bundled, so the build does not need a system SQLite library.

## Usage

1. Open a database with `Dosya > Veritabanı aç...`, or create one with `Dosya > Yeni veritabanı...`.
2. Double-click a table in the sidebar to browse its rows.
3. Right-click a table and choose `Yapı` to inspect or edit its schema.
4. Press `+ SQL` to open the SQL console. Run the current script with `Ctrl+Enter`.

Writes are disabled while read-only mode is active. Table rebuilds always create a timestamped backup next to the database file before replacing the table.

## Scope

X-Lite targets local SQLite files. It does not connect to SQLite servers and does not bundle a migration framework. CSV import/export, undo/redo, `ATTACH` support, and multi-database sessions are planned for a later release.

## Development

```powershell
cargo fmt --all --check
cargo clippy --all-targets -- -D warnings
cargo test
cargo run
```

## License

MIT. See [LICENSE](LICENSE).
