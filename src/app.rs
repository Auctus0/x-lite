use crate::config::{Config, ThemeMode};
use crate::db::catalog::{DatabaseCatalog, ObjectKind};
use crate::db::identifier::quote_identifier;
use crate::db::schema::TableDraft;
use crate::ui::{
    data_grid::{self, DataTab, GridEffect},
    dialogs::{self, NewTableDialog, NewTableOutcome},
    sidebar::{self, SidebarAction, SidebarState},
    sql_console::{self, ConsoleEffect, ConsoleTab},
    structure::{self, StructureEffect, StructureTab},
    theme,
};
use crate::worker::{DbCommand, DbEvent, Worker};
use eframe::egui::{self, Color32, RichText};
use std::collections::HashMap;
use std::path::PathBuf;
use std::time::Duration;

pub struct App {
    config: Config,
    worker: Worker,
    catalog: Option<DatabaseCatalog>,
    db_path: Option<PathBuf>,
    read_only: bool,
    tabs: Vec<TabState>,
    active_tab: Option<u64>,
    next_tab_id: u64,
    sidebar: SidebarState,
    pending: HashMap<u64, Pending>,
    status: String,
    error: Option<String>,
    about: bool,
    new_table: Option<NewTableDialog>,
    confirm_drop: Option<DropRequest>,
}

struct TabState {
    id: u64,
    kind: TabKind,
}

enum TabKind {
    Data(DataTab),
    Console(ConsoleTab),
    Structure(StructureTab),
}

struct DropRequest {
    name: String,
    kind: ObjectKind,
}

enum Pending {
    Open,
    Catalog,
    Page { tab: u64 },
    Count { tab: u64 },
    Structure { tab: u64 },
    Change { tab: u64, message: String },
    Query { tab: u64 },
    Ddl { tab: Option<u64>, message: String },
    Rebuild { tab: u64 },
    Backup,
    Maintenance,
}

impl TabState {
    fn title(&self) -> String {
        match &self.kind {
            TabKind::Data(tab) => tab.table.clone(),
            TabKind::Console(_) => "SQL".to_owned(),
            TabKind::Structure(tab) => format!("Yapı · {}", tab.table),
        }
    }

    fn table(&self) -> Option<&str> {
        match &self.kind {
            TabKind::Data(tab) => Some(&tab.table),
            TabKind::Structure(tab) => Some(&tab.table),
            TabKind::Console(_) => None,
        }
    }
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let config = Config::load();
        theme::apply(&cc.egui_ctx, config.theme);
        Self {
            read_only: config.read_only,
            config,
            worker: Worker::spawn(),
            catalog: None,
            db_path: None,
            tabs: Vec::new(),
            active_tab: None,
            next_tab_id: 1,
            sidebar: SidebarState::default(),
            pending: HashMap::new(),
            status: "Hazır".to_owned(),
            error: None,
            about: false,
            new_table: None,
            confirm_drop: None,
        }
    }

    fn poll_events(&mut self) {
        while let Some(event) = self.worker.try_recv() {
            self.handle_event(event);
        }
    }

    fn handle_event(&mut self, event: DbEvent) {
        match event {
            DbEvent::Opened { request, catalog } => {
                self.pending.remove(&request);
                self.db_path = Some(catalog.path.clone());
                self.config.remember(&catalog.path);
                self.config.save();
                self.status = format!("Açıldı: {}", catalog.path.display());
                self.catalog = Some(catalog);
            }
            DbEvent::Closed { request } => {
                self.pending.remove(&request);
            }
            DbEvent::Catalog { request, catalog } => {
                self.pending.remove(&request);
                self.catalog = Some(catalog);
                self.status = "Katalog yenilendi.".to_owned();
            }
            DbEvent::TableInfo { request, .. } => {
                self.pending.remove(&request);
            }
            DbEvent::Structure {
                request,
                info,
                indexes,
                foreign_keys,
            } => {
                let Some(Pending::Structure { tab }) = self.pending.remove(&request) else {
                    return;
                };
                if let Some(TabState {
                    kind: TabKind::Structure(structure),
                    ..
                }) = self.tabs.iter_mut().find(|entry| entry.id == tab)
                {
                    structure.ddl = info.sql.clone().unwrap_or_default();
                    structure.info = Some(info);
                    structure.indexes = indexes;
                    structure.foreign_keys = foreign_keys;
                    structure.loading = false;
                    structure.message = None;
                }
            }
            DbEvent::Page {
                request,
                info,
                page,
            } => {
                let Some(Pending::Page { tab }) = self.pending.remove(&request) else {
                    return;
                };
                let mut reload = false;
                if let Some(TabState {
                    kind: TabKind::Data(data),
                    ..
                }) = self.tabs.iter_mut().find(|entry| entry.id == tab)
                {
                    let empty_offset = page.rows.is_empty() && page.offset > 0;
                    data.info = Some(info);
                    data.offset = page.offset;
                    data.page = Some(page);
                    data.loading = false;
                    data.message = None;
                    if empty_offset {
                        data.offset = 0;
                        reload = true;
                    }
                }
                if reload {
                    self.request_data_reload(tab);
                }
            }
            DbEvent::Count { request, result } => {
                let Some(Pending::Count { tab }) = self.pending.remove(&request) else {
                    return;
                };
                if let Some(TabState {
                    kind: TabKind::Data(data),
                    ..
                }) = self.tabs.iter_mut().find(|entry| entry.id == tab)
                {
                    data.total = Some(result.count);
                }
            }
            DbEvent::Query { request, output } => {
                let Some(Pending::Query { tab }) = self.pending.remove(&request) else {
                    return;
                };
                if let Some(TabState {
                    kind: TabKind::Console(console),
                    ..
                }) = self.tabs.iter_mut().find(|entry| entry.id == tab)
                {
                    let selected = output
                        .statements
                        .iter()
                        .rposition(|statement| !statement.columns.is_empty())
                        .unwrap_or(0);
                    console.selected_statement = selected;
                    console.output = Some(output);
                    console.busy = false;
                    console.error = None;
                }
                self.status = "SQL çalıştırıldı.".to_owned();
            }
            DbEvent::Changed { request, result } => {
                let Some(Pending::Change { tab, message }) = self.pending.remove(&request) else {
                    return;
                };
                self.status = format!(
                    "{message} · {} satır · {:.1} ms",
                    result.affected,
                    result.elapsed.as_secs_f64() * 1000.0
                );
                self.request_data_reload(tab);
            }
            DbEvent::Ddl {
                request,
                sql,
                catalog,
            } => {
                let Some(Pending::Ddl { tab, message }) = self.pending.remove(&request) else {
                    return;
                };
                self.catalog = Some(catalog);
                self.status = message;
                self.after_schema_change(&sql, tab);
            }
            DbEvent::Rebuilt {
                request,
                table,
                backup,
                catalog,
            } => {
                let Some(Pending::Rebuild { tab }) = self.pending.remove(&request) else {
                    return;
                };
                self.catalog = Some(catalog);
                self.status = format!("Tablo yeniden oluşturuldu · yedek: {}", backup.display());
                if let Some(TabState {
                    kind: TabKind::Structure(structure),
                    ..
                }) = self.tabs.iter_mut().find(|entry| entry.id == tab)
                {
                    structure.message = Some("Tablo yeniden oluşturuldu.".to_owned());
                }
                self.refresh_table_tabs(&table);
            }
            DbEvent::Backup { request, path } => {
                self.pending.remove(&request);
                self.status = format!("Yedek oluşturuldu: {}", path.display());
            }
            DbEvent::Maintenance { request, statement } => {
                self.pending.remove(&request);
                self.status = format!("Tamamlandı: {statement}");
            }
            DbEvent::Error { request, message } => {
                self.handle_error(request, message);
            }
        }
    }

    fn handle_error(&mut self, request: u64, message: String) {
        match self.pending.remove(&request) {
            Some(Pending::Open) => {
                self.db_path = None;
                self.catalog = None;
                self.tabs.clear();
                self.active_tab = None;
            }
            Some(Pending::Page { tab }) | Some(Pending::Count { tab }) => {
                if let Some(TabState {
                    kind: TabKind::Data(data),
                    ..
                }) = self.tabs.iter_mut().find(|entry| entry.id == tab)
                {
                    data.loading = false;
                }
            }
            Some(Pending::Structure { tab }) => {
                if let Some(TabState {
                    kind: TabKind::Structure(structure),
                    ..
                }) = self.tabs.iter_mut().find(|entry| entry.id == tab)
                {
                    structure.loading = false;
                }
            }
            Some(Pending::Query { tab }) => {
                if let Some(TabState {
                    kind: TabKind::Console(console),
                    ..
                }) = self.tabs.iter_mut().find(|entry| entry.id == tab)
                {
                    console.busy = false;
                    console.error = Some(message.clone());
                }
            }
            Some(Pending::Change { tab, .. }) => {
                if let Some(TabState {
                    kind: TabKind::Data(data),
                    ..
                }) = self.tabs.iter_mut().find(|entry| entry.id == tab)
                {
                    data.message = Some(message.clone());
                }
            }
            Some(Pending::Rebuild { tab }) => {
                if let Some(TabState {
                    kind: TabKind::Structure(structure),
                    ..
                }) = self.tabs.iter_mut().find(|entry| entry.id == tab)
                {
                    structure.message = Some(message.clone());
                }
            }
            _ => {}
        }
        self.status = "İşlem başarısız.".to_owned();
        self.error = Some(message);
    }

    fn next_id(&mut self) -> u64 {
        let id = self.next_tab_id;
        self.next_tab_id += 1;
        id
    }

    fn open_database(&mut self, path: PathBuf) {
        self.tabs.clear();
        self.active_tab = None;
        self.catalog = None;
        self.db_path = Some(path.clone());
        self.status = format!("Açılıyor: {}", path.display());
        let request = self.worker.open(path, self.read_only);
        self.pending.insert(request, Pending::Open);
    }

    fn close_database(&mut self) {
        let request = self.worker.next_request();
        self.worker.send(DbCommand::Close { request });
        self.tabs.clear();
        self.active_tab = None;
        self.catalog = None;
        self.db_path = None;
        self.pending.clear();
        self.status = "Veritabanı kapatıldı.".to_owned();
    }

    fn open_data(&mut self, table: String) {
        if let Some(id) = self.tabs.iter().find_map(|tab| match &tab.kind {
            TabKind::Data(data) if data.table == table => Some(tab.id),
            _ => None,
        }) {
            self.active_tab = Some(id);
            return;
        }
        let id = self.next_id();
        let tab = DataTab::new(table, self.config.page_size);
        self.tabs.push(TabState {
            id,
            kind: TabKind::Data(tab),
        });
        self.active_tab = Some(id);
        self.request_data_reload(id);
    }

    fn open_structure(&mut self, table: String) {
        if let Some(id) = self.tabs.iter().find_map(|tab| match &tab.kind {
            TabKind::Structure(structure) if structure.table == table => Some(tab.id),
            _ => None,
        }) {
            self.active_tab = Some(id);
            return;
        }
        let id = self.next_id();
        self.tabs.push(TabState {
            id,
            kind: TabKind::Structure(StructureTab::new(table)),
        });
        self.active_tab = Some(id);
        self.request_structure(id);
    }

    fn open_console(&mut self) {
        if let Some(id) = self
            .tabs
            .iter()
            .find_map(|tab| matches!(tab.kind, TabKind::Console(_)).then_some(tab.id))
        {
            self.active_tab = Some(id);
            return;
        }
        let id = self.next_id();
        self.tabs.push(TabState {
            id,
            kind: TabKind::Console(ConsoleTab::new()),
        });
        self.active_tab = Some(id);
    }

    fn open_console_with_sql(&mut self, sql: String) {
        self.open_console();
        let Some(id) = self.active_tab else {
            return;
        };
        if let Some(TabState {
            kind: TabKind::Console(console),
            ..
        }) = self.tabs.iter_mut().find(|tab| tab.id == id)
        {
            console.sql = sql.clone();
            console.busy = true;
            console.error = None;
            console.output = None;
        }
        let request = self.worker.execute(sql, 5000);
        self.pending.insert(request, Pending::Query { tab: id });
        self.status = "Kontrol çalışıyor...".to_owned();
    }

    fn close_tab(&mut self, id: u64) {
        let Some(index) = self.tabs.iter().position(|tab| tab.id == id) else {
            return;
        };
        self.tabs.remove(index);
        if self.active_tab == Some(id) {
            let next = index.min(self.tabs.len().saturating_sub(1));
            self.active_tab = self.tabs.get(next).map(|tab| tab.id);
        }
    }

    fn request_data_reload(&mut self, id: u64) {
        let Some(TabState {
            kind: TabKind::Data(tab),
            ..
        }) = self.tabs.iter_mut().find(|tab| tab.id == id)
        else {
            return;
        };
        tab.loading = true;
        let table = tab.table.clone();
        let filters = tab.filters.clone();
        let sort = tab.sort.clone();
        let offset = tab.offset;
        let limit = tab.page_size;

        let page_request =
            self.worker
                .load_page(table.clone(), offset, limit, filters.clone(), sort);
        self.pending.insert(page_request, Pending::Page { tab: id });
        let count_request = self.worker.count(table, filters);
        self.pending
            .insert(count_request, Pending::Count { tab: id });
    }

    fn request_structure(&mut self, id: u64) {
        let Some(TabState {
            kind: TabKind::Structure(structure),
            ..
        }) = self.tabs.iter_mut().find(|tab| tab.id == id)
        else {
            return;
        };
        structure.loading = true;
        let table = structure.table.clone();
        let request = self.worker.load_structure(table);
        self.pending.insert(request, Pending::Structure { tab: id });
    }

    fn request_catalog(&mut self) {
        let request = self.worker.load_catalog();
        self.pending.insert(request, Pending::Catalog);
        self.status = "Katalog yenileniyor...".to_owned();
    }

    fn apply_grid_effects(&mut self, id: u64, effects: Vec<GridEffect>) {
        for effect in effects {
            match effect {
                GridEffect::Reload => self.request_data_reload(id),
                GridEffect::Update { row, column, value } => {
                    let Some(TabState {
                        kind: TabKind::Data(tab),
                        ..
                    }) = self.tabs.iter().find(|tab| tab.id == id)
                    else {
                        continue;
                    };
                    let table = tab.table.clone();
                    let request = self.worker.update_cell(table, row, column, value);
                    self.pending.insert(
                        request,
                        Pending::Change {
                            tab: id,
                            message: "Hücre güncellendi".to_owned(),
                        },
                    );
                }
                GridEffect::Insert { values } => {
                    let Some(TabState {
                        kind: TabKind::Data(tab),
                        ..
                    }) = self.tabs.iter().find(|tab| tab.id == id)
                    else {
                        continue;
                    };
                    let table = tab.table.clone();
                    let request = self.worker.insert_row(table, values);
                    self.pending.insert(
                        request,
                        Pending::Change {
                            tab: id,
                            message: "Satır eklendi".to_owned(),
                        },
                    );
                }
                GridEffect::Delete { rows } => {
                    let Some(TabState {
                        kind: TabKind::Data(tab),
                        ..
                    }) = self.tabs.iter().find(|tab| tab.id == id)
                    else {
                        continue;
                    };
                    let table = tab.table.clone();
                    let request = self.worker.delete_rows(table, rows);
                    self.pending.insert(
                        request,
                        Pending::Change {
                            tab: id,
                            message: "Satır silindi".to_owned(),
                        },
                    );
                }
            }
        }
    }

    fn apply_structure_effects(&mut self, id: u64, effects: Vec<StructureEffect>) {
        for effect in effects {
            match effect {
                StructureEffect::Reload => self.request_structure(id),
                StructureEffect::Rebuild {
                    definition,
                    columns,
                } => {
                    let table = self
                        .tabs
                        .iter()
                        .find_map(|entry| {
                            if entry.id != id {
                                return None;
                            }
                            match &entry.kind {
                                TabKind::Structure(structure) => Some(structure.table.clone()),
                                _ => None,
                            }
                        })
                        .unwrap_or_default();
                    let request = self.worker.rebuild_table(table, definition, columns);
                    self.pending.insert(request, Pending::Rebuild { tab: id });
                }
                StructureEffect::Execute(sql) => {
                    self.pending.insert(
                        self.worker.ddl(sql),
                        Pending::Ddl {
                            tab: Some(id),
                            message: "Şema güncellendi.".to_owned(),
                        },
                    );
                    self.status = "Şema uygulanıyor...".to_owned();
                }
            }
        }
    }

    fn execute_ddl(&mut self, sql: String, tab: Option<u64>, message: impl Into<String>) {
        let request = self.worker.ddl(sql);
        self.pending.insert(
            request,
            Pending::Ddl {
                tab,
                message: message.into(),
            },
        );
        self.status = "Şema uygulanıyor...".to_owned();
    }

    fn refresh_table_tabs(&mut self, table: &str) {
        let mut data_tabs = Vec::new();
        let mut structure_tabs = Vec::new();
        for tab in &self.tabs {
            if tab.table() != Some(table) {
                continue;
            }
            match &tab.kind {
                TabKind::Data(_) => data_tabs.push(tab.id),
                TabKind::Structure(_) => structure_tabs.push(tab.id),
                TabKind::Console(_) => {}
            }
        }
        for id in data_tabs {
            self.request_data_reload(id);
        }
        for id in structure_tabs {
            self.request_structure(id);
        }
    }

    fn after_schema_change(&mut self, sql: &str, pending_tab: Option<u64>) {
        if let Some((old, new)) = parse_rename(sql) {
            for tab in &mut self.tabs {
                match &mut tab.kind {
                    TabKind::Data(data) if data.table == old => data.table = new.clone(),
                    TabKind::Structure(structure) if structure.table == old => {
                        structure.table = new.clone()
                    }
                    _ => {}
                }
            }
        }

        let Some(catalog) = &self.catalog else {
            return;
        };
        let mut close = Vec::new();
        let mut reload_data = Vec::new();
        let mut reload_structure = Vec::new();
        for tab in &self.tabs {
            if let Some(table) = tab.table() {
                let exists = catalog.find(table).is_some();
                match &tab.kind {
                    TabKind::Data(_) if exists => reload_data.push(tab.id),
                    TabKind::Data(_) => close.push(tab.id),
                    TabKind::Structure(_) if exists => reload_structure.push(tab.id),
                    TabKind::Structure(_) => close.push(tab.id),
                    TabKind::Console(_) => {}
                }
            }
        }
        let _ = pending_tab;
        for id in close {
            self.close_tab(id);
        }
        for id in reload_data {
            self.request_data_reload(id);
        }
        for id in reload_structure {
            self.request_structure(id);
        }
    }

    fn toggle_theme(&mut self, context: &egui::Context) {
        self.config.theme = match self.config.theme {
            ThemeMode::Dark => ThemeMode::Light,
            ThemeMode::Light => ThemeMode::Dark,
        };
        theme::apply(context, self.config.theme);
        self.config.save();
    }

    fn set_read_only(&mut self, value: bool) {
        if self.read_only == value {
            return;
        }
        self.read_only = value;
        self.config.read_only = value;
        self.config.save();
        if let Some(path) = self.db_path.clone() {
            self.open_database(path);
        }
    }

    fn open_file_dialog(&mut self) {
        if let Some(path) = rfd::FileDialog::new()
            .add_filter("SQLite", &["sqlite", "sqlite3", "db", "db3"])
            .add_filter("Tüm dosyalar", &["*"])
            .pick_file()
        {
            self.open_database(path);
        }
    }

    fn new_database_dialog(&mut self) {
        if let Some(mut path) = rfd::FileDialog::new()
            .add_filter("SQLite", &["sqlite", "sqlite3", "db"])
            .set_file_name("database.sqlite")
            .save_file()
        {
            if path.extension().is_none() {
                path.set_extension("sqlite");
            }
            self.open_database(path);
        }
    }

    fn backup_dialog(&mut self) {
        let Some(source) = &self.db_path else {
            return;
        };
        let stem = source
            .file_stem()
            .map(|stem| stem.to_string_lossy().to_string())
            .unwrap_or_else(|| "database".to_owned());
        if let Some(mut destination) = rfd::FileDialog::new()
            .add_filter("SQLite", &["sqlite", "sqlite3", "db"])
            .set_file_name(format!("{stem}-backup.sqlite"))
            .save_file()
        {
            if destination.extension().is_none() {
                destination.set_extension("sqlite");
            }
            let request = self.worker.backup(destination);
            self.pending.insert(request, Pending::Backup);
            self.status = "Yedek alınıyor...".to_owned();
        }
    }

    fn maintenance(&mut self, statement: &str) {
        let request = self.worker.maintenance(statement.to_owned());
        self.pending.insert(request, Pending::Maintenance);
        self.status = format!("Çalıştırılıyor: {statement}");
    }

    fn active_table(&self) -> Option<&str> {
        self.active_tab
            .and_then(|id| self.tabs.iter().find(|tab| tab.id == id))
            .and_then(TabState::table)
    }

    fn show_menu(&mut self, ui: &mut egui::Ui) {
        egui::MenuBar::new().ui(ui, |ui| {
            ui.menu_button("Dosya", |ui| {
                if ui.button("Veritabanı aç...").clicked() {
                    self.open_file_dialog();
                    ui.close();
                }
                if ui.button("Yeni veritabanı...").clicked() {
                    self.new_database_dialog();
                    ui.close();
                }
                ui.separator();
                if ui
                    .add_enabled(self.db_path.is_some(), egui::Button::new("Yedekle..."))
                    .clicked()
                {
                    self.backup_dialog();
                    ui.close();
                }
                if ui
                    .add_enabled(
                        self.db_path.is_some(),
                        egui::Button::new("Veritabanını kapat"),
                    )
                    .clicked()
                {
                    self.close_database();
                    ui.close();
                }
                ui.separator();
                if ui.button("Çıkış").clicked() {
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                }
            });
            ui.menu_button("Düzen", |ui| {
                if ui
                    .add_enabled(self.db_path.is_some(), egui::Button::new("SQL konsolu"))
                    .clicked()
                {
                    self.open_console();
                    ui.close();
                }
                if ui
                    .add_enabled(self.db_path.is_some(), egui::Button::new("Yeni tablo..."))
                    .clicked()
                {
                    self.new_table = Some(NewTableDialog::default());
                    ui.close();
                }
                if ui
                    .add_enabled(self.db_path.is_some(), egui::Button::new("Kataloğu yenile"))
                    .clicked()
                {
                    self.request_catalog();
                    ui.close();
                }
                if ui
                    .add_enabled(
                        self.active_tab.is_some(),
                        egui::Button::new("Aktif sekmeyi kapat"),
                    )
                    .clicked()
                {
                    if let Some(id) = self.active_tab {
                        self.close_tab(id);
                    }
                    ui.close();
                }
            });
            ui.menu_button("Görünüm", |ui| {
                if ui
                    .radio(self.config.theme == ThemeMode::Dark, "Koyu tema")
                    .clicked()
                {
                    if self.config.theme != ThemeMode::Dark {
                        self.toggle_theme(ui.ctx());
                    }
                    ui.close();
                }
                if ui
                    .radio(self.config.theme == ThemeMode::Light, "Açık tema")
                    .clicked()
                {
                    if self.config.theme != ThemeMode::Light {
                        self.toggle_theme(ui.ctx());
                    }
                    ui.close();
                }
                ui.separator();
                let mut read_only = self.read_only;
                if ui.checkbox(&mut read_only, "Salt okunur mod").changed() {
                    self.set_read_only(read_only);
                    ui.close();
                }
            });
            ui.menu_button("Araçlar", |ui| {
                let enabled = self.db_path.is_some();
                if ui
                    .add_enabled(enabled, egui::Button::new("Bütünlük kontrolü"))
                    .clicked()
                {
                    self.open_console_with_sql("PRAGMA integrity_check;".to_owned());
                    ui.close();
                }
                if ui
                    .add_enabled(enabled, egui::Button::new("Foreign key kontrolü"))
                    .clicked()
                {
                    self.open_console_with_sql("PRAGMA foreign_key_check;".to_owned());
                    ui.close();
                }
                ui.separator();
                if ui
                    .add_enabled(enabled, egui::Button::new("ANALYZE"))
                    .clicked()
                {
                    self.maintenance("ANALYZE");
                    ui.close();
                }
                if ui
                    .add_enabled(enabled, egui::Button::new("VACUUM"))
                    .clicked()
                {
                    self.maintenance("VACUUM");
                    ui.close();
                }
                if ui
                    .add_enabled(enabled, egui::Button::new("PRAGMA optimize"))
                    .clicked()
                {
                    self.maintenance("PRAGMA optimize");
                    ui.close();
                }
            });
            ui.menu_button("Yardım", |ui| {
                if ui.button("Hakkında").clicked() {
                    self.about = true;
                    ui.close();
                }
            });
        });
    }

    fn show_status(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.label(RichText::new(&self.status).small());
            if !self.pending.is_empty() {
                ui.spinner();
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if self.read_only {
                    ui.label(
                        RichText::new("salt okunur")
                            .small()
                            .color(Color32::from_rgb(214, 164, 92)),
                    );
                }
                if let Some(path) = &self.db_path {
                    ui.label(RichText::new(path.display().to_string()).small().weak());
                }
                if let Some(catalog) = &self.catalog {
                    ui.label(
                        RichText::new(format!("SQLite {}", catalog.sqlite_version))
                            .small()
                            .weak(),
                    );
                }
            });
        });
    }

    fn show_tabs(&mut self, ui: &mut egui::Ui) {
        let mut activate = None;
        let mut close = None;
        ui.horizontal_wrapped(|ui| {
            for tab in &self.tabs {
                let active = self.active_tab == Some(tab.id);
                ui.push_id(tab.id, |ui| {
                    ui.horizontal(|ui| {
                        if ui.selectable_label(active, tab.title()).clicked() {
                            activate = Some(tab.id);
                        }
                        if ui.small_button("x").clicked() {
                            close = Some(tab.id);
                        }
                    });
                });
            }
            if ui.button("+ SQL").clicked() {
                self.open_console();
            }
        });
        if let Some(id) = activate {
            self.active_tab = Some(id);
        }
        if let Some(id) = close {
            self.close_tab(id);
        }
    }

    fn show_active_tab(&mut self, ui: &mut egui::Ui) {
        let Some(id) = self.active_tab else {
            self.show_empty_workspace(ui);
            return;
        };
        let Some(index) = self.tabs.iter().position(|tab| tab.id == id) else {
            self.show_empty_workspace(ui);
            return;
        };
        let read_only = self.read_only;
        let mut grid_effects = Vec::new();
        let mut structure_effects = Vec::new();
        let mut console_effect = None;
        match &mut self.tabs[index].kind {
            TabKind::Data(tab) => {
                grid_effects = data_grid::show(ui, tab, read_only);
            }
            TabKind::Console(tab) => {
                console_effect = sql_console::show(ui, tab);
            }
            TabKind::Structure(tab) => {
                structure_effects = structure::show(ui, tab, read_only);
            }
        }
        self.apply_grid_effects(id, grid_effects);
        self.apply_structure_effects(id, structure_effects);
        if let Some(effect) = console_effect {
            self.apply_console_effect(id, effect);
        }
    }

    fn apply_console_effect(&mut self, id: u64, effect: ConsoleEffect) {
        match effect {
            ConsoleEffect::Execute(sql) => {
                let request = self.worker.execute(sql, 5000);
                self.pending.insert(request, Pending::Query { tab: id });
                self.status = "Sorgu çalışıyor...".to_owned();
            }
            ConsoleEffect::Explain(sql) => {
                let request = self.worker.explain(sql);
                self.pending.insert(request, Pending::Query { tab: id });
                self.status = "Sorgu planı hazırlanıyor...".to_owned();
            }
            ConsoleEffect::Cancel => {
                self.worker.interrupt();
                self.status = "Sorgu durduruluyor...".to_owned();
            }
        }
    }

    fn show_sidebar(&mut self, ui: &mut egui::Ui) {
        let active = self.active_table().map(ToOwned::to_owned);
        let read_only = self.read_only;
        let action = {
            let catalog = self.catalog.as_ref();
            sidebar::show(ui, catalog, &mut self.sidebar, active.as_deref(), read_only)
        };
        if let Some(action) = action {
            self.handle_sidebar_action(action);
        }
    }

    fn handle_sidebar_action(&mut self, action: SidebarAction) {
        match action {
            SidebarAction::OpenData(table) => self.open_data(table),
            SidebarAction::OpenStructure(table) => self.open_structure(table),
            SidebarAction::NewTable => self.new_table = Some(NewTableDialog::default()),
            SidebarAction::OpenSql => self.open_console(),
            SidebarAction::RefreshCatalog => self.request_catalog(),
            SidebarAction::Backup => self.backup_dialog(),
            SidebarAction::Maintenance(statement) => self.maintenance(statement),
            SidebarAction::DropObject { name, kind } => {
                self.confirm_drop = Some(DropRequest { name, kind });
            }
        }
    }

    fn show_welcome(&mut self, ui: &mut egui::Ui) {
        ui.add_space((ui.available_height() * 0.12).max(24.0));
        ui.vertical_centered(|ui| {
            ui.label(RichText::new("X-Lite").heading().size(38.0));
            ui.label(
                RichText::new("Yerel SQLite veritabanları için hızlı ve güvenli çalışma alanı")
                    .color(Color32::from_rgb(150, 160, 172)),
            );
            ui.add_space(18.0);
            ui.horizontal(|ui| {
                let width = (ui.available_width() - 160.0).min(700.0);
                ui.add_space((ui.available_width() - width) / 2.0);
                if ui
                    .add_sized([160.0, 34.0], egui::Button::new("Veritabanı aç"))
                    .clicked()
                {
                    self.open_file_dialog();
                }
                if ui
                    .add_sized([160.0, 34.0], egui::Button::new("Yeni veritabanı"))
                    .clicked()
                {
                    self.new_database_dialog();
                }
            });
            ui.add_space(24.0);
            ui.label(RichText::new("Son kullanılanlar").strong());
        });

        let recent = self.config.recent_databases.clone();
        let mut open = None;
        if recent.is_empty() {
            ui.add_space(8.0);
            ui.vertical_centered(|ui| {
                ui.label(RichText::new("Henüz bir veritabanı açılmadı.").weak());
            });
        } else {
            ui.add_space(8.0);
            let width = ui.available_width().min(720.0);
            let margin = (ui.available_width() - width) / 2.0;
            ui.horizontal(|ui| {
                ui.add_space(margin.max(0.0));
                ui.vertical(|ui| {
                    for path in recent {
                        ui.horizontal(|ui| {
                            if ui
                                .selectable_label(
                                    false,
                                    path.file_name().unwrap_or_default().to_string_lossy(),
                                )
                                .on_hover_text(path.display().to_string())
                                .clicked()
                            {
                                open = Some(path.clone());
                            }
                            ui.label(
                                RichText::new(
                                    path.parent()
                                        .map(|parent| parent.display().to_string())
                                        .unwrap_or_default(),
                                )
                                .small()
                                .weak(),
                            );
                        });
                    }
                });
            });
        }
        if let Some(path) = open {
            self.open_database(path);
        }
    }

    fn show_empty_workspace(&mut self, ui: &mut egui::Ui) {
        let Some(catalog) = &self.catalog else {
            self.show_welcome(ui);
            return;
        };
        let tables = catalog
            .tables()
            .map(|table| table.name.clone())
            .collect::<Vec<_>>();
        let table_count = tables.len();
        let view_count = catalog.views().count();
        let index_count = catalog.indexes().count();
        let trigger_count = catalog.triggers().count();
        ui.add_space(20.0);
        ui.vertical_centered(|ui| {
            ui.label(RichText::new("Veritabanı hazır").heading());
            if let Some(path) = &self.db_path {
                ui.label(RichText::new(path.display().to_string()).small().weak());
            }
            ui.add_space(4.0);
            ui.label(format!(
                "{table_count} tablo · {view_count} view · {index_count} index · {trigger_count} trigger"
            ));
            ui.add_space(10.0);
            if ui.button("SQL konsolunu aç").clicked() {
                self.open_console();
            }
        });
        if !tables.is_empty() {
            ui.add_space(18.0);
            ui.label(RichText::new("Tablolar").strong());
            let mut open = None;
            let mut structure = None;
            egui::ScrollArea::vertical().show(ui, |ui| {
                for table in tables {
                    ui.horizontal(|ui| {
                        if ui.button(&table).clicked() {
                            open = Some(table.clone());
                        }
                        if ui.button("Yapı").clicked() {
                            structure = Some(table.clone());
                        }
                    });
                }
            });
            if let Some(table) = structure {
                self.open_structure(table);
            } else if let Some(table) = open {
                self.open_data(table);
            }
        }
    }

    fn show_dialogs(&mut self, context: &egui::Context) {
        if let Some(message) = &self.error {
            if dialogs::error(context, message) {
                self.error = None;
            }
        }
        if self.about && dialogs::about(context) {
            self.about = false;
        }
        if let Some(dialog) = &mut self.new_table {
            if let Some(outcome) = dialogs::new_table(context, dialog) {
                match outcome {
                    NewTableOutcome::Create(draft) => match create_table_sql(&draft) {
                        Ok(sql) => {
                            self.new_table = None;
                            self.execute_ddl(sql, None, "Tablo oluşturuldu.");
                        }
                        Err(message) => {
                            if let Some(dialog) = &mut self.new_table {
                                dialog.error = Some(message);
                            }
                        }
                    },
                    NewTableOutcome::Cancel => self.new_table = None,
                }
            }
        }
        if let Some(request) = &self.confirm_drop {
            let mut open = true;
            let mut confirm = false;
            let mut cancel = false;
            egui::Window::new("Nesneyi sil")
                .collapsible(false)
                .resizable(false)
                .open(&mut open)
                .show(context, |ui| {
                    ui.label(format!("{} kalıcı olarak silinecek.", request.name));
                    ui.horizontal(|ui| {
                        if ui
                            .add_enabled(!self.read_only, egui::Button::new("Sil"))
                            .clicked()
                        {
                            confirm = true;
                        }
                        if ui.button("İptal").clicked() {
                            cancel = true;
                        }
                    });
                });
            if confirm {
                let sql = format!(
                    "DROP {} {}",
                    drop_keyword(request.kind),
                    quote_identifier(&request.name)
                );
                self.confirm_drop = None;
                self.execute_ddl(sql, None, "Nesne silindi.");
            } else if cancel || !open {
                self.confirm_drop = None;
            }
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.poll_events();

        let open_shortcut =
            ui.input(|input| input.modifiers.command && input.key_pressed(egui::Key::O));
        if open_shortcut {
            self.open_file_dialog();
        }

        egui::Panel::top("menu-bar").show(ui, |ui| {
            self.show_menu(ui);
        });
        egui::Panel::bottom("status-bar").show(ui, |ui| {
            self.show_status(ui);
        });

        if self.catalog.is_some() {
            egui::Panel::left("sidebar")
                .resizable(true)
                .default_size(248.0)
                .min_size(180.0)
                .show(ui, |ui| {
                    self.show_sidebar(ui);
                });
        }

        egui::CentralPanel::default().show(ui, |ui| {
            if self.catalog.is_none() {
                self.show_welcome(ui);
                return;
            }
            self.show_tabs(ui);
            ui.separator();
            self.show_active_tab(ui);
        });

        self.show_dialogs(ui.ctx());
        ui.ctx().request_repaint_after(Duration::from_millis(60));
    }
}

fn create_table_sql(draft: &TableDraft) -> Result<String, String> {
    draft.create_sql()
}

fn drop_keyword(kind: ObjectKind) -> &'static str {
    match kind {
        ObjectKind::Table | ObjectKind::VirtualTable => "TABLE",
        ObjectKind::View => "VIEW",
        ObjectKind::Index => "INDEX",
        ObjectKind::Trigger => "TRIGGER",
    }
}

fn parse_rename(sql: &str) -> Option<(String, String)> {
    let upper = sql.to_ascii_uppercase();
    let position = upper.find(" RENAME TO ")?;
    let prefix = sql[..position].trim();
    if !prefix.to_ascii_uppercase().starts_with("ALTER TABLE ") {
        return None;
    }
    let old = prefix["ALTER TABLE ".len()..].trim();
    let new = sql[position + " RENAME TO ".len()..]
        .trim()
        .trim_end_matches(';')
        .trim();
    if old.is_empty() || new.is_empty() {
        return None;
    }
    Some((unquote_identifier(old), unquote_identifier(new)))
}

fn unquote_identifier(value: &str) -> String {
    let value = value.trim();
    if value.len() >= 2 {
        let bytes = value.as_bytes();
        let first = bytes[0] as char;
        let last = bytes[value.len() - 1] as char;
        if (first == '"' && last == '"')
            || (first == '\'' && last == '\'')
            || (first == '`' && last == '`')
        {
            return value[1..value.len() - 1]
                .replace(&format!("{first}{first}"), &first.to_string());
        }
        if first == '[' && last == ']' {
            return value[1..value.len() - 1].to_owned();
        }
    }
    value.to_owned()
}
