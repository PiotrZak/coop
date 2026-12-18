//! A2A domain types — tasks and messages (no product/domain skills).

use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Task {
    pub id: Uuid,
    pub skill: String,
    pub status: TaskStatus,
    pub messages: Vec<Message>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub artifact: Option<Artifact>,
}

impl Task {
    pub fn completed(skill: &str, artifact: Artifact, echo: Message) -> Self {
        Self::with_status(skill, TaskStatus::Completed, artifact, echo)
    }

    pub fn with_status(skill: &str, status: TaskStatus, artifact: Artifact, echo: Message) -> Self {
        Self {
            id: Uuid::new_v4(),
            skill: skill.into(),
            status,
            messages: vec![echo],
            artifact: Some(artifact),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum TaskStatus {
    Submitted,
    Working,
    Completed,
    Failed,
    InputRequired,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Message {
    pub role: String,
    pub parts: Vec<Part>,
}

impl Message {
    pub fn data_part<T: for<'de> Deserialize<'de>>(&self) -> Option<T> {
        self.parts.iter().find_map(|p| match p {
            Part::Data { data } => serde_json::from_value(data.clone()).ok(),
            _ => None,
        })
    }

    pub fn data_value(&self) -> Option<serde_json::Value> {
        self.parts.iter().find_map(|p| match p {
            Part::Data { data } => Some(data.clone()),
            _ => None,
        })
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Part {
    Text { text: String },
    Data { data: serde_json::Value },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Artifact {
    pub name: String,
    pub mime_type: String,
    pub data: serde_json::Value,
}

pub fn completed_task(skill: &str, artifact: Artifact, echo: Message) -> Task {
    Task::completed(skill, artifact, echo)
}

pub fn task_with_status(
    skill: &str,
    status: TaskStatus,
    artifact: Artifact,
    echo: Message,
) -> Task {
    Task::with_status(skill, status, artifact, echo)
}
