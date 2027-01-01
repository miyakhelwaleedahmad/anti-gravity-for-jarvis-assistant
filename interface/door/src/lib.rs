//! The door of JARVIS for its own window and for the self-aware layer
//! (`system/controlCenter.ts`): 127.0.0.1, port 7790. The owner opens it with
//! a token; the layer has a key that opens nothing but its own addresses.
//!
//! It runs no command and offers no free call of a tool. A button is one of a fixed
//! list and goes through the registry, with the same limits and questions as a
//! spoken wish. A click never answers a question of the guard. Every answer goes
//! through the redactor.
//!
//! The owner's phone has a door of its own (`phone`), and nothing of this one.

pub mod finger;
pub mod keys;
pub mod layer;
pub mod live;
pub mod phone;
mod server;
pub mod talk;

pub use server::{Done, Door, House, Locks};
