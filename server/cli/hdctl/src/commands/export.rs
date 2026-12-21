use server_common::api::MarkdownExportResult;

use super::Context;
use crate::error::CliError;

pub(crate) async fn run(context: &Context) -> Result<(), CliError> {
    let value = context
        .client
        .post(&["v1", "export", "markdown"], None)
        .await?;
    context.show(value, |result: MarkdownExportResult| render(&result))
}

fn render(result: &MarkdownExportResult) -> String {
    format!(
        "{} notes written, {} unchanged, {} failed\n",
        result.written, result.unchanged, result.failed
    )
}

#[cfg(test)]
mod tests;
