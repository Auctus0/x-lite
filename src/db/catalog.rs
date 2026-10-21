use crate::db::identifier::quote_identifier;
use crate::db::value::SqlValue;
use rusqlite::{Connection, OptionalExtension};
use std::path::PathBuf;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ObjectKind {
    Table,
    View,
    VirtualTable,
    Index,
    Trigger,
}

impl ObjectKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Table => "Tablo",
            Self::View => "View",
            Self::VirtualTable => "Sanal tablo",
            Self::Index => "Index",
            Self::Trigger => "Trigger",
        }
    }

    pub fn from_schema_type(kind: &str, sql: Option<&str>) -> Self {
        if kind == "view" {
            return Self::View;
        }
        if kind == "index" {
            return Self::Index;
        }
        if kind == "trigger" {
            return Self::Trigger;
        }
        if sql.is_some_and(|sql| {
            sql.trim_start()
                .to_ascii_uppercase()
                .starts_with("CREATE VIRTUAL TABLE")
        }) {
            return Self::VirtualTable;
        }
        Self::Table
    }
}

#[derive(Clone, Debug)]
pub struct DbObject {
    pub name: String,
    pub table_name: String,
    pub kind: ObjectKind,
    pub sql: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub struct DatabaseCatalog {
    pub path: PathBuf,
    pub sqlite_version: String,
    pub objects: Vec<DbObject>,
    pub file_size: u64,
}

impl DatabaseCatalog {
    pub fn tables(&self) -> impl Iterator<Item = &DbObject> {
        self.objects
            .iter()
            .filter(|object| matches!(object.kind, ObjectKind::Table | ObjectKind::VirtualTable))
    }

    pub fn views(&self) -> impl Iterator<Item = &DbObject> {
        self.objects
            .iter()
            .filter(|object| object.kind == ObjectKind::View)
    }

    pub fn indexes(&self) -> impl Iterator<Item = &DbObject> {
        self.objects
            .iter()
            .filter(|object| object.kind == ObjectKind::Index)
    }

    pub fn triggers(&self) -> impl Iterator<Item = &DbObject> {
        self.objects
            .iter()
            .filter(|object| object.kind == ObjectKind::Trigger)
    }

    pub fn table(&self, name: &str) -> Option<&DbObject> {
        self.objects.iter().find(|object| {
            object.name == name
                && matches!(
                    object.kind,
                    ObjectKind::Table | ObjectKind::VirtualTable | ObjectKind::View
                )
        })
    }

    pub fn find(&self, name: &str) -> Option<&DbObject> {
        self.objects.iter().find(|object| object.name == name)
    }
}

#[derive(Clone, Debug)]
pub struct ColumnInfo {
    pub cid: i64,
    pub name: String,
    pub declared_type: String,
    pub not_null: bool,
    pub default_value: Option<String>,
    pub primary_key: i64,
    pub hidden: i64,
}

impl ColumnInfo {
    pub fn editable(&self) -> bool {
        self.hidden == 0
    }

    pub fn generated(&self) -> bool {
        self.hidden == 2 || self.hidden == 3
    }

    pub fn kind(&self) -> crate::db::value::ValueKind {
        crate::db::value::ValueKind::inferred(&self.declared_type)
    }

    pub fn type_label(&self) -> &str {
        if self.declared_type.is_empty() {
            "ANY"
        } else {
            &self.declared_type
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct TableInfo {
    pub schema: String,
    pub name: String,
    pub sql: Option<String>,
    pub columns: Vec<ColumnInfo>,
    pub primary_key: Vec<String>,
    pub without_rowid: bool,
    pub strict: bool,
    pub is_view: bool,
    pub is_virtual: bool,
    pub rowid_alias: Option<String>,
}

impl TableInfo {
    pub fn editable(&self) -> bool {
        !self.is_view
            && !self.is_virtual
            && (!self.primary_key.is_empty() || self.rowid_alias.is_some())
    }

    pub fn column(&self, name: &str) -> Option<&ColumnInfo> {
        self.columns.iter().find(|column| column.name == name)
    }

    pub fn visible_columns(&self) -> impl Iterator<Item = &ColumnInfo> {
        self.columns.iter().filter(|column| column.hidden != 1)
    }

    pub fn row_identity(&self) -> Option<RowIdentity> {
        if !self.primary_key.is_empty() {
            Some(RowIdentity::PrimaryKey(self.primary_key.clone()))
        } else {
            self.rowid_alias.clone().map(RowIdentity::Rowid)
        }
    }
}

#[derive(Clone, Debug)]
pub enum RowIdentity {
    PrimaryKey(Vec<String>),
    Rowid(String),
}

#[derive(Clone, Debug)]
pub struct ForeignKeyInfo {
    pub id: i64,
    pub table: String,
    pub from: String,
    pub to: Option<String>,
    pub on_update: String,
    pub on_delete: String,
}

#[derive(Clone, Debug)]
pub struct IndexInfo {
    pub name: String,
    pub unique: bool,
    pub origin: String,
    pub partial: bool,
    pub columns: Vec<String>,
    pub sql: Option<String>,
}

pub fn load_catalog(connection: &Connection, path: PathBuf) -> rusqlite::Result<DatabaseCatalog> {
    let sqlite_version = connection.query_row("SELECT sqlite_version()", [], |row| row.get(0))?;
    let mut statement = connection.prepare(
        "SELECT type, name, tbl_name, sql
         FROM sqlite_schema
         WHERE name NOT LIKE 'sqlite_%'
         ORDER BY CASE type WHEN 'table' THEN 0 WHEN 'view' THEN 1 WHEN 'index' THEN 2 ELSE 3 END, name COLLATE NOCASE",
    )?;

    let objects = statement
        .query_map([], |row| {
            let kind: String = row.get(0)?;
            let name: String = row.get(1)?;
            let table_name: String = row.get(2)?;
            let sql: Option<String> = row.get(3)?;
            Ok(DbObject {
                kind: ObjectKind::from_schema_type(&kind, sql.as_deref()),
                name,
                table_name,
                sql,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;

    let file_size = std::fs::metadata(&path)
        .map(|metadata| metadata.len())
        .unwrap_or(0);

    Ok(DatabaseCatalog {
        path,
        sqlite_version,
        objects,
        file_size,
    })
}

pub fn load_table_info(connection: &Connection, name: &str) -> rusqlite::Result<Option<TableInfo>> {
    let schema_row = connection
        .query_row(
            "SELECT type, sql FROM sqlite_schema WHERE name = ?1 AND type IN ('table', 'view')",
            [name],
            |row| Ok((row.get::<_, String>(0)?, row.get::<_, Option<String>>(1)?)),
        )
        .optional()?;

    let Some((schema_type, sql)) = schema_row else {
        return Ok(None);
    };

    let mut statement =
        connection.prepare(&format!("PRAGMA table_xinfo({})", quote_identifier(name)))?;
    let columns = statement
        .query_map([], |row| {
            Ok(ColumnInfo {
                cid: row.get(0)?,
                name: row.get(1)?,
                declared_type: row.get(2)?,
                not_null: row.get::<_, i64>(3)? != 0,
                default_value: row.get(4)?,
                primary_key: row.get(5)?,
                hidden: row.get(6)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;

    let table_list = connection
        .query_row(
            "SELECT wr, strict, type FROM pragma_table_list WHERE schema = 'main' AND name = ?1",
            [name],
            |row| {
                Ok((
                    row.get::<_, i64>(0)? != 0,
                    row.get::<_, i64>(1)? != 0,
                    row.get::<_, String>(2)?,
                ))
            },
        )
        .optional()?;

    let without_rowid = table_list.as_ref().is_some_and(|row| row.0);
    let strict = table_list.as_ref().is_some_and(|row| row.1);
    let is_virtual = table_list.as_ref().is_some_and(|row| row.2 == "virtual")
        || sql.as_deref().is_some_and(|sql| {
            sql.trim_start()
                .to_ascii_uppercase()
                .starts_with("CREATE VIRTUAL TABLE")
        });
    let is_view = schema_type == "view";

    let mut primary_key = columns
        .iter()
        .filter(|column| column.primary_key > 0)
        .map(|column| (column.primary_key, column.name.clone()))
        .collect::<Vec<_>>();
    primary_key.sort_by_key(|(position, _)| *position);
    let primary_key = primary_key
        .into_iter()
        .map(|(_, name)| name)
        .collect::<Vec<_>>();

    let rowid_alias = if without_rowid || is_view {
        None
    } else {
        choose_rowid_alias(&columns)
    };

    Ok(Some(TableInfo {
        schema: "main".to_owned(),
        name: name.to_owned(),
        sql,
        columns,
        primary_key,
        without_rowid,
        strict,
        is_view,
        is_virtual,
        rowid_alias,
    }))
}

pub fn load_foreign_keys(
    connection: &Connection,
    table: &str,
) -> rusqlite::Result<Vec<ForeignKeyInfo>> {
    let mut statement = connection.prepare(&format!(
        "PRAGMA foreign_key_list({})",
        quote_identifier(table)
    ))?;
    let rows = statement
        .query_map([], |row| {
            Ok(ForeignKeyInfo {
                id: row.get(0)?,
                table: row.get(2)?,
                from: row.get(3)?,
                to: row.get(4)?,
                on_update: row.get(5)?,
                on_delete: row.get(6)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows)
}

pub fn load_indexes(connection: &Connection, table: &str) -> rusqlite::Result<Vec<IndexInfo>> {
    let mut statement =
        connection.prepare(&format!("PRAGMA index_list({})", quote_identifier(table)))?;
    let raw = statement
        .query_map([], |row| {
            Ok((
                row.get::<_, String>(1)?,
                row.get::<_, i64>(2)? != 0,
                row.get::<_, String>(3)?,
                row.get::<_, i64>(4)? != 0,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;

    let mut indexes = Vec::with_capacity(raw.len());
    for (name, unique, origin, partial) in raw {
        let mut info =
            connection.prepare(&format!("PRAGMA index_info({})", quote_identifier(&name)))?;
        let columns = info
            .query_map([], |row| row.get::<_, Option<String>>(2))?
            .collect::<rusqlite::Result<Vec<_>>>()?
            .into_iter()
            .flatten()
            .collect::<Vec<_>>();
        let sql = connection
            .query_row(
                "SELECT sql FROM sqlite_schema WHERE type = 'index' AND name = ?1",
                [&name],
                |row| row.get(0),
            )
            .optional()?;
        indexes.push(IndexInfo {
            name,
            unique,
            origin,
            partial,
            columns,
            sql,
        });
    }
    Ok(indexes)
}

pub fn value_at(row: &rusqlite::Row<'_>, index: usize) -> rusqlite::Result<SqlValue> {
    Ok(SqlValue::from_ref(row.get_ref(index)?))
}

fn choose_rowid_alias(columns: &[ColumnInfo]) -> Option<String> {
    ["rowid", "_rowid_", "oid"]
        .iter()
        .find(|candidate| {
            !columns
                .iter()
                .any(|column| column.name.eq_ignore_ascii_case(candidate))
        })
        .map(|candidate| (*candidate).to_owned())
}

#[cfg(test)]
mod tests {
    use super::load_table_info;
    use rusqlite::Connection;

    #[test]
    fn loads_pk_and_rowid() {
        let connection = Connection::open_in_memory().unwrap();
        connection
            .execute_batch(
                "CREATE TABLE users (id INTEGER PRIMARY KEY, name TEXT NOT NULL, email TEXT);
                 CREATE TABLE plain (name TEXT);",
            )
            .unwrap();

        let users = load_table_info(&connection, "users").unwrap().unwrap();
        assert_eq!(users.primary_key, vec!["id"]);
        assert!(users.rowid_alias.is_some());
        assert!(users.editable());

        let plain = load_table_info(&connection, "plain").unwrap().unwrap();
        assert!(plain.primary_key.is_empty());
        assert!(plain.rowid_alias.is_some());
        assert!(plain.editable());
    }

    #[test]
    fn handles_without_rowid() {
        let connection = Connection::open_in_memory().unwrap();
        connection
            .execute_batch("CREATE TABLE pairs (a TEXT, b TEXT, PRIMARY KEY (a, b)) WITHOUT ROWID;")
            .unwrap();

        let info = load_table_info(&connection, "pairs").unwrap().unwrap();
        assert!(info.without_rowid);
        assert_eq!(info.primary_key, vec!["a", "b"]);
        assert!(info.rowid_alias.is_none());
        assert!(info.editable());
    }
}
