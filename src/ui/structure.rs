use crate::db::catalog::{ForeignKeyInfo, IndexInfo, TableInfo};
use crate::db::identifier::quote_identifier;
use crate::db::schema::{
    add_column_sql, create_index_sql, drop_column_sql, drop_index_sql, drop_table_sql,
    rename_column_sql, rename_table_sql, ColumnDraft,
};
use eframe::egui::{self, Color32, RichText};
use egui_extras::{Column, TableBuilder};

pub struct StructureTab {
    pub table: String,
    pub info: Option<TableInfo>,
    pub indexes: Vec<IndexInfo>,
    pub foreign_keys: Vec<ForeignKeyInfo>,
    pub loading: bool,
    pub message: Option<String>,
    pub ddl: String,
    pub show_ddl: bool,
    pub dialog: Option<StructureDialog>,
    pub confirm_drop_table: bool,
    pub confirm_drop_column: Option<String>,
    pub confirm_drop_index: Option<String>,
}

impl StructureTab {
    pub fn new(table: String) -> Self {
        Self {
            table,
            info: None,
            indexes: Vec::new(),
            foreign_keys: Vec::new(),
            loading: true,
            message: None,
            ddl: String::new(),
            show_ddl: false,
            dialog: None,
            confirm_drop_table: false,
            confirm_drop_column: None,
            confirm_drop_index: None,
        }
    }
}

pub enum StructureEffect {
    Reload,
    Execute(String),
    Rebuild {
        definition: String,
        columns: Vec<String>,
    },
}

pub enum StructureDialog {
    RenameTable {
        value: String,
        error: Option<String>,
    },
    RenameColumn {
        column: String,
        value: String,
        error: Option<String>,
    },
    AddColumn {
        draft: ColumnDraft,
        error: Option<String>,
    },
    CreateIndex {
        name: String,
        columns: String,
        unique: bool,
        error: Option<String>,
    },
    Rebuild {
        definition: String,
        error: Option<String>,
    },
}

pub fn show(ui: &mut egui::Ui, tab: &mut StructureTab, read_only: bool) -> Vec<StructureEffect> {
    let mut effects = Vec::new();

    ui.horizontal_wrapped(|ui| {
        ui.heading(&tab.table);
        if let Some(info) = &tab.info {
            ui.label(RichText::new(info_type(info)).small().weak());
        }
        if tab.loading {
            ui.spinner();
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui
                .add_enabled(!read_only, egui::Button::new("Tabloyu sil"))
                .clicked()
            {
                tab.confirm_drop_table = true;
            }
            if ui
                .add_enabled(
                    !read_only && tab.info.is_some(),
                    egui::Button::new("Yeniden adlandır"),
                )
                .clicked()
            {
                tab.dialog = Some(StructureDialog::RenameTable {
                    value: tab.table.clone(),
                    error: None,
                });
            }
            if ui
                .add_enabled(
                    !read_only && tab.info.is_some(),
                    egui::Button::new("Index oluştur"),
                )
                .clicked()
            {
                tab.dialog = Some(StructureDialog::CreateIndex {
                    name: String::new(),
                    columns: String::new(),
                    unique: false,
                    error: None,
                });
            }
            if ui
                .add_enabled(
                    !read_only && tab.info.is_some(),
                    egui::Button::new("Sütun ekle"),
                )
                .clicked()
            {
                tab.dialog = Some(StructureDialog::AddColumn {
                    draft: ColumnDraft {
                        type_name: "TEXT".to_owned(),
                        ..Default::default()
                    },
                    error: None,
                });
            }
            if ui
                .add_enabled(
                    !read_only && tab.info.is_some(),
                    egui::Button::new("Yeniden oluştur"),
                )
                .on_hover_text("Tip veya kısıt değişikliklerini veriyi koruyarak uygula")
                .clicked()
            {
                let definition = tab
                    .info
                    .as_ref()
                    .and_then(|info| info.sql.clone())
                    .unwrap_or_default();
                tab.dialog = Some(StructureDialog::Rebuild {
                    definition,
                    error: None,
                });
            }
            if ui.button("Yenile").clicked() {
                effects.push(StructureEffect::Reload);
            }
        });
    });

    if let Some(message) = &tab.message {
        ui.colored_label(Color32::from_rgb(112, 188, 154), message);
    }

    let Some(info) = &tab.info else {
        if tab.loading {
            ui.label("Yapı yükleniyor...");
        } else {
            ui.label("Tablo yapısı yüklenemedi.");
        }
        return effects;
    };

    let primary_key = if info.primary_key.is_empty() {
        "yok".to_owned()
    } else {
        info.primary_key.join(", ")
    };
    ui.horizontal_wrapped(|ui| {
        meta(ui, "Kolon", &info.columns.len().to_string());
        meta(ui, "PK", &primary_key);
        meta(ui, "Rowid", info.rowid_alias.as_deref().unwrap_or("yok"));
        meta(
            ui,
            "Mod",
            if info.without_rowid {
                "WITHOUT ROWID"
            } else {
                "rowid"
            },
        );
        meta(ui, "STRICT", if info.strict { "evet" } else { "hayır" });
    });

    ui.add_space(8.0);
    ui.horizontal(|ui| {
        ui.label(RichText::new("Kolonlar").strong());
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.selectable_label(tab.show_ddl, "DDL").clicked() {
                tab.show_ddl = !tab.show_ddl;
            }
        });
    });
    ui.add_space(2.0);

    let info = tab.info.clone().unwrap();
    let mut rename_column = None;
    let mut drop_column = None;

    TableBuilder::new(ui)
        .id_salt(("structure-columns", tab.table.as_str()))
        .striped(true)
        .resizable(true)
        .column(Column::exact(38.0))
        .column(Column::initial(220.0).at_least(120.0).clip(true))
        .column(Column::initial(130.0).at_least(80.0))
        .column(Column::initial(90.0).at_least(60.0))
        .column(Column::remainder().at_least(120.0))
        .column(Column::exact(126.0))
        .header(28.0, |mut header| {
            header.col(|ui| {
                ui.label(RichText::new("#").small().weak());
            });
            for title in ["Kolon", "Tip", "NULL", "Varsayılan"] {
                header.col(|ui| {
                    ui.label(RichText::new(title).strong());
                });
            }
            header.col(|ui| {
                ui.label(RichText::new("İşlem").small().weak());
            });
        })
        .body(|mut body| {
            for (index, column) in info.columns.iter().enumerate() {
                body.row(26.0, |mut row| {
                    row.col(|ui| {
                        ui.label(RichText::new((index + 1).to_string()).small().weak());
                    });
                    row.col(|ui| {
                        let mut label = RichText::new(&column.name);
                        if column.primary_key > 0 {
                            label = label.strong();
                        }
                        ui.label(label);
                        if column.primary_key > 0 {
                            ui.label(
                                RichText::new("PK")
                                    .small()
                                    .color(Color32::from_rgb(214, 164, 92)),
                            );
                        }
                        if column.generated() {
                            ui.label(RichText::new("GEN").small().weak());
                        }
                    });
                    row.col(|ui| {
                        ui.label(column.type_label());
                    });
                    row.col(|ui| {
                        ui.label(if column.not_null { "NOT NULL" } else { "NULL" });
                    });
                    row.col(|ui| {
                        ui.label(column.default_value.as_deref().unwrap_or("·"));
                    });
                    row.col(|ui| {
                        ui.horizontal(|ui| {
                            if ui
                                .add_enabled(!read_only, egui::Button::new("Ad").small())
                                .on_hover_text("Kolonu yeniden adlandır")
                                .clicked()
                            {
                                rename_column = Some(column.name.clone());
                            }
                            if ui
                                .add_enabled(
                                    !read_only && info.columns.len() > 1,
                                    egui::Button::new("Sil").small(),
                                )
                                .on_hover_text("Kolonu sil")
                                .clicked()
                            {
                                drop_column = Some(column.name.clone());
                            }
                        });
                    });
                });
            }
        });

    if let Some(column) = rename_column {
        tab.dialog = Some(StructureDialog::RenameColumn {
            column: column.clone(),
            value: column,
            error: None,
        });
    }
    if let Some(column) = drop_column {
        tab.confirm_drop_column = Some(column);
    }

    ui.add_space(8.0);
    ui.label(RichText::new("Index'ler").strong());
    if tab.indexes.is_empty() {
        ui.label(RichText::new("Index yok.").small().weak());
    } else {
        for index in &tab.indexes {
            ui.horizontal(|ui| {
                ui.label(RichText::new(&index.name).monospace());
                if index.unique {
                    ui.label(
                        RichText::new("UNIQUE")
                            .small()
                            .color(Color32::from_rgb(112, 188, 154)),
                    );
                }
                if index.partial {
                    ui.label(RichText::new("PARTIAL").small().weak());
                }
                ui.label(RichText::new(index.columns.join(", ")).small().weak());
                if index.origin == "c"
                    && ui
                        .add_enabled(!read_only, egui::Button::new("Sil").small())
                        .clicked()
                {
                    tab.confirm_drop_index = Some(index.name.clone());
                }
            });
        }
    }

    ui.add_space(8.0);
    ui.label(RichText::new("Foreign key'ler").strong());
    if tab.foreign_keys.is_empty() {
        ui.label(RichText::new("Foreign key yok.").small().weak());
    } else {
        for key in &tab.foreign_keys {
            ui.label(format!(
                "{} → {} ({})  ON DELETE {}  ON UPDATE {}",
                key.from,
                key.table,
                key.to.as_deref().unwrap_or("PK"),
                key.on_delete,
                key.on_update
            ));
        }
    }

    if tab.show_ddl {
        ui.add_space(10.0);
        ui.label(RichText::new("Şema SQL").strong());
        ui.add(
            egui::TextEdit::multiline(&mut tab.ddl)
                .code_editor()
                .desired_rows(6)
                .desired_width(f32::INFINITY),
        );
        ui.horizontal(|ui| {
            if ui
                .add_enabled(
                    !read_only && !tab.ddl.trim().is_empty(),
                    egui::Button::new("SQL uygula"),
                )
                .clicked()
            {
                effects.push(StructureEffect::Execute(tab.ddl.clone()));
            }
            if ui.button("Özgün SQL").clicked() {
                tab.ddl = info.sql.clone().unwrap_or_default();
            }
            ui.label(
                RichText::new("DDL işlemleri tek transaction içinde çalıştırılır.")
                    .small()
                    .weak(),
            );
        });
    }

    dialogs(ui, tab, read_only, &mut effects);

    if tab.confirm_drop_table {
        let message = format!("{} tablosu ve içindeki tüm satırlar silinecek.", tab.table);
        match confirm_dialog(ui, "Tabloyu sil", &message, read_only) {
            Some(true) => {
                tab.confirm_drop_table = false;
                effects.push(StructureEffect::Execute(drop_table_sql(&tab.table)));
            }
            Some(false) => tab.confirm_drop_table = false,
            None => {}
        }
    }

    if let Some(column) = tab.confirm_drop_column.clone() {
        let message = format!("{} kolonu silinecek.", column);
        match confirm_dialog(ui, "Kolonu sil", &message, read_only) {
            Some(true) => {
                tab.confirm_drop_column = None;
                effects.push(StructureEffect::Execute(drop_column_sql(
                    &tab.table, &column,
                )));
            }
            Some(false) => tab.confirm_drop_column = None,
            None => {}
        }
    }

    if let Some(index) = tab.confirm_drop_index.clone() {
        let message = format!("{} index'i silinecek.", index);
        match confirm_dialog(ui, "Index'i sil", &message, read_only) {
            Some(true) => {
                tab.confirm_drop_index = None;
                effects.push(StructureEffect::Execute(drop_index_sql(&index)));
            }
            Some(false) => tab.confirm_drop_index = None,
            None => {}
        }
    }

    effects
}

fn dialogs(
    ui: &mut egui::Ui,
    tab: &mut StructureTab,
    read_only: bool,
    effects: &mut Vec<StructureEffect>,
) {
    let Some(dialog) = &mut tab.dialog else {
        return;
    };
    let mut open = true;
    let mut apply = false;
    let mut close = false;

    match dialog {
        StructureDialog::RenameTable { value, error } => {
            egui::Window::new("Tabloyu yeniden adlandır")
                .collapsible(false)
                .resizable(false)
                .open(&mut open)
                .show(ui.ctx(), |ui| {
                    ui.add(egui::TextEdit::singleline(value).desired_width(280.0));
                    error_label(ui, error);
                    buttons(ui, read_only, &mut apply, &mut close);
                });
            if apply {
                let new_name = value.trim();
                if new_name.is_empty() {
                    *error = Some("Tablo adı boş olamaz.".to_owned());
                } else if new_name == tab.table {
                    close = true;
                } else {
                    effects.push(StructureEffect::Execute(rename_table_sql(
                        &tab.table, new_name,
                    )));
                    close = true;
                }
            }
        }
        StructureDialog::RenameColumn {
            column,
            value,
            error,
        } => {
            egui::Window::new("Kolonu yeniden adlandır")
                .collapsible(false)
                .resizable(false)
                .open(&mut open)
                .show(ui.ctx(), |ui| {
                    ui.label(RichText::new(&*column).monospace());
                    ui.add(egui::TextEdit::singleline(value).desired_width(280.0));
                    error_label(ui, error);
                    buttons(ui, read_only, &mut apply, &mut close);
                });
            if apply {
                let new_name = value.trim();
                if new_name.is_empty() {
                    *error = Some("Kolon adı boş olamaz.".to_owned());
                } else if new_name == column {
                    close = true;
                } else {
                    effects.push(StructureEffect::Execute(rename_column_sql(
                        &tab.table, column, new_name,
                    )));
                    close = true;
                }
            }
        }
        StructureDialog::AddColumn { draft, error } => {
            egui::Window::new("Sütun ekle")
                .collapsible(false)
                .resizable(false)
                .open(&mut open)
                .show(ui.ctx(), |ui| {
                    ui.horizontal(|ui| {
                        ui.label("Ad");
                        ui.add(egui::TextEdit::singleline(&mut draft.name).desired_width(200.0));
                    });
                    ui.horizontal(|ui| {
                        ui.label("Tip");
                        ui.add(
                            egui::TextEdit::singleline(&mut draft.type_name).desired_width(200.0),
                        );
                    });
                    ui.checkbox(&mut draft.not_null, "NOT NULL");
                    ui.horizontal(|ui| {
                        ui.label("Varsayılan");
                        let mut value = draft.default_value.clone().unwrap_or_default();
                        if ui
                            .add(egui::TextEdit::singleline(&mut value).desired_width(200.0))
                            .changed()
                        {
                            draft.default_value = if value.is_empty() { None } else { Some(value) };
                        }
                    });
                    error_label(ui, error);
                    buttons(ui, read_only, &mut apply, &mut close);
                });
            if apply {
                match add_column_sql(draft) {
                    Ok(template) => {
                        let sql = template.replace("{table}", &quote_identifier(&tab.table));
                        effects.push(StructureEffect::Execute(sql));
                        close = true;
                    }
                    Err(message) => *error = Some(message),
                }
            }
        }
        StructureDialog::Rebuild { definition, error } => {
            egui::Window::new("Tabloyu yeniden oluştur")
                .collapsible(false)
                .resizable(true)
                .default_size([560.0, 320.0])
                .open(&mut open)
                .show(ui.ctx(), |ui| {
                    ui.label(
                        RichText::new(
                            "Mevcut kolon adlarını koruyun. Veriler kopyalanır, ardından tablo yeniden oluşturulur; önce otomatik yedek alınır.",
                        )
                        .small()
                        .weak(),
                    );
                    ui.add(
                        egui::TextEdit::multiline(definition)
                            .code_editor()
                            .desired_rows(10)
                            .desired_width(f32::INFINITY),
                    );
                    error_label(ui, error);
                    buttons(ui, read_only, &mut apply, &mut close);
                });
            if apply {
                let columns = tab
                    .info
                    .as_ref()
                    .map(|info| {
                        info.columns
                            .iter()
                            .filter(|column| !column.generated())
                            .map(|column| column.name.clone())
                            .collect::<Vec<_>>()
                    })
                    .unwrap_or_default();
                if definition.trim().is_empty() {
                    *error = Some("CREATE TABLE tanımı boş olamaz.".to_owned());
                } else if columns.is_empty() {
                    *error = Some("Kopyalanacak kolon bulunamadı.".to_owned());
                } else {
                    effects.push(StructureEffect::Rebuild {
                        definition: definition.clone(),
                        columns,
                    });
                    close = true;
                }
            }
        }
        StructureDialog::CreateIndex {
            name,
            columns,
            unique,
            error,
        } => {
            egui::Window::new("Index oluştur")
                .collapsible(false)
                .resizable(false)
                .open(&mut open)
                .show(ui.ctx(), |ui| {
                    ui.horizontal(|ui| {
                        ui.label("Ad");
                        ui.add(
                            egui::TextEdit::singleline(name)
                                .desired_width(240.0)
                                .hint_text("boş bırakılabilir"),
                        );
                    });
                    ui.horizontal(|ui| {
                        ui.label("Kolonlar");
                        ui.add(
                            egui::TextEdit::singleline(columns)
                                .desired_width(240.0)
                                .hint_text("a, b, c"),
                        );
                    });
                    ui.checkbox(unique, "UNIQUE");
                    error_label(ui, error);
                    buttons(ui, read_only, &mut apply, &mut close);
                });
            if apply {
                let parsed = columns
                    .split(',')
                    .map(str::trim)
                    .filter(|column| !column.is_empty())
                    .map(ToOwned::to_owned)
                    .collect::<Vec<_>>();
                match create_index_sql(&tab.table, &parsed, Some(name.as_str()), *unique) {
                    Ok(sql) => {
                        effects.push(StructureEffect::Execute(sql));
                        close = true;
                    }
                    Err(message) => *error = Some(message),
                }
            }
        }
    }

    if close || !open {
        tab.dialog = None;
    }
}

fn confirm_dialog(ui: &mut egui::Ui, title: &str, message: &str, read_only: bool) -> Option<bool> {
    let mut open = true;
    let mut confirm = false;
    let mut cancel = false;
    egui::Window::new(title)
        .collapsible(false)
        .resizable(false)
        .open(&mut open)
        .show(ui.ctx(), |ui| {
            ui.label(message);
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(
                        !read_only,
                        egui::Button::new(
                            RichText::new("Sil").color(Color32::from_rgb(226, 112, 112)),
                        ),
                    )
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
        Some(true)
    } else if cancel || !open {
        Some(false)
    } else {
        None
    }
}

fn buttons(ui: &mut egui::Ui, read_only: bool, apply: &mut bool, close: &mut bool) {
    ui.horizontal(|ui| {
        if ui
            .add_enabled(!read_only, egui::Button::new("Uygula"))
            .clicked()
        {
            *apply = true;
        }
        if ui.button("İptal").clicked() {
            *close = true;
        }
    });
}

fn error_label(ui: &mut egui::Ui, error: &Option<String>) {
    if let Some(error) = error {
        ui.colored_label(Color32::from_rgb(226, 112, 112), error);
    }
}

fn meta(ui: &mut egui::Ui, label: &str, value: &str) {
    egui::Frame::new()
        .fill(ui.visuals().faint_bg_color)
        .corner_radius(5.0)
        .inner_margin(egui::Margin::symmetric(8, 3))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(label).small().weak());
                ui.label(RichText::new(value).small().strong());
            });
        });
}

fn info_type(info: &TableInfo) -> &'static str {
    if info.is_view {
        "VIEW"
    } else if info.is_virtual {
        "VIRTUAL TABLE"
    } else {
        "TABLE"
    }
}
