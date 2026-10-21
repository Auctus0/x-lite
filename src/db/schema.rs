use crate::db::catalog::TableInfo;
use crate::db::edit::backup_database;
use crate::db::identifier::quote_identifier;
use rusqlite::Connection;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Default)]
pub struct ForeignKeyDraft {
    pub table: String,
    pub column: String,
    pub on_delete: String,
    pub on_update: String,
}

#[derive(Clone, Debug, Default)]
pub struct ColumnDraft {
    pub name: String,
    pub type_name: String,
    pub not_null: bool,
    pub unique: bool,
    pub autoincrement: bool,
    pub default_value: Option<String>,
    pub check: Option<String>,
    pub foreign_key: Option<ForeignKeyDraft>,
}

#[derive(Clone, Debug, Default)]
pub struct TableDraft {
    pub name: String,
    pub columns: Vec<ColumnDraft>,
    pub primary_key: Vec<String>,
    pub without_rowid: bool,
    pub strict: bool,
}

impl TableDraft {
    pub fn create_sql(&self) -> Result<String, String> {
        if self.name.trim().is_empty() {
            return Err("Tablo adı boş olamaz.".to_owned());
        }
        if self.columns.is_empty() {
            return Err("En az bir kolon gerekli.".to_owned());
        }

        let autoincrement_count = self
            .columns
            .iter()
            .filter(|column| column.autoincrement)
            .count();
        if autoincrement_count > 1 {
            return Err("Yalnızca bir AUTOINCREMENT kolonu olabilir.".to_owned());
        }
        let inline_primary_key = autoincrement_count == 1;
        let mut definitions = Vec::with_capacity(self.columns.len() + 2);

        for column in &self.columns {
            if column.name.trim().is_empty() {
                return Err("Kolon adı boş olamaz.".to_owned());
            }
            let mut definition = format!(
                "{} {}",
                quote_identifier(column.name.trim()),
                column.type_name.trim()
            );
            if column.autoincrement {
                if !column.type_name.trim().eq_ignore_ascii_case("INTEGER") {
                    return Err("AUTOINCREMENT yalnızca INTEGER kolonda kullanılabilir.".to_owned());
                }
                definition.push_str(" PRIMARY KEY AUTOINCREMENT");
            }
            if column.not_null {
                definition.push_str(" NOT NULL");
            }
            if column.unique {
                definition.push_str(" UNIQUE");
            }
            if let Some(default) = &column.default_value {
                if !default.trim().is_empty() {
                    definition.push_str(" DEFAULT ");
                    definition.push_str(default.trim());
                }
            }
            if let Some(check) = &column.check {
                if !check.trim().is_empty() {
                    definition.push_str(" CHECK (");
                    definition.push_str(check.trim());
                    definition.push(')');
                }
            }
            if let Some(foreign_key) = &column.foreign_key {
                definition.push_str(&format!(
                    " REFERENCES {} ({})",
                    quote_identifier(&foreign_key.table),
                    quote_identifier(&foreign_key.column)
                ));
                if !foreign_key.on_delete.trim().is_empty() {
                    definition.push_str(" ON DELETE ");
                    definition.push_str(foreign_key.on_delete.trim());
                }
                if !foreign_key.on_update.trim().is_empty() {
                    definition.push_str(" ON UPDATE ");
                    definition.push_str(foreign_key.on_update.trim());
                }
            }
            definitions.push(definition);
        }

        if !inline_primary_key && !self.primary_key.is_empty() {
            definitions.push(format!(
                "PRIMARY KEY ({})",
                self.primary_key
                    .iter()
                    .map(|column| quote_identifier(column))
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
        }

        let mut sql = format!(
            "CREATE TABLE {} (\n    {}\n)",
            quote_identifier(self.name.trim()),
            definitions.join(",\n    ")
        );
        if self.without_rowid {
            sql.push_str(" WITHOUT ROWID");
        }
        if self.strict {
            sql.push_str(" STRICT");
        }
        Ok(sql)
    }
}

pub fn create_table(connection: &Connection, draft: &TableDraft) -> Result<String, String> {
    let sql = draft.create_sql()?;
    execute_ddl(connection, &sql)?;
    Ok(sql)
}

pub fn drop_table_sql(table: &str) -> String {
    format!("DROP TABLE {}", quote_identifier(table))
}

pub fn rename_table_sql(table: &str, new_name: &str) -> String {
    format!(
        "ALTER TABLE {} RENAME TO {}",
        quote_identifier(table),
        quote_identifier(new_name)
    )
}

pub fn add_column_sql(column: &ColumnDraft) -> Result<String, String> {
    if column.name.trim().is_empty() {
        return Err("Kolon adı boş olamaz.".to_owned());
    }
    let mut sql = format!(
        "ALTER TABLE {{table}} ADD COLUMN {} {}",
        quote_identifier(column.name.trim()),
        column.type_name.trim()
    );
    if column.not_null {
        sql.push_str(" NOT NULL");
    }
    if let Some(default) = &column.default_value {
        if !default.trim().is_empty() {
            sql.push_str(" DEFAULT ");
            sql.push_str(default.trim());
        }
    }
    Ok(sql)
}

pub fn add_column(
    connection: &Connection,
    table: &str,
    column: &ColumnDraft,
) -> Result<String, String> {
    let template = add_column_sql(column)?;
    let sql = template.replace("{table}", &quote_identifier(table));
    execute_ddl(connection, &sql)?;
    Ok(sql)
}

pub fn rename_column_sql(table: &str, column: &str, new_name: &str) -> String {
    format!(
        "ALTER TABLE {} RENAME COLUMN {} TO {}",
        quote_identifier(table),
        quote_identifier(column),
        quote_identifier(new_name)
    )
}

pub fn drop_column_sql(table: &str, column: &str) -> String {
    format!(
        "ALTER TABLE {} DROP COLUMN {}",
        quote_identifier(table),
        quote_identifier(column)
    )
}

pub fn set_not_null_sql(table: &str, column: &str, enabled: bool) -> String {
    format!(
        "ALTER TABLE {} ALTER COLUMN {} {} NOT NULL",
        quote_identifier(table),
        quote_identifier(column),
        if enabled { "SET" } else { "DROP" }
    )
}

pub fn create_index_sql(
    table: &str,
    columns: &[String],
    name: Option<&str>,
    unique: bool,
) -> Result<String, String> {
    if columns.is_empty() {
        return Err("Index için en az bir kolon gerekli.".to_owned());
    }
    let index_name = name
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .map(ToOwned::to_owned)
        .unwrap_or_else(|| format!("idx_{}_{}", table, columns.join("_")));
    Ok(format!(
        "CREATE {}INDEX {} ON {} ({})",
        if unique { "UNIQUE " } else { "" },
        quote_identifier(&index_name),
        quote_identifier(table),
        columns
            .iter()
            .map(|column| quote_identifier(column))
            .collect::<Vec<_>>()
            .join(", ")
    ))
}

pub fn create_index(
    connection: &Connection,
    table: &str,
    columns: &[String],
    name: Option<&str>,
    unique: bool,
) -> Result<String, String> {
    let sql = create_index_sql(table, columns, name, unique)?;
    execute_ddl(connection, &sql)?;
    Ok(sql)
}

pub fn drop_index_sql(name: &str) -> String {
    format!("DROP INDEX {}", quote_identifier(name))
}

pub fn create_view_sql(name: &str, select_sql: &str) -> String {
    format!(
        "CREATE VIEW {} AS {}",
        quote_identifier(name),
        select_sql.trim().trim_end_matches(';')
    )
}

pub fn drop_view_sql(name: &str) -> String {
    format!("DROP VIEW {}", quote_identifier(name))
}

pub fn create_trigger_sql(name: &str, body_sql: &str) -> String {
    body_sql
        .trim()
        .replace("{name}", &quote_identifier(name))
        .trim_end_matches(';')
        .to_owned()
}

pub fn drop_trigger_sql(name: &str) -> String {
    format!("DROP TRIGGER {}", quote_identifier(name))
}

pub fn execute_ddl(connection: &Connection, sql: &str) -> Result<(), String> {
    connection
        .execute_batch("SAVEPOINT x_lite_schema")
        .map_err(|error| error.to_string())?;
    match connection.execute_batch(sql) {
        Ok(()) => {
            connection
                .execute_batch("RELEASE x_lite_schema")
                .map_err(|error| error.to_string())?;
            Ok(())
        }
        Err(error) => {
            let _ = connection.execute_batch("ROLLBACK TO x_lite_schema; RELEASE x_lite_schema");
            Err(error.to_string())
        }
    }
}

pub fn supports_alter_not_null(connection: &Connection) -> bool {
    connection
        .query_row("SELECT sqlite_version()", [], |row| row.get::<_, String>(0))
        .map(|version| version_at_least(&version, 3, 53, 0))
        .unwrap_or(false)
}

pub fn foreign_key_check(connection: &Connection) -> Result<Vec<String>, String> {
    let mut statement = connection
        .prepare("PRAGMA foreign_key_check")
        .map_err(|error| error.to_string())?;
    let rows = statement
        .query_map([], |row| {
            Ok(format!(
                "table={} rowid={} parent={}",
                row.get::<_, String>(0)?,
                row.get::<_, i64>(1)?,
                row.get::<_, String>(2)?
            ))
        })
        .map_err(|error| error.to_string())?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(|error| error.to_string())?;
    Ok(rows)
}

pub fn integrity_check(connection: &Connection) -> Result<Vec<String>, String> {
    let mut statement = connection
        .prepare("PRAGMA integrity_check")
        .map_err(|error| error.to_string())?;
    let rows = statement
        .query_map([], |row| row.get::<_, String>(0))
        .map_err(|error| error.to_string())?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(|error| error.to_string())?;
    Ok(rows)
}

pub fn rebuild_table(
    connection: &Connection,
    table: &TableInfo,
    new_definition: &str,
    columns: &[String],
    backup_directory: &Path,
) -> Result<(String, PathBuf), String> {
    if columns.is_empty() {
        return Err("Kolon listesi boş olamaz.".to_owned());
    }
    if !connection.is_autocommit() {
        return Err("Tablo yeniden oluşturma açık bir transaction içinde yapılamaz.".to_owned());
    }

    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0);
    let backup_path = backup_directory.join(format!("{}-{stamp}.sqlite", table.name));
    backup_database(connection, &backup_path)?;

    let original_foreign_keys = connection
        .query_row("PRAGMA foreign_keys", [], |row| row.get::<_, i64>(0))
        .unwrap_or(0)
        != 0;
    connection
        .execute_batch("PRAGMA foreign_keys = OFF")
        .map_err(|error| error.to_string())?;

    let temp_name = format!("__x_lite_rebuild_{}", table.name);
    let definition = rename_definition(new_definition, &temp_name)?;

    let dependent_sql = connection
        .prepare("SELECT type, sql FROM sqlite_schema WHERE tbl_name = ?1 AND type IN ('index', 'trigger') AND sql IS NOT NULL")
        .map_err(|error| error.to_string())?
        .query_map([&table.name], |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)))
        .map_err(|error| error.to_string())?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(|error| error.to_string())?;

    let column_list = columns
        .iter()
        .map(|column| quote_identifier(column))
        .collect::<Vec<_>>()
        .join(", ");

    let mut script = String::new();
    script.push_str("BEGIN IMMEDIATE;\n");
    script.push_str(&definition);
    script.push_str(";\n");
    script.push_str(&format!(
        "INSERT INTO {} ({column_list}) SELECT {column_list} FROM {};\n",
        quote_identifier(&temp_name),
        quote_identifier(&table.name)
    ));
    script.push_str(&format!("DROP TABLE {};\n", quote_identifier(&table.name)));
    script.push_str(&format!(
        "ALTER TABLE {} RENAME TO {};\n",
        quote_identifier(&temp_name),
        quote_identifier(&table.name)
    ));
    for (_, sql) in &dependent_sql {
        script.push_str(sql.trim().trim_end_matches(';'));
        script.push_str(";\n");
    }

    if let Err(error) = connection.execute_batch(&script) {
        let _ = connection.execute_batch("ROLLBACK;");
        restore_foreign_keys(connection, original_foreign_keys);
        return Err(error.to_string());
    }

    let foreign_key_errors = foreign_key_check(connection)?;
    if !foreign_key_errors.is_empty() {
        let _ = connection.execute_batch("ROLLBACK;");
        restore_foreign_keys(connection, original_foreign_keys);
        return Err(format!(
            "Foreign key kontrolü başarısız: {}",
            foreign_key_errors.join("; ")
        ));
    }

    let integrity_errors = integrity_check(connection)?;
    if !integrity_errors.iter().all(|line| line == "ok") {
        let _ = connection.execute_batch("ROLLBACK;");
        restore_foreign_keys(connection, original_foreign_keys);
        return Err(format!(
            "Bütünlük kontrolü başarısız: {}",
            integrity_errors.join("; ")
        ));
    }

    if let Err(error) = connection.execute_batch("COMMIT;") {
        restore_foreign_keys(connection, original_foreign_keys);
        return Err(error.to_string());
    }

    restore_foreign_keys(connection, original_foreign_keys);

    Ok((script, backup_path))
}

fn restore_foreign_keys(connection: &Connection, enabled: bool) {
    let _ = connection.execute_batch(if enabled {
        "PRAGMA foreign_keys = ON"
    } else {
        "PRAGMA foreign_keys = OFF"
    });
}

fn rename_definition(definition: &str, temp_name: &str) -> Result<String, String> {
    let sql = definition.trim().trim_end_matches(';');
    let upper = sql.to_ascii_uppercase();
    let start = upper
        .find("CREATE TABLE")
        .ok_or_else(|| "Yeni tanım CREATE TABLE ile başlamalı.".to_owned())?
        + "CREATE TABLE".len();
    let mut index = start;
    let bytes = sql.as_bytes();
    while index < bytes.len() && bytes[index].is_ascii_whitespace() {
        index += 1;
    }
    if index >= bytes.len() {
        return Err("Yeni tanımda tablo adı bulunamadı.".to_owned());
    }

    let end = match bytes[index] as char {
        '"' => find_quoted_end(sql, index, '"'),
        '`' => find_quoted_end(sql, index, '`'),
        '[' => find_quoted_end(sql, index, ']'),
        _ => {
            let mut cursor = index;
            while cursor < bytes.len()
                && !bytes[cursor].is_ascii_whitespace()
                && bytes[cursor] != b'('
            {
                cursor += 1;
            }
            Some(cursor)
        }
    }
    .ok_or_else(|| "Yeni tanımda tablo adı çözümlenemedi.".to_owned())?;

    let mut rebuilt = String::with_capacity(sql.len() + temp_name.len());
    rebuilt.push_str(&sql[..index]);
    rebuilt.push_str(&quote_identifier(temp_name));
    rebuilt.push_str(&sql[end..]);
    Ok(rebuilt)
}

fn find_quoted_end(sql: &str, start: usize, closing: char) -> Option<usize> {
    let bytes = sql.as_bytes();
    let closing = closing as u8;
    let mut index = start + 1;
    while index < bytes.len() {
        if bytes[index] == closing {
            let doubled = index + 1 < bytes.len() && bytes[index + 1] == closing;
            if doubled {
                index += 2;
                continue;
            }
            return Some(index + 1);
        }
        index += 1;
    }
    None
}

fn version_at_least(version: &str, major: u32, minor: u32, patch: u32) -> bool {
    let mut parts = version.split('.');
    let parsed = (
        parts
            .next()
            .and_then(|part| part.parse::<u32>().ok())
            .unwrap_or(0),
        parts
            .next()
            .and_then(|part| part.parse::<u32>().ok())
            .unwrap_or(0),
        parts
            .next()
            .and_then(|part| part.parse::<u32>().ok())
            .unwrap_or(0),
    );
    parsed >= (major, minor, patch)
}

#[cfg(test)]
mod tests {
    use super::{
        create_index, create_table, execute_ddl, rebuild_table, supports_alter_not_null,
        ColumnDraft, TableDraft,
    };
    use crate::db::catalog::load_table_info;
    use rusqlite::Connection;

    #[test]
    fn creates_strict_table_with_pk() {
        let connection = Connection::open_in_memory().unwrap();
        let draft = TableDraft {
            name: "events".to_owned(),
            columns: vec![
                ColumnDraft {
                    name: "id".to_owned(),
                    type_name: "INTEGER".to_owned(),
                    not_null: true,
                    ..Default::default()
                },
                ColumnDraft {
                    name: "payload".to_owned(),
                    type_name: "TEXT".to_owned(),
                    ..Default::default()
                },
            ],
            primary_key: vec!["id".to_owned()],
            strict: true,
            ..Default::default()
        };
        create_table(&connection, &draft).unwrap();
        let sql: String = connection
            .query_row(
                "SELECT sql FROM sqlite_schema WHERE name = 'events'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert!(sql.contains("STRICT"));
        assert!(sql.contains("PRIMARY KEY"));
    }

    #[test]
    fn autoincrement_column_skips_table_primary_key() {
        let connection = Connection::open_in_memory().unwrap();
        let draft = TableDraft {
            name: "notes".to_owned(),
            columns: vec![
                ColumnDraft {
                    name: "id".to_owned(),
                    type_name: "INTEGER".to_owned(),
                    autoincrement: true,
                    ..Default::default()
                },
                ColumnDraft {
                    name: "body".to_owned(),
                    type_name: "TEXT".to_owned(),
                    ..Default::default()
                },
            ],
            primary_key: vec!["id".to_owned()],
            ..Default::default()
        };
        let sql = draft.create_sql().unwrap();
        assert_eq!(sql.matches("PRIMARY KEY").count(), 1);
        execute_ddl(&connection, &sql).unwrap();
        connection
            .execute("INSERT INTO notes (body) VALUES ('x')", [])
            .unwrap();
        let id: i64 = connection
            .query_row("SELECT id FROM notes", [], |row| row.get(0))
            .unwrap();
        assert_eq!(id, 1);
    }

    #[test]
    fn creates_index_and_rejects_empty_columns() {
        let connection = Connection::open_in_memory().unwrap();
        execute_ddl(&connection, "CREATE TABLE t (a TEXT, b TEXT);").unwrap();
        create_index(&connection, "t", &["a".to_owned()], Some("idx_t_a"), false).unwrap();
        let count: i64 = connection
            .query_row(
                "SELECT COUNT(*) FROM sqlite_schema WHERE name = 'idx_t_a'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(count, 1);
        assert!(create_index(&connection, "t", &[], None, false).is_err());
    }

    #[test]
    fn rebuilds_table_and_preserves_rows() {
        let connection = Connection::open_in_memory().unwrap();
        connection
            .execute_batch(
                "CREATE TABLE t (id INTEGER PRIMARY KEY, name TEXT);
                 INSERT INTO t (name) VALUES ('ada'), ('grace');",
            )
            .unwrap();
        let info = load_table_info(&connection, "t").unwrap().unwrap();
        let directory = tempfile::tempdir().unwrap();
        rebuild_table(
            &connection,
            &info,
            "CREATE TABLE t (id INTEGER PRIMARY KEY, name TEXT NOT NULL)",
            &["id".to_owned(), "name".to_owned()],
            directory.path(),
        )
        .unwrap();

        let updated = load_table_info(&connection, "t").unwrap().unwrap();
        assert!(updated.column("name").unwrap().not_null);
        let count: i64 = connection
            .query_row("SELECT COUNT(*) FROM t", [], |row| row.get(0))
            .unwrap();
        assert_eq!(count, 2);
        let foreign_keys: i64 = connection
            .query_row("PRAGMA foreign_keys", [], |row| row.get(0))
            .unwrap();
        assert_eq!(foreign_keys, 1);
    }

    #[test]
    fn rebuild_rolls_back_invalid_data() {
        let connection = Connection::open_in_memory().unwrap();
        connection
            .execute_batch(
                "CREATE TABLE t (id INTEGER PRIMARY KEY, name TEXT);
                 INSERT INTO t (name) VALUES (NULL);",
            )
            .unwrap();
        let info = load_table_info(&connection, "t").unwrap().unwrap();
        let directory = tempfile::tempdir().unwrap();
        let result = rebuild_table(
            &connection,
            &info,
            "CREATE TABLE t (id INTEGER PRIMARY KEY, name TEXT NOT NULL)",
            &["id".to_owned(), "name".to_owned()],
            directory.path(),
        );
        assert!(result.is_err());
        let count: i64 = connection
            .query_row("SELECT COUNT(*) FROM t", [], |row| row.get(0))
            .unwrap();
        assert_eq!(count, 1);
        let foreign_keys: i64 = connection
            .query_row("PRAGMA foreign_keys", [], |row| row.get(0))
            .unwrap();
        assert_eq!(foreign_keys, 1);
    }

    #[test]
    fn detects_new_not_null_syntax() {
        let connection = Connection::open_in_memory().unwrap();
        let _ = supports_alter_not_null(&connection);
    }
}
