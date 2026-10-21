use crate::db::catalog::{value_at, TableInfo};
use crate::db::identifier::quote_identifier;
use crate::db::value::SqlValue;
use rusqlite::{params_from_iter, Connection};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FilterOperator {
    Contains,
    Equals,
    NotEquals,
    Greater,
    GreaterOrEqual,
    Less,
    LessOrEqual,
    IsNull,
    IsNotNull,
}

impl FilterOperator {
    pub fn label(self) -> &'static str {
        match self {
            Self::Contains => "içerir",
            Self::Equals => "eşit",
            Self::NotEquals => "eşit değil",
            Self::Greater => "büyük",
            Self::GreaterOrEqual => "büyük veya eşit",
            Self::Less => "küçük",
            Self::LessOrEqual => "küçük veya eşit",
            Self::IsNull => "NULL",
            Self::IsNotNull => "NULL değil",
        }
    }

    pub fn needs_value(self) -> bool {
        !matches!(self, Self::IsNull | Self::IsNotNull)
    }

    pub const ALL: [Self; 9] = [
        Self::Contains,
        Self::Equals,
        Self::NotEquals,
        Self::Greater,
        Self::GreaterOrEqual,
        Self::Less,
        Self::LessOrEqual,
        Self::IsNull,
        Self::IsNotNull,
    ];
}

#[derive(Clone, Debug)]
pub struct Filter {
    pub column: String,
    pub operator: FilterOperator,
    pub value: SqlValue,
}

#[derive(Clone, Debug)]
pub struct SortSpec {
    pub column: String,
    pub descending: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Page {
    pub table: String,
    pub columns: Vec<String>,
    pub rows: Vec<Vec<SqlValue>>,
    pub row_ids: Vec<Option<SqlValue>>,
    pub offset: usize,
    pub limit: usize,
    pub elapsed: Duration,
}

#[derive(Clone, Debug)]
pub struct CountResult {
    pub count: u64,
    pub elapsed: Duration,
}

pub fn load_page(
    connection: &Connection,
    table: &TableInfo,
    offset: usize,
    limit: usize,
    filters: &[Filter],
    sort: Option<&SortSpec>,
) -> Result<Page, String> {
    let started = Instant::now();
    let columns = table.visible_columns().collect::<Vec<_>>();
    if columns.is_empty() {
        return Err("Tabloda görüntülenebilir kolon yok.".to_owned());
    }

    let mut select = columns
        .iter()
        .map(|column| quote_identifier(&column.name))
        .collect::<Vec<_>>();
    if let Some(rowid) = &table.rowid_alias {
        select.push(format!("{} AS __x_lite_rowid", quote_identifier(rowid)));
    }

    let (where_clause, mut parameters) = build_where(filters, table)?;
    let order_clause = build_order(sort, table)?;
    let sql = format!(
        "SELECT {} FROM {}{}{} LIMIT ? OFFSET ?",
        select.join(", "),
        quote_identifier(&table.name),
        where_clause,
        order_clause
    );
    parameters.push(SqlValue::Integer(limit as i64));
    parameters.push(SqlValue::Integer(offset as i64));

    let mut statement = connection
        .prepare(&sql)
        .map_err(|error| error.to_string())?;
    let mut rows = statement
        .query(params_from_iter(parameters))
        .map_err(|error| error.to_string())?;
    let mut result_rows = Vec::new();
    let mut row_ids = Vec::new();

    while let Some(row) = rows.next().map_err(|error| error.to_string())? {
        let mut values = Vec::with_capacity(columns.len());
        for index in 0..columns.len() {
            values.push(value_at(row, index).map_err(|error| error.to_string())?);
        }
        let row_id = if table.rowid_alias.is_some() {
            Some(value_at(row, columns.len()).map_err(|error| error.to_string())?)
        } else {
            None
        };
        result_rows.push(values);
        row_ids.push(row_id);
    }

    Ok(Page {
        table: table.name.clone(),
        columns: columns.iter().map(|column| column.name.clone()).collect(),
        rows: result_rows,
        row_ids,
        offset,
        limit,
        elapsed: started.elapsed(),
    })
}

pub fn count_rows(
    connection: &Connection,
    table: &TableInfo,
    filters: &[Filter],
) -> Result<CountResult, String> {
    let started = Instant::now();
    let (where_clause, parameters) = build_where(filters, table)?;
    let sql = format!(
        "SELECT COUNT(*) FROM {}{}",
        quote_identifier(&table.name),
        where_clause
    );
    let count = connection
        .query_row(&sql, params_from_iter(parameters), |row| {
            row.get::<_, i64>(0)
        })
        .map_err(|error| error.to_string())?;
    Ok(CountResult {
        count: count.max(0) as u64,
        elapsed: started.elapsed(),
    })
}

pub fn build_where(
    filters: &[Filter],
    table: &TableInfo,
) -> Result<(String, Vec<SqlValue>), String> {
    if filters.is_empty() {
        return Ok((String::new(), Vec::new()));
    }

    let mut clauses = Vec::with_capacity(filters.len());
    let mut parameters = Vec::new();

    for filter in filters {
        if table.column(&filter.column).is_none() {
            return Err(format!("Bilinmeyen filtre kolonu: {}", filter.column));
        }

        let column = quote_identifier(&filter.column);
        match filter.operator {
            FilterOperator::Contains => {
                clauses.push(format!("CAST({column} AS TEXT) LIKE ? ESCAPE '\\'"));
                parameters.push(SqlValue::Text(format!(
                    "%{}%",
                    escape_like(&filter.value.preview(4096))
                )));
            }
            FilterOperator::Equals => {
                clauses.push(format!("{column} IS ?"));
                parameters.push(filter.value.clone());
            }
            FilterOperator::NotEquals => {
                clauses.push(format!("{column} IS NOT ?"));
                parameters.push(filter.value.clone());
            }
            FilterOperator::Greater => {
                clauses.push(format!("{column} > ?"));
                parameters.push(filter.value.clone());
            }
            FilterOperator::GreaterOrEqual => {
                clauses.push(format!("{column} >= ?"));
                parameters.push(filter.value.clone());
            }
            FilterOperator::Less => {
                clauses.push(format!("{column} < ?"));
                parameters.push(filter.value.clone());
            }
            FilterOperator::LessOrEqual => {
                clauses.push(format!("{column} <= ?"));
                parameters.push(filter.value.clone());
            }
            FilterOperator::IsNull => clauses.push(format!("{column} IS NULL")),
            FilterOperator::IsNotNull => clauses.push(format!("{column} IS NOT NULL")),
        }
    }

    Ok((format!(" WHERE {}", clauses.join(" AND ")), parameters))
}

pub fn build_order(sort: Option<&SortSpec>, table: &TableInfo) -> Result<String, String> {
    let mut terms = Vec::new();
    let mut used = Vec::new();

    if let Some(sort) = sort {
        if table.column(&sort.column).is_none() {
            return Err(format!("Bilinmeyen sıralama kolonu: {}", sort.column));
        }
        terms.push(format!(
            "{} {}",
            quote_identifier(&sort.column),
            if sort.descending { "DESC" } else { "ASC" }
        ));
        used.push(sort.column.clone());
    }

    for column in &table.primary_key {
        if !used.iter().any(|used| used == column) {
            terms.push(format!("{} ASC", quote_identifier(column)));
            used.push(column.clone());
        }
    }

    if let Some(rowid) = &table.rowid_alias {
        if !used.iter().any(|used| used == rowid) {
            terms.push(format!("{} ASC", quote_identifier(rowid)));
        }
    }

    if terms.is_empty() {
        Ok(String::new())
    } else {
        Ok(format!(" ORDER BY {}", terms.join(", ")))
    }
}

pub fn escape_like(value: &str) -> String {
    value
        .replace('\\', "\\\\")
        .replace('%', "\\%")
        .replace('_', "\\_")
}

#[cfg(test)]
mod tests {
    use super::{build_where, escape_like, load_page, Filter, FilterOperator, SortSpec};
    use crate::db::catalog::load_table_info;
    use crate::db::value::SqlValue;
    use rusqlite::Connection;

    #[test]
    fn escapes_like_wildcards() {
        assert_eq!(escape_like("100%_done"), "100\\%\\_done");
    }

    #[test]
    fn filters_and_sorts_rows() {
        let connection = Connection::open_in_memory().unwrap();
        connection
            .execute_batch(
                "CREATE TABLE users (id INTEGER PRIMARY KEY, name TEXT);
                 INSERT INTO users (name) VALUES ('Ada'), ('Grace'), ('Linus');",
            )
            .unwrap();
        let info = load_table_info(&connection, "users").unwrap().unwrap();
        let filters = vec![Filter {
            column: "name".to_owned(),
            operator: FilterOperator::Contains,
            value: SqlValue::Text("a".to_owned()),
        }];
        let page = load_page(
            &connection,
            &info,
            0,
            10,
            &filters,
            Some(&SortSpec {
                column: "name".to_owned(),
                descending: true,
            }),
        )
        .unwrap();
        assert_eq!(page.rows.len(), 2);
        assert_eq!(page.rows[0][1], SqlValue::Text("Grace".to_owned()));
    }

    #[test]
    fn rejects_unknown_filter_column() {
        let connection = Connection::open_in_memory().unwrap();
        connection
            .execute_batch("CREATE TABLE users (id INTEGER PRIMARY KEY);")
            .unwrap();
        let info = load_table_info(&connection, "users").unwrap().unwrap();
        let filters = vec![Filter {
            column: "missing".to_owned(),
            operator: FilterOperator::Equals,
            value: SqlValue::Integer(1),
        }];
        assert!(build_where(&filters, &info).is_err());
    }
}
