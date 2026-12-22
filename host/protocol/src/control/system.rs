//! The System page and the top bar: the host's information, activity, storage and events.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Request {}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Reply {}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Update {}
