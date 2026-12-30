use serde::{Deserialize, Serialize};
use sshm_application::snippets::Snippets;
use sshm_domain::snippet::{Snippet, SnippetDraft};
use tauri::State;

use super::CommandResult;

#[derive(Deserialize)]
pub struct SnippetDetailsDto {
    name: String,
    command: String,
}

#[derive(Serialize)]
pub struct SnippetDto {
    id: String,
    name: String,
    command: String,
}

impl From<SnippetDetailsDto> for SnippetDraft {
    fn from(d: SnippetDetailsDto) -> Self {
        Self {
            name: d.name,
            command: d.command,
        }
    }
}

impl From<Snippet> for SnippetDto {
    fn from(snippet: Snippet) -> Self {
        Self {
            id: snippet.id,
            name: snippet.details.name,
            command: snippet.details.command,
        }
    }
}

#[tauri::command(async)]
pub fn snippet_list(snippets: State<'_, Snippets>) -> CommandResult<Vec<SnippetDto>> {
    Ok(snippets.list()?.into_iter().map(Into::into).collect())
}

#[tauri::command(async)]
pub fn snippet_create(
    snippets: State<'_, Snippets>,
    details: SnippetDetailsDto,
) -> CommandResult<SnippetDto> {
    Ok(snippets.create(&details.into())?.into())
}

#[tauri::command(async)]
pub fn snippet_update(
    snippets: State<'_, Snippets>,
    id: String,
    details: SnippetDetailsDto,
) -> CommandResult<()> {
    Ok(snippets.update(&id, &details.into())?)
}

#[tauri::command(async)]
pub fn snippet_remove(snippets: State<'_, Snippets>, id: String) -> CommandResult<()> {
    Ok(snippets.remove(&id)?)
}

#[tauri::command(async)]
pub fn snippet_restore(snippets: State<'_, Snippets>, id: String) -> CommandResult<()> {
    Ok(snippets.restore(&id)?)
}
