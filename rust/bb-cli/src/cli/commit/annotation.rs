use bb_core::{CommitAnnotationAction, CommitAnnotationRequest, CommitRequest};
use clap::{Args, Subcommand};

use super::ReadTarget;

#[derive(Debug, Args)]
pub(crate) struct AnnotationArgs {
    #[command(subcommand)]
    command: Option<AnnotationCommand>,
}

#[derive(Debug, Args)]
struct Report {
    #[command(flatten)]
    target: ReadTarget,
    /// Hexadecimal commit hash or prefix
    #[arg(long, value_name = "SHA")]
    commit: String,
    /// Existing report's external ID or UUID
    #[arg(long, value_name = "REPORT_ID")]
    id: String,
}

#[derive(Debug, Args)]
struct Item {
    #[command(flatten)]
    report: Report,
    /// Annotation's external ID or UUID
    #[arg(long)]
    annotation_id: String,
    #[arg(long, default_value = "text", value_name = "text|json")]
    output: String,
}

#[derive(Debug, Subcommand)]
enum AnnotationCommand {
    /// List findings on the report
    #[command(
        after_help = "Example\n  bb commit report annotation list --commit 110daa97 --id lint --all"
    )]
    List {
        #[command(flatten)]
        report: Report,
        /// Fetch every page (default is the first page)
        #[arg(long)]
        all: bool,
        /// API response fields (include next with --all)
        #[arg(long)]
        fields: Option<String>,
        #[arg(long, default_value = "table", value_name = "table|json")]
        output: String,
    },
    /// Show one annotation
    #[command(
        after_help = "Example\n  bb commit report annotation get --commit 110daa97 --id lint --annotation-id lint-42"
    )]
    Get {
        #[command(flatten)]
        item: Item,
        /// API response fields
        #[arg(long)]
        fields: Option<String>,
    },
    /// Create or update one annotation
    #[command(
        after_help = "Supply annotation_type and summary. Use a repository-relative path and a positive line for a line finding.\n\nExample\n  bb commit report annotation put --commit 110daa97 --id lint --annotation-id lint-42 --input finding.json"
    )]
    Put {
        #[command(flatten)]
        item: Item,
        /// Read one JSON object from a file or "-" for stdin
        #[arg(long, value_name = "FILE")]
        input: String,
    },
    /// Create or update 1–100 annotations in one POST
    #[command(
        after_help = "Each annotation needs a unique external_id, annotation_type and summary. The CLI checks the entire array before submitting it.\n\nExample\n  bb commit report annotation bulk --commit 110daa97 --id lint --input findings.json"
    )]
    Bulk {
        #[command(flatten)]
        report: Report,
        /// Read a JSON array from a file or "-" for stdin
        #[arg(long, value_name = "FILE")]
        input: String,
        #[arg(long, default_value = "text", value_name = "text|json")]
        output: String,
    },
    /// Delete one annotation without prompting
    #[command(
        after_help = "Example\n  bb commit report annotation delete --commit 110daa97 --id lint --annotation-id lint-42"
    )]
    Delete(Item),
}

impl AnnotationArgs {
    pub(super) fn into_request(self, profile: Option<String>) -> CommitRequest {
        let Some(command) = self.command else {
            return CommitRequest::AnnotationHelp;
        };
        let (report, output, action) = match command {
            AnnotationCommand::List {
                report,
                all,
                fields,
                output,
            } => (report, output, CommitAnnotationAction::List { all, fields }),
            AnnotationCommand::Get { item, fields } => (
                item.report,
                item.output,
                CommitAnnotationAction::Get {
                    annotation_id: item.annotation_id,
                    fields,
                },
            ),
            AnnotationCommand::Put { item, input } => (
                item.report,
                item.output,
                CommitAnnotationAction::Put {
                    annotation_id: item.annotation_id,
                    input,
                },
            ),
            AnnotationCommand::Bulk {
                report,
                input,
                output,
            } => (report, output, CommitAnnotationAction::Bulk { input }),
            AnnotationCommand::Delete(item) => (
                item.report,
                item.output,
                CommitAnnotationAction::Delete {
                    annotation_id: item.annotation_id,
                },
            ),
        };
        CommitRequest::Annotation(CommitAnnotationRequest {
            workspace: report.target.workspace,
            repo: report.target.repo,
            commit: report.commit,
            report_id: report.id,
            profile,
            action,
            output,
        })
    }
}
