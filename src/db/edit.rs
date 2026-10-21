use crate::db::catalog::TableInfo;
use crate::db::identifier::quote_identifier;
use crate::db::value::SqlValue;
use rusqlite::{params_from_iter, Connection};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

#[derive(Clone, Debug)]
pub struct RowSelection {
    pub values: Vec<SqlValue>,
    pub row_id: Option<SqlValue>,
}

#[derive(Clone, Debug)]
pub struct ChangeResult {
    pub affected: usize,
    pub last_insert_rowid: Option<i64>,
    pub sql: String,
    pub elapsed: Duration,
}

pub fn update_cell(
    connection: &Connection,
    table: &TableInfo,
    row: &RowSelection,
    column: &str,
    new_value: SqlValue,
) -> Result<ChangeResult, String> {
    if !table.editable() {
        return Err("Bu nesne düzenlenemez.".to_owned());
    }
    let column_info = table
        .column(column)
        .ok_or_else(|| format!("Kolon bulunamadı: {column}"))?;
    if !column_info.editable() {
        return Err("Generated veya gizli kolon düzenlenemez.".to_owned());
    }

    let (where_clause, mut parameters) = row_predicate(table, row)?;
    parameters.insert(0, new_value);
    let sql = format!(
        "UPDATE {} SET {} = ?{}",
        quote_identifier(&table.name),
        quote_identifier(column),
        where_clause
    );

    let started = Instant::now();
    connection
        .execute_batch("SAVEPOINT x_lite_edit")
        .map_err(|error| error.to_string())?;
    let affected = match connection.execute(&sql, params_from_iter(parameters)) {
        Ok(affected) => affected,
        Err(error) => {
            let _ = connection.execute_batch("ROLLBACK TO x_lite_edit; RELEASE x_lite_edit");
            return Err(error.to_string());
        }
    };
    if affected != 1 {
        let _ = connection.execute_batch("ROLLBACK TO x_lite_edit; RELEASE x_lite_edit");
        return Err("Satır değişmiş veya silinmiş olabilir; güncelleme geri alındı.".to_owned());
    }
    connection
        .execute_batch("RELEASE x_lite_edit")
        .map_err(|error| error.to_string())?;

    Ok(ChangeResult {
        affected,
        last_insert_rowid: None,
        sql,
        elapsed: started.elapsed(),
    })
}

pub fn insert_row(
    connection: &Connection,
    table: &TableInfo,
    values: &[(String, SqlValue)],
) -> Result<ChangeResult, String> {
    if !table.editable() {
        return Err("Bu nesneye satır eklenemez.".to_owned());
    }

    for (column, _) in values {
        let info = table
            .column(column)
            .ok_or_else(|| format!("Kolon bulunamadı: {column}"))?;
        if !info.editable() {
            return Err(format!("{} kolonuna değer yazılamaz.", column));
        }
    }

    let sql = if values.is_empty() {
        format!(
            "INSERT INTO {} DEFAULT VALUES",
            quote_identifier(&table.name)
        )
    } else {
        let columns = values
            .iter()
            .map(|(column, _)| quote_identifier(column))
            .collect::<Vec<_>>()
            .join(", ");
        let placeholders = vec!["?"; values.len()].join(", ");
        format!(
            "INSERT INTO {} ({columns}) VALUES ({placeholders})",
            quote_identifier(&table.name)
        )
    };

    let started = Instant::now();
    connection
        .execute_batch("SAVEPOINT x_lite_edit")
        .map_err(|error| error.to_string())?;
    let parameters = values
        .iter()
        .map(|(_, value)| value.clone())
        .collect::<Vec<_>>();
    let affected = match connection.execute(&sql, params_from_iter(parameters)) {
        Ok(affected) => affected,
        Err(error) => {
            let _ = connection.execute_batch("ROLLBACK TO x_lite_edit; RELEASE x_lite_edit");
            return Err(error.to_string());
        }
    };
    let last_insert_rowid = Some(connection.last_insert_rowid());
    connection
        .execute_batch("RELEASE x_lite_edit")
        .map_err(|error| error.to_string())?;

    Ok(ChangeResult {
        affected,
        last_insert_rowid,
        sql,
        elapsed: started.elapsed(),
    })
}

pub fn delete_rows(
    connection: &Connection,
    table: &TableInfo,
    rows: &[RowSelection],
) -> Result<ChangeResult, String> {
    if rows.is_empty() {
        return Err("Silinecek satır seçilmedi.".to_owned());
    }
    if !table.editable() {
        return Err("Bu nesneden satır silinemez.".to_owned());
    }

    let started = Instant::now();
    connection
        .execute_batch("SAVEPOINT x_lite_delete")
        .map_err(|error| error.to_string())?;

    let mut affected_total = 0;
    let mut preview_sql = String::new();
    for row in rows {
        let (where_clause, parameters) = row_predicate(table, row)?;
        let sql = format!(
            "DELETE FROM {}{}",
            quote_identifier(&table.name),
            where_clause
        );
        if preview_sql.is_empty() {
            preview_sql = sql.clone();
        }
        let affected = match connection.execute(&sql, params_from_iter(parameters)) {
            Ok(affected) => affected,
            Err(error) => {
                let _ =
                    connection.execute_batch("ROLLBACK TO x_lite_delete; RELEASE x_lite_delete");
                return Err(error.to_string());
            }
        };
        if affected != 1 {
            let _ = connection.execute_batch("ROLLBACK TO x_lite_delete; RELEASE x_lite_delete");
            return Err("Satır değişmiş veya silinmiş olabilir; silme geri alındı.".to_owned());
        }
        affected_total += affected;
    }

    connection
        .execute_batch("RELEASE x_lite_delete")
        .map_err(|error| error.to_string())?;

    Ok(ChangeResult {
        affected: affected_total,
        last_insert_rowid: None,
        sql: preview_sql,
        elapsed: started.elapsed(),
    })
}

pub fn backup_database(connection: &Connection, destination: &Path) -> Result<PathBuf, String> {
    if destination.exists() {
        std::fs::remove_file(destination).map_err(|error| error.to_string())?;
    }
    if let Some(parent) = destination.parent() {
        std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    }
    connection
        .execute("VACUUM INTO ?1", [destination.to_string_lossy().as_ref()])
        .map_err(|error| error.to_string())?;
    Ok(destination.to_path_buf())
}

pub fn run_maintenance(connection: &Connection, statement: &str) -> Result<(), String> {
    connection
        .execute_batch(statement)
        .map_err(|error| error.to_string())
}

fn row_predicate(table: &TableInfo, row: &RowSelection) -> Result<(String, Vec<SqlValue>), String> {
    let mut clauses = Vec::new();
    let mut parameters = Vec::new();
    let visible = table.visible_columns().collect::<Vec<_>>();

    if row.values.len() != visible.len() {
        return Err("Satır kolon sayısı tablo şemasıyla uyuşmuyor.".to_owned());
    }

    if table.primary_key.is_empty() {
        let rowid = row
            .row_id
            .clone()
            .ok_or_else(|| "Bu satır için rowid bulunamadı.".to_owned())?;
        let alias = table
            .rowid_alias
            .as_deref()
            .ok_or_else(|| "Bu tablo rowid düzenlemesini desteklemiyor.".to_owned())?;
        clauses.push(format!("{} IS ?", quote_identifier(alias)));
        parameters.push(rowid);
    } else {
        for key in &table.primary_key {
            let index = visible
                .iter()
                .position(|column| &column.name == key)
                .ok_or_else(|| format!("PK kolonu görünür değil: {key}"))?;
            clauses.push(format!("{} IS ?", quote_identifier(key)));
            parameters.push(row.values[index].clone());
        }
    }

    for (index, column) in visible.iter().enumerate() {
        if table.primary_key.iter().any(|key| key == &column.name) {
            continue;
        }
        clauses.push(format!("{} IS ?", quote_identifier(&column.name)));
        parameters.push(row.values[index].clone());
    }

    Ok((format!(" WHERE {}", clauses.join(" AND ")), parameters))
}

#[cfg(test)]
mod tests {
    use super::{backup_database, delete_rows, insert_row, update_cell, RowSelection};
    use crate::db::catalog::load_table_info;
    use crate::db::value::SqlValue;
    use rusqlite::Connection;

    fn setup() -> Connection {
        let connection = Connection::open_in_memory().unwrap();
        connection
            .execute_batch(
                "CREATE TABLE users (id INTEGER PRIMARY KEY, name TEXT NOT NULL, score INTEGER);
                 INSERT INTO users (name, score) VALUES ('Ada', 10), ('Grace', 20);",
            )
            .unwrap();
        connection
    }

    #[test]
    fn updates_one_row_with_conflict_guard() {
        let connection = setup();
        let info = load_table_info(&connection, "users").unwrap().unwrap();
        let result = update_cell(
            &connection,
            &info,
            &RowSelection {
                values: vec![
                    SqlValue::Integer(1),
                    SqlValue::Text("Ada".to_owned()),
                    SqlValue::Integer(10),
                ],
                row_id: Some(SqlValue::Integer(1)),
            },
            "score",
            SqlValue::Integer(11),
        )
        .unwrap();
        assert_eq!(result.affected, 1);
        let score: i64 = connection
            .query_row("SELECT score FROM users WHERE id = 1", [], |row| row.get(0))
            .unwrap();
        assert_eq!(score, 11);
    }

    #[test]
    fn rejects_stale_row() {
        let connection = setup();
        let info = load_table_info(&connection, "users").unwrap().unwrap();
        connection
            .execute("UPDATE users SET name = 'Ada Lovelace' WHERE id = 1", [])
            .unwrap();
        let error = update_cell(
            &connection,
            &info,
            &RowSelection {
                values: vec![
                    SqlValue::Integer(1),
                    SqlValue::Text("Ada".to_owned()),
                    SqlValue::Integer(10),
                ],
                row_id: Some(SqlValue::Integer(1)),
            },
            "score",
            SqlValue::Integer(11),
        )
        .unwrap_err();
        assert!(error.contains("değişmiş"));
    }

    #[test]
    fn creates_consistent_backup() {
        let connection = setup();
        let directory = tempfile::tempdir().unwrap();
        let destination = directory.path().join("backup.sqlite");
        let written = backup_database(&connection, &destination).unwrap();
        assert_eq!(written, destination);
        let backup = Connection::open(&destination).unwrap();
        let count: i64 = backup
            .query_row("SELECT COUNT(*) FROM users", [], |row| row.get(0))
            .unwrap();
        assert_eq!(count, 2);
    }

    #[test]
    fn inserts_and_deletes() {
        let connection = setup();
        let info = load_table_info(&connection, "users").unwrap().unwrap();
        let inserted = insert_row(
            &connection,
            &info,
            &[
                ("name".to_owned(), SqlValue::Text("Linus".to_owned())),
                ("score".to_owned(), SqlValue::Integer(30)),
            ],
        )
        .unwrap();
        assert_eq!(inserted.affected, 1);
        let deleted = delete_rows(
            &connection,
            &info,
            &[RowSelection {
                values: vec![
                    SqlValue::Integer(3),
                    SqlValue::Text("Linus".to_owned()),
                    SqlValue::Integer(30),
                ],
                row_id: Some(SqlValue::Integer(3)),
            }],
        )
        .unwrap();
        assert_eq!(deleted.affected, 1);
    }
}
