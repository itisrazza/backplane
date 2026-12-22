//! The Devices page: the host's devices beyond USB pass-through, and the rules for them.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Request {}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Reply {}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Update {}
