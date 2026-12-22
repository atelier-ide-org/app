//! The text of the open documents, given each frame to the refactorings and the language
//! servers: a refactoring that reads or changes another file reads its document when it is open
//! (see [`crate::languages::open_texts`]), and a language server knows its text before it is
//! asked for a rename or the usages of a name, so that the places it gives are the document's.

use super::Ide;
use crate::languages::{DocRef, open_texts};
use std::path::Path;

impl Ide {
    /// Gives the text of the open documents that changed since the last frame; the language
    /// servers get the ones that changed while hidden (the shown ones are given by their editor).
    pub(super) fn sync_open_documents(&mut self) {
        let docs: Vec<(usize, &Path, u64, &str)> = self
            .documents
            .iter()
            .enumerate()
            .filter(|(_, d)| d.loading.is_none() && !d.binary && d.diff.is_none())
            .filter_map(|(i, d)| Some((i, d.path.as_deref()?, d.view.revision(), d.text.as_str())))
            .collect();
        let changed = open_texts::publish(0, docs.iter().map(|&(_, p, r, t)| (p, r, t)));
        let indexes: Vec<usize> = changed.into_iter().map(|c| docs[c].0).collect();
        for index in indexes {
            let doc = &self.documents[index];
            let reference = DocRef {
                key: super::doc_key(&doc.path, index),
                path: doc.path.clone(),
                language: doc.language.clone(),
            };
            self.languages
                .sync_open(&reference, &doc.text, doc.view.revision(), doc.dirty());
        }
    }
}
