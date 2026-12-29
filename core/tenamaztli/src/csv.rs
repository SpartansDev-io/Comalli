use std::path::PathBuf;

use tokio::fs::{File, remove_file};
use tokio::io::{AsyncWriteExt, BufWriter};

use crate::error::{ConnectionError, Result};

/// Sin la marca, Excel lee mal los acentos.
const UTF8_MARK: &str = "\u{feff}";

/// Escribe fila por fila, así que la memoria no crece con el resultado. Si se
/// suelta sin terminar, borra el archivo a medias.
pub struct CsvFile {
    path: PathBuf,
    writer: BufWriter<File>,
    line: String,
    is_finished: bool,
}

impl CsvFile {
    pub async fn create(path: PathBuf, columns: &[String]) -> Result<Self> {
        let file = File::create(&path).await.map_err(file_error)?;
        let mut csv = Self {
            path,
            writer: BufWriter::new(file),
            line: UTF8_MARK.into(),
            is_finished: false,
        };
        csv.write_row(columns.iter().map(|column| Some(column.as_str())))
            .await?;
        Ok(csv)
    }

    /// Un `NULL` queda vacío y un texto vacío, entre comillas.
    pub async fn write_row(&mut self, cells: impl Iterator<Item = Option<&str>>) -> Result<()> {
        for (index, cell) in cells.enumerate() {
            if index > 0 {
                self.line.push(',');
            }
            push_cell(&mut self.line, cell);
        }
        self.line.push_str("\r\n");
        let written = self.writer.write_all(self.line.as_bytes()).await;
        self.line.clear();
        written.map_err(file_error)
    }

    pub async fn finish(mut self) -> Result<()> {
        self.writer.flush().await.map_err(file_error)?;
        self.is_finished = true;
        Ok(())
    }
}

impl Drop for CsvFile {
    fn drop(&mut self) {
        if !self.is_finished
            && let Ok(runtime) = tokio::runtime::Handle::try_current()
        {
            let path = std::mem::take(&mut self.path);
            runtime.spawn(remove_file(path));
        }
    }
}

fn push_cell(line: &mut String, cell: Option<&str>) {
    let Some(text) = cell else { return };
    if text.is_empty() || text.contains([',', '"', '\n', '\r']) {
        line.push('"');
        line.push_str(&text.replace('"', "\"\""));
        line.push('"');
    } else {
        line.push_str(text);
    }
}

fn file_error(error: std::io::Error) -> ConnectionError {
    ConnectionError::File {
        detail: error.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quotes_only_what_needs_it_and_tells_null_from_empty() {
        let mut line = String::new();
        for cell in [Some("a,b"), Some("di\"jo"), Some("ñ"), None, Some("")] {
            push_cell(&mut line, cell);
            line.push('|');
        }
        assert_eq!(line, "\"a,b\"|\"di\"\"jo\"|ñ||\"\"|");
    }
}
