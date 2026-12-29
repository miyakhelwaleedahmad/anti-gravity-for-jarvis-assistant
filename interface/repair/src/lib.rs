//! JARVIS proposes a fix for its own code (`core/codeRepair.ts`). It never
//! changes the code that runs, and it never merges: the fix is written into a
//! copy beside JARVIS's folder, tried there, looked at by a second model, and
//! left on a branch for the owner.

pub mod compare;
pub mod copy;
pub mod hand;
pub mod mend;
pub mod patch;
pub mod paths;
pub mod tries;

/// Where a repair never begins, whatever the patch would be.
fn hits_never(file: &str) -> bool {
    jarvis_base::hits!("^(?:security/|tests/|node_modules/)", file)
}
