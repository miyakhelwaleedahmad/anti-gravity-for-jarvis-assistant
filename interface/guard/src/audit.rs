//! What was asked, allowed and refused, one line each in
//! `data/logs/security_audit.log`, as the old brain writes it
//! (`security/securityAuditLogger.ts`). No line has a key in it. A log that
//! cannot be written stops nothing.

use std::fs::OpenOptions;
use std::io::Write as _;
use std::path::{Path, PathBuf};

use jarvis_base::secrets::redact_value;
use jarvis_base::text::first;
use jarvis_base::time::{iso, now_ms};
use serde_json::{Map, Value, json};

use crate::gate::Decided;
use crate::question::Question;

#[derive(Debug)]
pub struct Audit {
    file: PathBuf,
}

/// The agent or the phone that asked, when one did. Of a phone only the start of its names.
fn asked_by(line: &mut Map<String, Value>, question: &Question) {
    if let Some(caller) = &question.caller {
        for (name, id) in [
            ("phone", &caller.phone),
            ("phoneSession", &caller.session),
            ("phoneUser", &caller.user),
        ] {
            line.insert(name.into(), first(id, 8).into());
        }
    }
    if let Some(agent) = &question.agent {
        line.insert("agent".into(), agent.as_str().into());
    }
    if let Some(ids) = &question.agent_ids {
        for (name, id) in [
            ("agentId", &ids.agent),
            ("taskId", &ids.task),
            ("rootTaskId", &ids.root_task),
        ] {
            line.insert(name.into(), id.as_str().into());
        }
    }
}

impl Audit {
    /// `data`: JARVIS's data folder.
    pub fn new(data: &Path) -> Self {
        Self {
            file: data.join("logs").join("security_audit.log"),
        }
    }

    fn write(&self, kind: &str, at: u64, fields: Value) {
        let mut line = Map::new();
        line.insert("eventType".into(), kind.into());
        line.insert("timestamp".into(), iso(at).into());
        line.insert("command".into(), "".into());
        line.insert("reason".into(), "".into());
        if let Value::Object(fields) = fields {
            line.extend(fields.into_iter().filter(|(_, v)| !v.is_null()));
        }
        let text = format!("{}\n", redact_value(Value::Object(line)));
        let written = self
            .file
            .parent()
            .map_or(Ok(()), std::fs::create_dir_all)
            .and_then(|()| OpenOptions::new().create(true).append(true).open(&self.file))
            .and_then(|mut file| file.write_all(text.as_bytes()));
        if let Err(e) = written {
            tracing::warn!("The security log cannot be written: {e}");
        }
    }

    pub fn denied(&self, command: &str, risk: &str, why: &str, tool: &str) {
        self.write(
            "COMMAND_DENIED",
            now_ms(),
            json!({"command": command, "riskLevel": risk, "reason": why, "toolName": tool}),
        );
    }

    pub fn allowed(&self, command: &str, risk: &str, tool: &str) {
        self.write(
            "COMMAND_ALLOWED",
            now_ms(),
            json!({"command": command, "riskLevel": risk, "toolName": tool}),
        );
    }

    pub fn asked(&self, q: &Question) {
        let mut fields = json!({
            "requestId": q.id, "toolName": q.tool, "action": q.action, "why": q.why, "target": q.target,
            "expectedEffect": q.effect, "riskLevel": format!("LEVEL_{}", q.risk), "reversibility": q.undo.word(),
            "source": q.source,
        });
        if let Some(fields) = fields.as_object_mut() {
            asked_by(fields, q);
        }
        self.write("APPROVAL_REQUESTED", q.asked_at, fields);
    }

    pub fn decided(&self, q: &Question, d: &Decided) {
        let kind = match (d.approved, d.by) {
            (true, _) => "APPROVAL_GRANTED",
            (false, crate::gate::Decider::Timeout) => "APPROVAL_TIMEOUT",
            _ => "APPROVAL_DENIED",
        };
        let mut fields = json!({
            "requestId": q.id, "toolName": q.tool, "action": q.action, "target": q.target,
            "riskLevel": format!("LEVEL_{}", q.risk), "approved": d.approved, "decidedBy": d.by.word(),
            "partOf": d.part_of,
        });
        if let Some(fields) = fields.as_object_mut() {
            asked_by(fields, q);
        }
        self.write(kind, d.at, fields);
    }

    /// Full control mode: `activate`, `renew`, `deactivate`, `expire`, `restore_refused`.
    pub fn session(&self, what: &str, approved: bool, why: &str, until: Option<u64>) {
        self.write(
            "FULL_CONTROL_SESSION",
            now_ms(),
            json!({"action": what, "approved": approved, "reason": why, "expiresAt": until.map(iso)}),
        );
    }
}
