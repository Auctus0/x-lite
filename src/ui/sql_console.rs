use crate::db::sql::{ScriptOutput, StatementOutput};
use eframe::egui::{self, Color32, Key, RichText};
use egui_extras::{Column, TableBuilder};

pub struct ConsoleTab {
    pub title: String,
    pub sql: String,
    pub output: Option<ScriptOutput>,
    pub selected_statement: usize,
    pub error: Option<String>,
    pub busy: bool,
    pub explain_mode: bool,
}

impl Default for ConsoleTab {
    fn default() -> Self {
        Self::new()
    }
}

impl ConsoleTab {
    pub fn new() -> Self {
        Self {
            title: "SQL".to_owned(),
            sql: "SELECT name, type FROM sqlite_schema ORDER BY name;".to_owned(),
            output: None,
            selected_statement: 0,
            error: None,
            busy: false,
            explain_mode: false,
        }
    }
}

pub enum ConsoleEffect {
    Execute(String),
    Explain(String),
    Cancel,
}

pub fn show(ui: &mut egui::Ui, tab: &mut ConsoleTab) -> Option<ConsoleEffect> {
    let mut effect = None;
    let run_shortcut = ui.input(|input| input.modifiers.command && input.key_pressed(Key::Enter));

    egui::Panel::top("sql-editor")
        .resizable(true)
        .default_size(220.0)
        .min_size(120.0)
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                let run_clicked = ui
                    .add_enabled(
                        !tab.busy,
                        egui::Button::new(RichText::new("Çalıştır").strong()),
                    )
                    .on_hover_text("Ctrl+Enter")
                    .clicked()
                    || run_shortcut;
                if run_clicked && !tab.sql.trim().is_empty() {
                    tab.error = None;
                    tab.busy = true;
                    tab.explain_mode = false;
                    effect = Some(ConsoleEffect::Execute(tab.sql.clone()));
                }
                if ui
                    .add_enabled(!tab.busy, egui::Button::new("Plan"))
                    .clicked()
                    && !tab.sql.trim().is_empty()
                {
                    tab.error = None;
                    tab.busy = true;
                    tab.explain_mode = true;
                    effect = Some(ConsoleEffect::Explain(tab.sql.clone()));
                }
                if tab.busy {
                    if ui.button("Durdur").clicked() {
                        effect = Some(ConsoleEffect::Cancel);
                    }
                    ui.spinner();
                }
                ui.separator();
                if ui.button("Temizle").clicked() {
                    tab.sql.clear();
                    tab.output = None;
                    tab.error = None;
                }
                if ui.button("Şablon").clicked() {
                    tab.sql = "SELECT * FROM table_name LIMIT 100;".to_owned();
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if let Some(output) = &tab.output {
                        ui.label(
                            RichText::new(format!(
                                "{:.1} ms",
                                output.elapsed.as_secs_f64() * 1000.0
                            ))
                            .small()
                            .weak(),
                        );
                    }
                });
            });
            ui.add_space(3.0);
            egui::ScrollArea::vertical()
                .id_salt("sql-editor-scroll")
                .show(ui, |ui| {
                    ui.add(
                        egui::TextEdit::multiline(&mut tab.sql)
                            .code_editor()
                            .desired_rows(10)
                            .desired_width(f32::INFINITY),
                    );
                });
        });

    if let Some(error) = &tab.error {
        ui.colored_label(Color32::from_rgb(226, 112, 112), error);
        ui.add_space(4.0);
    }

    let Some(output) = &tab.output else {
        ui.add_space(20.0);
        ui.vertical_centered(|ui| {
            ui.label(RichText::new("Sonuç yok").heading());
            ui.label("SQL yazıp Çalıştır'a basın. Sonuçlar burada görünecek.");
        });
        return effect;
    };

    if output.statements.is_empty() {
        ui.label("Komut çalıştırıldı, sonuç döndürmedi.");
        return effect;
    }

    tab.selected_statement = tab.selected_statement.min(output.statements.len() - 1);
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new("İfade").small().weak());
        egui::ComboBox::from_id_salt("statement-select")
            .selected_text(statement_label(
                tab.selected_statement,
                &output.statements[tab.selected_statement],
            ))
            .width(360.0)
            .show_ui(ui, |ui| {
                for (index, statement) in output.statements.iter().enumerate() {
                    ui.selectable_value(
                        &mut tab.selected_statement,
                        index,
                        statement_label(index, statement),
                    );
                }
            });
        if tab.explain_mode {
            ui.label(
                RichText::new("PLAN")
                    .small()
                    .color(Color32::from_rgb(112, 188, 154)),
            );
        }
    });
    ui.add_space(4.0);

    let statement = &output.statements[tab.selected_statement];
    show_statement(ui, statement);
    effect
}

fn show_statement(ui: &mut egui::Ui, statement: &StatementOutput) {
    if statement.columns.is_empty() {
        ui.label(format!(
            "{} etkilenen satır · {:.1} ms",
            statement.affected,
            statement.elapsed.as_secs_f64() * 1000.0
        ));
        ui.add_space(4.0);
        ui.label(RichText::new(&statement.sql).small().monospace().weak());
        return;
    }

    ui.label(
        RichText::new(format!(
            "{} satır · {:.1} ms",
            statement.rows.len(),
            statement.elapsed.as_secs_f64() * 1000.0
        ))
        .small()
        .weak(),
    );
    if statement.rows.is_empty() {
        ui.add_space(8.0);
        ui.label("Sonuç kümesi boş.");
        return;
    }
    if statement.truncated {
        ui.label(
            RichText::new("Sonuç satır sınırında kesildi.")
                .small()
                .color(Color32::from_rgb(214, 164, 92)),
        );
    }
    ui.add_space(2.0);

    let mut builder = TableBuilder::new(ui)
        .id_salt("sql-result")
        .striped(true)
        .resizable(true)
        .column(Column::exact(44.0));
    for _ in &statement.columns {
        builder = builder.column(
            Column::initial(160.0)
                .at_least(72.0)
                .clip(true)
                .resizable(true),
        );
    }
    builder
        .header(26.0, |mut header| {
            header.col(|ui| {
                ui.label(RichText::new("#").small().weak());
            });
            for column in &statement.columns {
                header.col(|ui| {
                    ui.label(RichText::new(column).strong());
                });
            }
        })
        .body(|body| {
            body.rows(24.0, statement.rows.len(), |mut row| {
                let index = row.index();
                row.col(|ui| {
                    ui.label(RichText::new((index + 1).to_string()).small().weak());
                });
                for value in &statement.rows[index] {
                    row.col(|ui| {
                        let text = if value.is_null() {
                            RichText::new("NULL")
                                .italics()
                                .color(Color32::from_rgb(120, 132, 148))
                        } else {
                            RichText::new(value.preview(300))
                        };
                        ui.add(egui::Label::new(text).truncate())
                            .on_hover_text(value.type_name());
                    });
                }
            });
        });
}

fn statement_label(index: usize, statement: &StatementOutput) -> String {
    let summary = statement
        .columns
        .first()
        .map(|_| format!("{} satır", statement.rows.len()))
        .unwrap_or_else(|| format!("{} etki", statement.affected));
    format!(
        "{}. {} · {}",
        index + 1,
        first_line(&statement.sql, 48),
        summary
    )
}

fn first_line(sql: &str, max: usize) -> String {
    let line = sql.lines().next().unwrap_or_default().trim();
    if line.chars().count() > max {
        let mut text = line.chars().take(max).collect::<String>();
        text.push('…');
        text
    } else {
        line.to_owned()
    }
}
