//! Guides the owner through the test of JARVIS's phone door (README.md).
//!
//! It is a visitor of JARVIS, never a part of him. It knocks at the same door as
//! any phone, with no way around it, and reads two files of the test folder: the
//! list of paired phones and JARVIS's security log. It changes no setting, starts
//! no program of JARVIS and switches nothing on. It writes its own results only.

pub mod line;
pub mod log;
pub mod made_up;
pub mod pc;
pub mod real;
pub mod results;
