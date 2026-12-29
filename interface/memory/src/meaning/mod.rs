//! The search by meaning in JARVIS itself: a small model turns a text into 384
//! numbers, and texts that mean the same get numbers that are close
//! (`memory/miniLm.py`, `memory/vectorMemory.py`). The model is the one that is on
//! the PC already; nothing is fetched.

pub mod model;
pub mod own;
pub mod pieces;
pub mod store;
