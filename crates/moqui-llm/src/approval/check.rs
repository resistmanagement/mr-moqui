/*
 * This software is in the public domain under CC0 1.0 Universal plus a
 * Grant of Patent License.
 *
 * To the extent possible under law, the author(s) have dedicated all
 * copyright and related and neighboring rights to this software to the
 * public domain worldwide. This software is distributed without any
 * warranty.
 *
 * You should have received a copy of the CC0 Public Domain Dedication
 * along with this software (see the LICENSE.md file). If not, see
 * <http://creativecommons.org/publicdomain/zero/1.0/>.
 */

//! What an agent's app says of one of its writes before the user is asked (`AgentDefinition.writeCheckServiceName`): the
//! app knows what the framework cannot, such as which act moves money, what its firm allows, or that the run read text
//! an outsider wrote. The service is called with the write's `targetKind`, `targetName`, `arguments` and `summary`, as
//! the user, for the agent's run (`ec.user.agentId`, `ec.user.agentRunId`), fenced as a read. An error refuses the write
//! before any card, with its message; its `notes` are added to the card's summary, so the user reads them before
//! deciding. A service that cannot be called, or that writes, refuses the write: what the app would have said is not
//! known, so nothing is asked. The app still checks the write itself when it runs; this only tells the user first.

use std::collections::BTreeMap;

use moqui_lib::object::Value;

use super::{ApprovalRequest, TargetKind};
use crate::run::context::TurnContext;
use moqui_core::context::ExecutionContext;
use moqui_core::entity::fence;
use moqui_core::service::call::{sync_checked, CallOptions};

/// What the check came to.
#[derive(Debug, PartialEq)]
pub(super) enum Checked {
    /// Ask, with these lines added to the card.
    Ask(Vec<String>),
    /// Do not ask: the app refuses it, for this reason.
    Refused(String),
}

/// The check of `request` by the agent's app, when its definition names one; a plan, a file or a landing is the
/// framework's own and not checked.
pub(super) fn check(ctx: &TurnContext<'_>, request: &ApprovalRequest) -> Checked {
    if !matches!(
        request.target_kind,
        TargetKind::Screen | TargetKind::Service | TargetKind::ScreenTool | TargetKind::Tool
    ) {
        return Checked::Ask(Vec::new());
    }
    let Some(service) = ctx
        .agent
        .row
        .as_ref()
        .and_then(|row| crate::text_of(row, "writeCheckServiceName"))
    else {
        return Checked::Ask(Vec::new());
    };
    let mut parameters = BTreeMap::new();
    parameters.insert("targetKind".to_string(), Value::string(request.target_kind.as_str()));
    parameters.insert("targetName".to_string(), Value::string(&request.target_name));
    parameters.insert("arguments".to_string(), moqui_lib::json::from_json(&request.args));
    parameters.insert("summary".to_string(), Value::string(&request.summary));
    let guard = fence::enter(format!("the write check of agent {}", ctx.agent.agent_id));
    let mark = ExecutionContext::with_current(|ec| ec.message().error_mark());
    let run_id = ctx.run.map(|run| run.run_id.clone());
    let ran = crate::constitution::services::with_run(run_id.as_deref(), || {
        sync_checked(&service, &parameters, &CallOptions::default())
    });
    // its errors are the refusal's; the run's later calls do not see them
    if let Some(mark) = mark {
        ExecutionContext::with_current(|ec| ec.message().take_errors_since(mark));
    }
    if !guard.violations().is_empty() {
        tracing::error!(
            "the write check {service} of agent {} tried to write: {}",
            ctx.agent.agent_id,
            guard
                .violations()
                .iter()
                .map(fence::Violation::describe)
                .collect::<Vec<_>>()
                .join(", ")
        );
        return Checked::Refused(format!(
            "the app's check of this change could not be made ({service} tried to write), so nothing was changed"
        ));
    }
    drop(guard);
    match ran {
        Ok(out) => Checked::Ask(notes(out.get("notes"))),
        Err(error) => {
            let why = error.message().trim().to_string();
            if why.is_empty() {
                Checked::Refused("the app refused this change, so nothing was changed".to_string())
            } else {
                Checked::Refused(why)
            }
        }
    }
}

/// The lines of the service's `notes`: a list of texts, or one text.
fn notes(value: Option<&Value>) -> Vec<String> {
    let line = |value: &Value| {
        let text = moqui_lib::object::to_plain_string(value);
        let text = text.trim();
        (!text.is_empty()).then(|| text.to_string())
    };
    match value {
        Some(Value::List(items)) => items.iter().filter_map(line).collect(),
        Some(Value::Null) | None => Vec::new(),
        Some(value) => match moqui_core::script::value_items(value) {
            Some(items) => items.iter().filter_map(line).collect(),
            None => line(value).into_iter().collect(),
        },
    }
}

/// The summary a card shows with the app's `notes` after it.
pub(super) fn with_notes(summary: &str, notes: &[String]) -> String {
    if notes.is_empty() {
        return summary.to_string();
    }
    let notes = notes.join(" ");
    if summary.trim().is_empty() {
        notes
    } else {
        format!("{}. {notes}", summary.trim_end().trim_end_matches('.'))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notes_follow_the_summary() {
        assert_eq!(with_notes("Record a payment", &[]), "Record a payment");
        assert_eq!(
            with_notes(
                "Record a payment.",
                &[
                    "After reading text a client wrote.".to_string(),
                    "Over $1,000.".to_string()
                ]
            ),
            "Record a payment. After reading text a client wrote. Over $1,000."
        );
        assert_eq!(with_notes("", &["Held.".to_string()]), "Held.");
    }

    #[test]
    fn notes_are_a_list_or_one_text() {
        assert_eq!(notes(None), Vec::<String>::new());
        assert_eq!(notes(Some(&Value::string("one"))), vec!["one".to_string()]);
        assert_eq!(
            notes(Some(&Value::List(vec![
                Value::string("a"),
                Value::string(" "),
                Value::string("b")
            ]))),
            vec!["a".to_string(), "b".to_string()]
        );
    }
}
