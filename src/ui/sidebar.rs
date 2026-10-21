use crate::db::catalog::{DatabaseCatalog, DbObject, ObjectKind};
use eframe::egui::{self, Color32, RichText};

pub struct SidebarState {
    pub search: String,
    pub show_views: bool,
    pub show_indexes: bool,
    pub show_triggers: bool,
}

impl Default for SidebarState {
    fn default() -> Self {
        Self {
            search: String::new(),
            show_views: true,
            show_indexes: false,
            show_triggers: false,
        }
    }
}

pub enum SidebarAction {
    OpenData(String),
    OpenStructure(String),
    NewTable,
    OpenSql,
    RefreshCatalog,
    Backup,
    Maintenance(&'static str),
    DropObject { name: String, kind: ObjectKind },
}

pub fn show(
    ui: &mut egui::Ui,
    catalog: Option<&DatabaseCatalog>,
    state: &mut SidebarState,
    active_table: Option<&str>,
    read_only: bool,
) -> Option<SidebarAction> {
    let mut action = None;
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        ui.label(RichText::new("X-Lite").heading().strong());
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if read_only {
                ui.label(
                    RichText::new("SALT OKUNUR")
                        .small()
                        .color(Color32::from_rgb(214, 164, 92)),
                );
            }
        });
    });
    ui.add_space(6.0);

    ui.horizontal(|ui| {
        if ui.button("SQL").clicked() {
            action = Some(SidebarAction::OpenSql);
        }
        if ui
            .add_enabled(!read_only, egui::Button::new("Yeni tablo"))
            .clicked()
        {
            action = Some(SidebarAction::NewTable);
        }
        if ui.button("Yenile").clicked() {
            action = Some(SidebarAction::RefreshCatalog);
        }
    });

    ui.add_space(6.0);
    ui.add(
        egui::TextEdit::singleline(&mut state.search)
            .hint_text("Nesne ara")
            .desired_width(f32::INFINITY),
    );
    ui.add_space(4.0);

    let Some(catalog) = catalog else {
        ui.label(RichText::new("Veritabanı açılmadı.").weak());
        return action;
    };

    if let Some(path) = catalog.path.file_name() {
        ui.label(RichText::new(path.to_string_lossy()).strong());
        ui.label(
            RichText::new(format!(
                "{} · {}",
                catalog.sqlite_version,
                format_size(catalog.file_size)
            ))
            .small()
            .weak(),
        )
        .on_hover_text(catalog.path.display().to_string());
    }

    ui.add_space(6.0);
    ui.separator();

    let query = state.search.trim().to_ascii_lowercase();
    let matches = |object: &DbObject| {
        query.is_empty()
            || object.name.to_ascii_lowercase().contains(&query)
            || object.table_name.to_ascii_lowercase().contains(&query)
    };

    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let tables = catalog
                .tables()
                .filter(|object| matches(object))
                .collect::<Vec<_>>();
            section(ui, "Tablolar", tables.len(), true, |ui| {
                if tables.is_empty() {
                    ui.label(RichText::new("Eşleşen tablo yok.").small().weak());
                }
                for object in tables {
                    object_row(ui, object, active_table, read_only, &mut action);
                }
            });

            let views = catalog
                .views()
                .filter(|object| matches(object))
                .collect::<Vec<_>>();
            if ui
                .selectable_label(state.show_views, format!("View'lar ({})", views.len()))
                .clicked()
            {
                state.show_views = !state.show_views;
            }
            if state.show_views {
                if views.is_empty() {
                    ui.label(RichText::new("View yok.").small().weak());
                }
                for object in views {
                    object_row(ui, object, active_table, read_only, &mut action);
                }
            }

            let indexes = catalog
                .indexes()
                .filter(|object| matches(object))
                .collect::<Vec<_>>();
            if ui
                .selectable_label(state.show_indexes, format!("Index'ler ({})", indexes.len()))
                .clicked()
            {
                state.show_indexes = !state.show_indexes;
            }
            if state.show_indexes {
                for object in indexes {
                    let response = ui.selectable_label(
                        false,
                        format!("  {} · {}", object.name, object.table_name),
                    );
                    if response.clicked() {
                        action = Some(SidebarAction::OpenStructure(object.table_name.clone()));
                    }
                }
            }

            let triggers = catalog
                .triggers()
                .filter(|object| matches(object))
                .collect::<Vec<_>>();
            if ui
                .selectable_label(
                    state.show_triggers,
                    format!("Trigger'lar ({})", triggers.len()),
                )
                .clicked()
            {
                state.show_triggers = !state.show_triggers;
            }
            if state.show_triggers {
                for object in triggers {
                    let response = ui.selectable_label(
                        false,
                        format!("  {} · {}", object.name, object.table_name),
                    );
                    if response.clicked() {
                        action = Some(SidebarAction::OpenStructure(object.table_name.clone()));
                    }
                }
            }
        });

    ui.separator();
    ui.horizontal_wrapped(|ui| {
        if ui.button("Yedekle").clicked() {
            action = Some(SidebarAction::Backup);
        }
        if ui.button("Bütünlük").clicked() {
            action = Some(SidebarAction::Maintenance("PRAGMA integrity_check"));
        }
    });
    ui.add_space(6.0);
    action
}

fn section(
    ui: &mut egui::Ui,
    title: &str,
    count: usize,
    default_open: bool,
    contents: impl FnOnce(&mut egui::Ui),
) {
    egui::CollapsingHeader::new(format!("{title} ({count})"))
        .default_open(default_open)
        .show(ui, contents);
}

fn object_row(
    ui: &mut egui::Ui,
    object: &DbObject,
    active_table: Option<&str>,
    read_only: bool,
    action: &mut Option<SidebarAction>,
) {
    let kind = match object.kind {
        ObjectKind::Table => "T",
        ObjectKind::View => "V",
        ObjectKind::VirtualTable => "S",
        ObjectKind::Index => "I",
        ObjectKind::Trigger => "G",
    };
    let active = active_table == Some(object.name.as_str());
    let response = ui
        .horizontal(|ui| {
            ui.label(RichText::new(kind).small().weak().monospace());
            ui.selectable_label(active, &object.name)
        })
        .inner;
    if response.clicked() {
        *action = Some(SidebarAction::OpenData(object.name.clone()));
    }
    if response.double_clicked() {
        *action = Some(SidebarAction::OpenStructure(object.name.clone()));
    }
    response.context_menu(|ui| {
        if ui.button("Veriyi aç").clicked() {
            *action = Some(SidebarAction::OpenData(object.name.clone()));
            ui.close();
        }
        if ui.button("Yapıyı aç").clicked() {
            *action = Some(SidebarAction::OpenStructure(object.name.clone()));
            ui.close();
        }
        ui.separator();
        let drop_label = match object.kind {
            ObjectKind::Table | ObjectKind::VirtualTable => "Tabloyu sil",
            ObjectKind::View => "View'ı sil",
            ObjectKind::Index => "Index'i sil",
            ObjectKind::Trigger => "Trigger'ı sil",
        };
        if ui
            .add_enabled(!read_only, egui::Button::new(drop_label))
            .clicked()
        {
            *action = Some(SidebarAction::DropObject {
                name: object.name.clone(),
                kind: object.kind,
            });
            ui.close();
        }
    });
}

pub fn format_size(bytes: u64) -> String {
    if bytes >= 1024 * 1024 * 1024 {
        format!("{:.1} GB", bytes as f64 / (1024.0 * 1024.0 * 1024.0))
    } else if bytes >= 1024 * 1024 {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    } else if bytes >= 1024 {
        format!("{:.1} KB", bytes as f64 / 1024.0)
    } else {
        format!("{bytes} B")
    }
}
