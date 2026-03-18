//! This module is responsible for dealing with source files.

use std::path::PathBuf;

#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub struct FileId(pub u32);

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct Span {
    pub file: FileId,
    pub start: u32,
    pub end: u32,
}

pub struct File {
    pub id: FileId,
    pub path: PathBuf,
    pub text: String,
}

impl File {
    pub fn span(&self, start: u32, end: u32) -> Span {
        Span {
            file: self.id,
            start,
            end,
        }
    }
}

const DUMMY_FILE_ID: FileId = FileId(0);

pub struct SourceManager {
    files: Vec<File>,
}

impl SourceManager {
    pub fn new() -> Self {
        Self {
            files: vec![File {
                id: DUMMY_FILE_ID,
                path: PathBuf::new(),
                text: String::new(),
            }],
        }
    }

    pub fn add_file(&mut self, path: PathBuf, text: String) -> FileId {
        let id = FileId(self.files.len() as u32);
        self.files.push(File { id, path, text });
        id
    }

    pub fn get(&self, file_id: FileId) -> &File {
        &self.files[file_id.0 as usize]
    }

    pub fn slice(&self, span: Span) -> &str {
        let file = self.get(span.file);
        &file.text[span.start as usize .. span.end as usize]
    }
}
