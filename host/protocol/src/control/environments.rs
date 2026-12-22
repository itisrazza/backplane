//! The Environments page: what each VM is made of, beyond its state.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Request {}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Reply {}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Update {}

/// What a VM is made of, as the Environments page shows it.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Details {}
