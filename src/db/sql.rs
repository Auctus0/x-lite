use crate::db::catalog::value_at;
use crate::db::value::SqlValue;
use rusqlite::Connection;
use std::time::{Duration, Instant};

#[derive(Clone, Debug)]
pub struct StatementOutput {
    pub sql: String,
    pub columns: Vec<String>,
    pub rows: Vec<Vec<SqlValue>>,
    pub affected: usize,
    pub elapsed: Duration,
    pub truncated: bool,
}

#[derive(Clone, Debug)]
pub struct ScriptOutput {
    pub statements: Vec<StatementOutput>,
    pub elapsed: Duration,
}

impl ScriptOutput {
    pub fn last(&self) -> Option<&StatementOutput> {
        self.statements.last()
    }

    pub fn last_result(&self) -> Option<&StatementOutput> {
        self.statements
            .iter()
            .rev()
            .find(|statement| !statement.columns.is_empty())
    }
}

pub fn execute_script(
    connection: &Connection,
    script: &str,
    max_rows: usize,
) -> Result<ScriptOutput, String> {
    let started = Instant::now();
    let statements = split_statements(script);
    if statements.is_empty() {
        return Err("Çalıştırılacak SQL yok.".to_owned());
    }

    let mut outputs = Vec::with_capacity(statements.len());
    for sql in statements {
        outputs.push(execute_statement(connection, &sql, max_rows)?);
    }

    Ok(ScriptOutput {
        statements: outputs,
        elapsed: started.elapsed(),
    })
}

pub fn execute_statement(
    connection: &Connection,
    sql: &str,
    max_rows: usize,
) -> Result<StatementOutput, String> {
    let started = Instant::now();
    let mut statement = connection
        .prepare(sql)
        .map_err(|error| format!("{error}"))?;
    let column_count = statement.column_count();

    if column_count == 0 {
        let affected = statement.execute([]).map_err(|error| error.to_string())?;
        return Ok(StatementOutput {
            sql: sql.to_owned(),
            columns: Vec::new(),
            rows: Vec::new(),
            affected,
            elapsed: started.elapsed(),
            truncated: false,
        });
    }

    let columns = statement
        .column_names()
        .iter()
        .map(|name| (*name).to_owned())
        .collect::<Vec<_>>();
    let mut rows = statement.query([]).map_err(|error| error.to_string())?;
    let mut output = Vec::new();
    let mut truncated = false;

    while let Some(row) = rows.next().map_err(|error| error.to_string())? {
        if output.len() >= max_rows {
            truncated = true;
            break;
        }
        let mut values = Vec::with_capacity(column_count);
        for index in 0..column_count {
            values.push(value_at(row, index).map_err(|error| error.to_string())?);
        }
        output.push(values);
    }

    Ok(StatementOutput {
        sql: sql.to_owned(),
        columns,
        rows: output,
        affected: 0,
        elapsed: started.elapsed(),
        truncated,
    })
}

pub fn explain_script(connection: &Connection, sql: &str) -> Result<ScriptOutput, String> {
    let trimmed = sql.trim();
    if trimmed.is_empty() {
        return Err("Açıklanacak SQL yok.".to_owned());
    }
    let prefix = if trimmed.to_ascii_uppercase().starts_with("EXPLAIN") {
        String::new()
    } else {
        "EXPLAIN QUERY PLAN ".to_owned()
    };
    execute_script(connection, &format!("{prefix}{trimmed}"), 500)
}

pub fn split_statements(script: &str) -> Vec<String> {
    let mut statements = Vec::new();
    let mut current = String::new();
    let mut characters = script.chars().peekable();
    let mut single_quote = false;
    let mut double_quote = false;
    let mut backtick = false;
    let mut bracket = false;
    let mut line_comment = false;
    let mut block_comment = false;

    while let Some(character) = characters.next() {
        let next = characters.peek().copied();

        if line_comment {
            current.push(character);
            if character == '\n' {
                line_comment = false;
            }
            continue;
        }

        if block_comment {
            current.push(character);
            if character == '*' && next == Some('/') {
                current.push('/');
                characters.next();
                block_comment = false;
            }
            continue;
        }

        if single_quote {
            current.push(character);
            if character == '\'' {
                if next == Some('\'') {
                    current.push('\'');
                    characters.next();
                } else {
                    single_quote = false;
                }
            }
            continue;
        }

        if double_quote {
            current.push(character);
            if character == '"' {
                if next == Some('"') {
                    current.push('"');
                    characters.next();
                } else {
                    double_quote = false;
                }
            }
            continue;
        }

        if backtick {
            current.push(character);
            if character == '`' {
                backtick = false;
            }
            continue;
        }

        if bracket {
            current.push(character);
            if character == ']' {
                bracket = false;
            }
            continue;
        }

        if character == '-' && next == Some('-') {
            current.push(character);
            current.push('-');
            characters.next();
            line_comment = true;
            continue;
        }

        if character == '/' && next == Some('*') {
            current.push(character);
            current.push('*');
            characters.next();
            block_comment = true;
            continue;
        }

        match character {
            '\'' => {
                single_quote = true;
                current.push(character);
            }
            '"' => {
                double_quote = true;
                current.push(character);
            }
            '`' => {
                backtick = true;
                current.push(character);
            }
            '[' => {
                bracket = true;
                current.push(character);
            }
            ';' => {
                let trimmed = current.trim();
                if !trimmed.is_empty() {
                    statements.push(trimmed.to_owned());
                }
                current.clear();
            }
            _ => current.push(character),
        }
    }

    let trimmed = current.trim();
    if !trimmed.is_empty() {
        statements.push(trimmed.to_owned());
    }

    statements
}

pub fn leading_keyword(sql: &str) -> String {
    sql.trim_start()
        .split(|character: char| character.is_whitespace() || character == '(')
        .next()
        .unwrap_or_default()
        .to_ascii_uppercase()
}

#[cfg(test)]
mod tests {
    use super::{execute_script, split_statements};
    use crate::db::value::SqlValue;
    use rusqlite::Connection;

    #[test]
    fn splitter_respects_strings_and_comments() {
        let script = "SELECT ';'; -- comment ;\nSELECT \"a;b\"; /* ; */ SELECT 3;";
        let statements = split_statements(script);
        assert_eq!(statements.len(), 3);
        assert_eq!(statements[0], "SELECT ';'");
        assert!(statements[2].ends_with("SELECT 3"));
    }

    #[test]
    fn executes_multiple_statements() {
        let connection = Connection::open_in_memory().unwrap();
        let result = execute_script(
            &connection,
            "CREATE TABLE t (id INTEGER PRIMARY KEY, name TEXT); INSERT INTO t (name) VALUES ('x'); SELECT * FROM t;",
            100,
        )
        .unwrap();
        assert_eq!(result.statements.len(), 3);
        assert_eq!(
            result.last_result().unwrap().rows[0][1],
            SqlValue::Text("x".to_owned())
        );
    }

    #[test]
    fn limits_result_rows() {
        let connection = Connection::open_in_memory().unwrap();
        let result = execute_script(
            &connection,
            "WITH RECURSIVE n(x) AS (SELECT 1 UNION ALL SELECT x + 1 FROM n WHERE x < 10) SELECT x FROM n;",
            3,
        )
        .unwrap();
        let output = result.last().unwrap();
        assert_eq!(output.rows.len(), 3);
        assert!(output.truncated);
    }
}
