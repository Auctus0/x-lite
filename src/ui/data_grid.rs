use crate::db::catalog::TableInfo;
use crate::db::edit::RowSelection;
use crate::db::query::{Filter, FilterOperator, Page, SortSpec};
use crate::db::value::{SqlValue, ValueKind};
use eframe::egui::{self, Color32, RichText, Sense};
use egui_extras::{Column, TableBuilder};

pub struct DataTab {
    pub table: String,
    pub info: Option<TableInfo>,
    pub page: Option<Page>,
    pub total: Option<u64>,
    pub offset: usize,
    pub page_size: usize,
    pub filters: Vec<Filter>,
    pub sort: Option<SortSpec>,
    pub selected: Option<usize>,
    pub loading: bool,
    pub filter_editor: Option<FilterEditor>,
    pub cell_editor: Option<CellEditor>,
    pub insert_editor: Option<InsertEditor>,
    pub confirm_delete: bool,
    pub message: Option<String>,
}

impl DataTab {
    pub fn new(table: String, page_size: usize) -> Self {
        Self {
            table,
            info: None,
            page: None,
            total: None,
            offset: 0,
            page_size,
            filters: Vec::new(),
            sort: None,
            selected: None,
            loading: true,
            filter_editor: None,
            cell_editor: None,
            insert_editor: None,
            confirm_delete: false,
            message: None,
        }
    }
}

pub struct FilterEditor {
    pub column: String,
    pub operator: FilterOperator,
    pub value: String,
    pub error: Option<String>,
}

pub struct CellEditor {
    pub row_index: usize,
    pub column_index: usize,
    pub column: String,
    pub kind: ValueKind,
    pub null: bool,
    pub text: String,
    pub error: Option<String>,
}

pub struct InsertEditor {
    pub fields: Vec<InsertField>,
    pub error: Option<String>,
}

pub struct InsertField {
    pub column: String,
    pub kind: ValueKind,
    pub include: bool,
    pub null: bool,
    pub text: String,
}

pub enum GridEffect {
    Reload,
    Update {
        row: RowSelection,
        column: String,
        value: SqlValue,
    },
    Insert {
        values: Vec<(String, SqlValue)>,
    },
    Delete {
        rows: Vec<RowSelection>,
    },
}

pub fn show(ui: &mut egui::Ui, tab: &mut DataTab, read_only: bool) -> Vec<GridEffect> {
    let mut effects = Vec::new();
    let editable = !read_only && tab.info.as_ref().is_some_and(TableInfo::editable);

    toolbar(ui, tab, editable, &mut effects);
    ui.add_space(4.0);

    if !tab.filters.is_empty() {
        filter_chips(ui, tab, &mut effects);
        ui.add_space(4.0);
    }

    if let Some(message) = &tab.message {
        ui.colored_label(Color32::from_rgb(214, 164, 92), message);
        ui.add_space(2.0);
    }

    if tab.loading && tab.page.is_none() {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label("Satırlar yükleniyor...");
        });
        return effects;
    }

    let Some(page) = &tab.page else {
        ui.label("Bu tablo için veri yüklenemedi.");
        return effects;
    };

    if page.rows.is_empty() {
        ui.add_space(18.0);
        ui.vertical_centered(|ui| {
            ui.label(RichText::new("Gösterilecek satır yok").heading());
            ui.label(if tab.filters.is_empty() {
                "Tablo boş veya bu sayfada kayıt bulunmuyor."
            } else {
                "Filtreye uyan kayıt bulunamadı."
            });
            if !tab.filters.is_empty() && ui.button("Filtreleri temizle").clicked() {
                tab.filters.clear();
                tab.offset = 0;
                effects.push(GridEffect::Reload);
            }
        });
        return effects;
    }

    let type_labels = tab
        .info
        .as_ref()
        .map(|info| {
            page.columns
                .iter()
                .map(|name| {
                    info.column(name)
                        .map(|column| column.type_label().to_owned())
                        .unwrap_or_default()
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_else(|| vec![String::new(); page.columns.len()]);

    let sort = tab.sort.clone();
    let selected = tab.selected;
    let offset = tab.offset;
    let mut clicked_row = None;
    let mut open_cell = None;
    let mut sort_change = None;

    let mut builder = TableBuilder::new(ui)
        .id_salt(("data-table", tab.table.as_str()))
        .striped(true)
        .resizable(true)
        .sense(Sense::click())
        .column(Column::exact(48.0));

    for _ in &page.columns {
        builder = builder.column(
            Column::initial(190.0)
                .at_least(100.0)
                .clip(true)
                .resizable(true),
        );
    }

    builder
        .header(30.0, |mut header| {
            header.col(|ui| {
                ui.label(RichText::new("#").small().weak());
            });
            for (index, name) in page.columns.iter().enumerate() {
                header.col(|ui| {
                    let arrow = match &sort {
                        Some(sort) if sort.column == *name => {
                            if sort.descending {
                                " v"
                            } else {
                                " ^"
                            }
                        }
                        _ => "",
                    };
                    let label = format!("{name}{arrow}");
                    let response = ui
                        .add(egui::Label::new(RichText::new(label).strong()).sense(Sense::click()));
                    if response.clicked() {
                        sort_change = Some(name.clone());
                    }
                    response
                        .on_hover_text(format!("Sıralamak için tıklayın: {}", type_labels[index]));
                });
            }
        })
        .body(|body| {
            body.rows(25.0, page.rows.len(), |mut row| {
                let row_index = row.index();
                row.set_selected(selected == Some(row_index));
                row.col(|ui| {
                    let number = offset + row_index + 1;
                    ui.label(RichText::new(number.to_string()).small().weak());
                });
                for (column_index, value) in page.rows[row_index].iter().enumerate() {
                    row.col(|ui| {
                        let text = match value {
                            SqlValue::Null => RichText::new("NULL")
                                .italics()
                                .color(Color32::from_rgb(120, 132, 148)),
                            SqlValue::Blob(_) => RichText::new(value.preview(180))
                                .color(Color32::from_rgb(183, 144, 212)),
                            _ => RichText::new(value.preview(240)),
                        };
                        let response =
                            ui.add(egui::Label::new(text).truncate().sense(Sense::click()));
                        if response.clicked() {
                            clicked_row = Some(row_index);
                        }
                        if response.double_clicked() {
                            clicked_row = Some(row_index);
                            open_cell = Some((row_index, column_index));
                        }
                        if value.byte_len() > 200 {
                            response.on_hover_text(format!(
                                "{} · {} bayt",
                                value.type_name(),
                                value.byte_len()
                            ));
                        }
                    });
                }
            });
        });

    if let Some(row_index) = clicked_row {
        tab.selected = Some(row_index);
    }

    if let Some(column) = sort_change {
        tab.sort = match &tab.sort {
            Some(current) if current.column == column => {
                if current.descending {
                    None
                } else {
                    Some(SortSpec {
                        column,
                        descending: true,
                    })
                }
            }
            _ => Some(SortSpec {
                column,
                descending: false,
            }),
        };
        tab.offset = 0;
        effects.push(GridEffect::Reload);
    }

    if let Some((row_index, column_index)) = open_cell {
        if editable {
            open_cell_editor(tab, row_index, column_index);
        }
    }

    footer(ui, tab, &mut effects);
    dialogs(ui, tab, editable, &mut effects);
    effects
}

fn toolbar(ui: &mut egui::Ui, tab: &mut DataTab, editable: bool, effects: &mut Vec<GridEffect>) {
    ui.horizontal_wrapped(|ui| {
        if ui.button("Yenile").clicked() {
            effects.push(GridEffect::Reload);
        }
        if ui
            .add_enabled(editable, egui::Button::new("Satır ekle"))
            .clicked()
        {
            open_insert_editor(tab);
        }
        let can_delete = editable && tab.selected.is_some();
        if ui
            .add_enabled(can_delete, egui::Button::new("Satırı sil"))
            .clicked()
        {
            tab.confirm_delete = true;
        }
        if ui.button("Filtre").clicked() {
            open_filter_editor(tab);
        }
        if !tab.filters.is_empty() && ui.button("Filtreleri temizle").clicked() {
            tab.filters.clear();
            tab.offset = 0;
            effects.push(GridEffect::Reload);
        }

        ui.separator();
        let count = tab
            .total
            .map(|total| format!("{total} kayıt"))
            .unwrap_or_else(|| "kayıt sayısı bilinmiyor".to_owned());
        ui.label(RichText::new(count).small());
        if let Some(page) = &tab.page {
            ui.label(
                RichText::new(format!("{:.1} ms", page.elapsed.as_secs_f64() * 1000.0))
                    .small()
                    .weak(),
            );
        }
        if tab.loading {
            ui.spinner();
        }
    });
}

fn filter_chips(ui: &mut egui::Ui, tab: &mut DataTab, effects: &mut Vec<GridEffect>) {
    let mut remove = None;
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new("Filtre:").small().weak());
        for (index, filter) in tab.filters.iter().enumerate() {
            let text = if filter.operator.needs_value() {
                format!(
                    "{} {} {}",
                    filter.column,
                    filter.operator.label(),
                    filter.value.preview(40)
                )
            } else {
                format!("{} {}", filter.column, filter.operator.label())
            };
            egui::Frame::new()
                .fill(ui.visuals().faint_bg_color)
                .corner_radius(5.0)
                .inner_margin(egui::Margin::symmetric(8, 3))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(text).small());
                        if ui.small_button("x").clicked() {
                            remove = Some(index);
                        }
                    });
                });
        }
    });
    if let Some(index) = remove {
        tab.filters.remove(index);
        tab.offset = 0;
        effects.push(GridEffect::Reload);
    }
}

fn footer(ui: &mut egui::Ui, tab: &mut DataTab, effects: &mut Vec<GridEffect>) {
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        let total = tab.total.unwrap_or_else(|| {
            tab.page
                .as_ref()
                .map(|page| tab.offset as u64 + page.rows.len() as u64)
                .unwrap_or(0)
        });
        let page_size = tab.page_size.max(1) as u64;
        let page_number = tab.offset as u64 / page_size + 1;
        let page_count = total.div_ceil(page_size).max(1);

        if ui
            .add_enabled(tab.offset > 0, egui::Button::new("Önceki"))
            .clicked()
        {
            tab.offset = tab.offset.saturating_sub(tab.page_size);
            tab.selected = None;
            effects.push(GridEffect::Reload);
        }
        if ui
            .add_enabled(
                tab.offset as u64 + page_size < total,
                egui::Button::new("Sonraki"),
            )
            .clicked()
        {
            tab.offset += tab.page_size;
            tab.selected = None;
            effects.push(GridEffect::Reload);
        }
        ui.label(format!("Sayfa {page_number} / {page_count}"));
        ui.separator();
        ui.label(RichText::new("Sayfa boyutu").small().weak());
        let mut size = tab.page_size;
        egui::ComboBox::from_id_salt(("page-size", tab.table.as_str()))
            .selected_text(size.to_string())
            .width(72.0)
            .show_ui(ui, |ui| {
                for option in [50usize, 100, 200, 500, 1000] {
                    ui.selectable_value(&mut size, option, option.to_string());
                }
            });
        if size != tab.page_size {
            tab.page_size = size;
            tab.offset = 0;
            tab.selected = None;
            effects.push(GridEffect::Reload);
        }
    });
}

fn dialogs(ui: &mut egui::Ui, tab: &mut DataTab, editable: bool, effects: &mut Vec<GridEffect>) {
    let info_snapshot = tab.info.clone();
    let page_snapshot = tab.page.clone();
    if let Some(editor) = &mut tab.filter_editor {
        let mut open = true;
        let mut apply = false;
        let mut close = false;
        egui::Window::new("Filtre ekle")
            .collapsible(false)
            .resizable(false)
            .open(&mut open)
            .show(ui.ctx(), |ui| {
                let columns = tab
                    .info
                    .as_ref()
                    .map(|info| {
                        info.visible_columns()
                            .map(|column| column.name.clone())
                            .collect::<Vec<_>>()
                    })
                    .unwrap_or_default();
                if !columns.iter().any(|column| column == &editor.column) {
                    editor.column = columns.first().cloned().unwrap_or_default();
                }
                egui::ComboBox::from_id_salt("filter-column")
                    .selected_text(editor.column.as_str())
                    .show_ui(ui, |ui| {
                        for column in &columns {
                            ui.selectable_value(&mut editor.column, column.clone(), column);
                        }
                    });
                egui::ComboBox::from_id_salt("filter-operator")
                    .selected_text(editor.operator.label())
                    .show_ui(ui, |ui| {
                        for operator in FilterOperator::ALL {
                            ui.selectable_value(&mut editor.operator, operator, operator.label());
                        }
                    });
                if editor.operator.needs_value() {
                    ui.add(
                        egui::TextEdit::singleline(&mut editor.value)
                            .hint_text("Değer")
                            .desired_width(260.0),
                    );
                }
                if let Some(error) = &editor.error {
                    ui.colored_label(Color32::from_rgb(226, 112, 112), error);
                }
                ui.horizontal(|ui| {
                    if ui.button("Uygula").clicked() {
                        apply = true;
                    }
                    if ui.button("İptal").clicked() {
                        close = true;
                    }
                });
            });
        if apply {
            match build_filter(info_snapshot.as_ref(), editor) {
                Ok(filter) => {
                    tab.filters.push(filter);
                    tab.offset = 0;
                    tab.filter_editor = None;
                    effects.push(GridEffect::Reload);
                }
                Err(error) => editor.error = Some(error),
            }
        } else if close || !open {
            tab.filter_editor = None;
        }
    }

    if let Some(editor) = &mut tab.cell_editor {
        let mut open = true;
        let mut save = false;
        let mut close = false;
        egui::Window::new(format!("Hücre düzenle: {}", editor.column))
            .collapsible(false)
            .resizable(false)
            .open(&mut open)
            .show(ui.ctx(), |ui| {
                ui.label(RichText::new(editor.kind.label()).small().weak());
                ui.checkbox(&mut editor.null, "NULL");
                let text_edit = egui::TextEdit::multiline(&mut editor.text)
                    .desired_rows(4)
                    .desired_width(420.0)
                    .code_editor();
                ui.add_enabled(!editor.null, text_edit);
                if let Some(error) = &editor.error {
                    ui.colored_label(Color32::from_rgb(226, 112, 112), error);
                }
                ui.horizontal(|ui| {
                    if ui.button("Kaydet").clicked() {
                        save = true;
                    }
                    if ui.button("İptal").clicked() {
                        close = true;
                    }
                });
            });
        if save {
            match cell_value(editor) {
                Ok(value) => {
                    if let Some(row) = row_selection(page_snapshot.as_ref(), editor.row_index) {
                        effects.push(GridEffect::Update {
                            row,
                            column: editor.column.clone(),
                            value,
                        });
                        tab.cell_editor = None;
                    } else {
                        editor.error = Some("Satır artık mevcut değil.".to_owned());
                    }
                }
                Err(error) => editor.error = Some(error),
            }
        } else if close || !open {
            tab.cell_editor = None;
        }
    }

    if let Some(editor) = &mut tab.insert_editor {
        let mut open = true;
        let mut save = false;
        let mut close = false;
        egui::Window::new("Satır ekle")
            .collapsible(false)
            .resizable(true)
            .default_width(460.0)
            .open(&mut open)
            .show(ui.ctx(), |ui| {
                egui::ScrollArea::vertical()
                    .max_height(420.0)
                    .show(ui, |ui| {
                        for field in &mut editor.fields {
                            ui.horizontal(|ui| {
                                ui.checkbox(&mut field.include, "");
                                ui.label(RichText::new(&field.column).strong());
                                ui.label(RichText::new(field.kind.label()).small().weak());
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        ui.checkbox(&mut field.null, "NULL");
                                    },
                                );
                            });
                            ui.add_enabled(
                                field.include && !field.null,
                                egui::TextEdit::singleline(&mut field.text)
                                    .hint_text(if field.kind == ValueKind::Blob {
                                        "HEX baytları"
                                    } else {
                                        "Değer"
                                    })
                                    .desired_width(f32::INFINITY),
                            );
                            ui.add_space(4.0);
                        }
                    });
                if let Some(error) = &editor.error {
                    ui.colored_label(Color32::from_rgb(226, 112, 112), error);
                }
                ui.horizontal(|ui| {
                    if ui.button("Ekle").clicked() {
                        save = true;
                    }
                    if ui.button("İptal").clicked() {
                        close = true;
                    }
                });
            });
        if save {
            match insert_values(editor) {
                Ok(values) => {
                    effects.push(GridEffect::Insert { values });
                    tab.insert_editor = None;
                }
                Err(error) => editor.error = Some(error),
            }
        } else if close || !open {
            tab.insert_editor = None;
        }
    }

    if tab.confirm_delete {
        let mut open = true;
        let mut confirm = false;
        egui::Window::new("Satırı sil")
            .collapsible(false)
            .resizable(false)
            .open(&mut open)
            .show(ui.ctx(), |ui| {
                ui.label("Seçili satır kalıcı olarak silinecek. Devam edilsin mi?");
                ui.horizontal(|ui| {
                    if ui.add_enabled(editable, egui::Button::new("Sil")).clicked() {
                        confirm = true;
                    }
                    if ui.button("İptal").clicked() {
                        tab.confirm_delete = false;
                    }
                });
            });
        if confirm {
            if let Some(index) = tab.selected {
                if let Some(row) = row_selection(page_snapshot.as_ref(), index) {
                    effects.push(GridEffect::Delete { rows: vec![row] });
                    tab.confirm_delete = false;
                    tab.selected = None;
                }
            } else {
                tab.confirm_delete = false;
            }
        } else if !open {
            tab.confirm_delete = false;
        }
    }
}

fn open_filter_editor(tab: &mut DataTab) {
    let column = tab
        .info
        .as_ref()
        .and_then(|info| {
            info.visible_columns()
                .next()
                .map(|column| column.name.clone())
        })
        .unwrap_or_default();
    tab.filter_editor = Some(FilterEditor {
        column,
        operator: FilterOperator::Contains,
        value: String::new(),
        error: None,
    });
}

fn build_filter(info: Option<&TableInfo>, editor: &FilterEditor) -> Result<Filter, String> {
    let info = info.ok_or_else(|| "Tablo bilgisi yok.".to_owned())?;
    let column = info
        .column(&editor.column)
        .ok_or_else(|| "Kolon seçilmedi.".to_owned())?;
    let value = if editor.operator == FilterOperator::Contains {
        SqlValue::Text(editor.value.clone())
    } else if editor.operator.needs_value() {
        let kind = if editor.value.trim().is_empty() {
            ValueKind::Text
        } else {
            column.kind()
        };
        SqlValue::from_editor_text(kind, &editor.value).map_err(|error| error.to_string())?
    } else {
        SqlValue::Null
    };
    Ok(Filter {
        column: editor.column.clone(),
        operator: editor.operator,
        value,
    })
}

fn open_cell_editor(tab: &mut DataTab, row_index: usize, column_index: usize) {
    let Some(page) = &tab.page else {
        return;
    };
    let Some(value) = page
        .rows
        .get(row_index)
        .and_then(|row| row.get(column_index))
    else {
        return;
    };
    let Some(column_name) = page.columns.get(column_index) else {
        return;
    };
    let column = tab.info.as_ref().and_then(|info| info.column(column_name));
    let kind = if value.is_null() {
        column
            .map(|column| column.kind())
            .unwrap_or(ValueKind::Text)
    } else {
        ValueKind::from_value(value)
    };
    tab.cell_editor = Some(CellEditor {
        row_index,
        column_index,
        column: column_name.clone(),
        kind,
        null: value.is_null(),
        text: value.editor_text(),
        error: None,
    });
}

fn open_insert_editor(tab: &mut DataTab) {
    let Some(info) = &tab.info else {
        return;
    };
    let fields = info
        .visible_columns()
        .filter(|column| column.editable())
        .map(|column| {
            let auto =
                column.primary_key > 0 && column.declared_type.eq_ignore_ascii_case("INTEGER");
            InsertField {
                column: column.name.clone(),
                kind: column.kind(),
                include: !auto,
                null: false,
                text: String::new(),
            }
        })
        .collect();
    tab.insert_editor = Some(InsertEditor {
        fields,
        error: None,
    });
}

fn cell_value(editor: &CellEditor) -> Result<SqlValue, String> {
    if editor.null {
        return Ok(SqlValue::Null);
    }
    SqlValue::from_editor_text(editor.kind, &editor.text).map_err(|error| error.to_string())
}

fn insert_values(editor: &InsertEditor) -> Result<Vec<(String, SqlValue)>, String> {
    let mut values = Vec::new();
    for field in &editor.fields {
        if !field.include {
            continue;
        }
        let value = if field.null {
            SqlValue::Null
        } else {
            SqlValue::from_editor_text(field.kind, &field.text)
                .map_err(|error| error.to_string())?
        };
        values.push((field.column.clone(), value));
    }
    Ok(values)
}

fn row_selection(page: Option<&Page>, row_index: usize) -> Option<RowSelection> {
    let page = page?;
    let values = page.rows.get(row_index)?.clone();
    let row_id = page.row_ids.get(row_index).cloned().flatten();
    Some(RowSelection { values, row_id })
}
