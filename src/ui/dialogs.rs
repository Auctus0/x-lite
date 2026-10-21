use crate::db::schema::{ColumnDraft, TableDraft};
use eframe::egui::{self, Color32, RichText};

pub fn error(context: &egui::Context, message: &str) -> bool {
    let mut open = true;
    let mut close = false;
    egui::Window::new("Hata")
        .collapsible(false)
        .resizable(true)
        .default_width(480.0)
        .open(&mut open)
        .show(context, |ui| {
            ui.colored_label(Color32::from_rgb(226, 112, 112), message);
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if ui.button("Kapat").clicked() {
                    close = true;
                }
                if ui.button("Kopyala").clicked() {
                    context.copy_text(message.to_owned());
                }
            });
        });
    close || !open
}

pub fn about(context: &egui::Context) -> bool {
    let mut open = true;
    let mut close = false;
    egui::Window::new("X-Lite Hakkında")
        .collapsible(false)
        .resizable(false)
        .open(&mut open)
        .show(context, |ui| {
            ui.heading("X-Lite");
            ui.label(format!("Sürüm {}", env!("CARGO_PKG_VERSION")));
            ui.add_space(4.0);
            ui.label("Rust ve egui ile geliştirilmiş yerel SQLite çalışma alanı.");
            ui.add_space(6.0);
            ui.label("MIT lisansı altında yayınlanır.");
            ui.add_space(6.0);
            ui.hyperlink_to(
                "github.com/Auctus0/x-lite",
                "https://github.com/Auctus0/x-lite",
            );
            ui.add_space(8.0);
            if ui.button("Kapat").clicked() {
                close = true;
            }
        });
    close || !open
}

pub struct NewTableDialog {
    pub name: String,
    pub rows: Vec<NewColumn>,
    pub without_rowid: bool,
    pub strict: bool,
    pub error: Option<String>,
}

pub struct NewColumn {
    pub name: String,
    pub type_name: String,
    pub not_null: bool,
    pub primary_key: bool,
    pub autoincrement: bool,
}

impl Default for NewTableDialog {
    fn default() -> Self {
        Self {
            name: String::new(),
            rows: vec![
                NewColumn {
                    name: "id".to_owned(),
                    type_name: "INTEGER".to_owned(),
                    not_null: true,
                    primary_key: true,
                    autoincrement: true,
                },
                NewColumn {
                    name: String::new(),
                    type_name: "TEXT".to_owned(),
                    not_null: false,
                    primary_key: false,
                    autoincrement: false,
                },
            ],
            without_rowid: false,
            strict: false,
            error: None,
        }
    }
}

pub enum NewTableOutcome {
    Create(TableDraft),
    Cancel,
}

pub fn new_table(context: &egui::Context, state: &mut NewTableDialog) -> Option<NewTableOutcome> {
    let mut open = true;
    let mut outcome = None;
    egui::Window::new("Yeni tablo")
        .collapsible(false)
        .resizable(true)
        .default_width(560.0)
        .open(&mut open)
        .show(context, |ui| {
            ui.horizontal(|ui| {
                ui.label("Tablo adı");
                ui.add(egui::TextEdit::singleline(&mut state.name).desired_width(280.0));
            });
            ui.add_space(4.0);
            ui.label(RichText::new("Kolonlar").strong());
            egui::Grid::new("new-table-columns")
                .num_columns(6)
                .spacing([8.0, 6.0])
                .striped(true)
                .show(ui, |ui| {
                    ui.label(RichText::new("Ad").small().weak());
                    ui.label(RichText::new("Tip").small().weak());
                    ui.label(RichText::new("PK").small().weak());
                    ui.label(RichText::new("NOT NULL").small().weak());
                    ui.label(RichText::new("AUTOINC").small().weak());
                    ui.label("");
                    ui.end_row();
                    let mut remove = None;
                    let row_count = state.rows.len();
                    for (index, row) in state.rows.iter_mut().enumerate() {
                        ui.add(egui::TextEdit::singleline(&mut row.name).desired_width(160.0));
                        ui.add(egui::TextEdit::singleline(&mut row.type_name).desired_width(110.0));
                        ui.checkbox(&mut row.primary_key, "");
                        ui.checkbox(&mut row.not_null, "");
                        ui.checkbox(&mut row.autoincrement, "");
                        if ui
                            .add_enabled(row_count > 1, egui::Button::new("Sil").small())
                            .clicked()
                        {
                            remove = Some(index);
                        }
                        ui.end_row();
                    }
                    if let Some(index) = remove {
                        state.rows.remove(index);
                    }
                });
            if ui.button("Kolon ekle").clicked() {
                state.rows.push(NewColumn {
                    name: String::new(),
                    type_name: "TEXT".to_owned(),
                    not_null: false,
                    primary_key: false,
                    autoincrement: false,
                });
            }
            ui.add_space(4.0);
            ui.checkbox(&mut state.without_rowid, "WITHOUT ROWID");
            ui.checkbox(&mut state.strict, "STRICT");
            if let Some(error) = &state.error {
                ui.colored_label(Color32::from_rgb(226, 112, 112), error);
            }
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if ui.button("Oluştur").clicked() {
                    match build_draft(state) {
                        Ok(draft) => outcome = Some(NewTableOutcome::Create(draft)),
                        Err(error) => state.error = Some(error),
                    }
                }
                if ui.button("İptal").clicked() {
                    outcome = Some(NewTableOutcome::Cancel);
                }
            });
        });
    if !open && outcome.is_none() {
        outcome = Some(NewTableOutcome::Cancel);
    }
    outcome
}

fn build_draft(state: &NewTableDialog) -> Result<TableDraft, String> {
    if state.name.trim().is_empty() {
        return Err("Tablo adı boş olamaz.".to_owned());
    }
    if state.rows.is_empty() {
        return Err("En az bir kolon gerekli.".to_owned());
    }
    let mut columns = Vec::new();
    let mut primary_key = Vec::new();
    for row in &state.rows {
        if row.name.trim().is_empty() {
            return Err("Kolon adı boş olamaz.".to_owned());
        }
        if row.autoincrement && !row.primary_key {
            return Err("AUTOINCREMENT için kolon PK olmalı.".to_owned());
        }
        if row.primary_key {
            primary_key.push(row.name.trim().to_owned());
        }
        columns.push(ColumnDraft {
            name: row.name.trim().to_owned(),
            type_name: row.type_name.trim().to_owned(),
            not_null: row.not_null,
            autoincrement: row.autoincrement,
            ..Default::default()
        });
    }
    Ok(TableDraft {
        name: state.name.trim().to_owned(),
        columns,
        primary_key,
        without_rowid: state.without_rowid,
        strict: state.strict,
    })
}
