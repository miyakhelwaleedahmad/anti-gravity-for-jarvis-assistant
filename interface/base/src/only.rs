//! One brain at a time. The Rust brains hold a lock file; the old brain is
//! recognised by the voice port it holds, which only one program can have.

use std::fs::{File, OpenOptions, TryLockError};
use std::net::{SocketAddr, TcpListener};
use std::path::Path;

use crate::fault::{Fault, Kind};

/// Held by the brain that runs. The system lets go of it when the program
/// ends, however it ends.
#[derive(Debug)]
pub struct Only {
    _lock: File,
}

/// `data`: JARVIS's data folder.
///
/// # Errors
/// `Refused` when another Rust brain runs. Also when it cannot be found out:
/// two brains that act are worse than none.
pub fn claim(data: &Path) -> Result<Only, Fault> {
    let folder = data.join("runtime");
    std::fs::create_dir_all(&folder)?;
    let file = OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(folder.join("brain.lock"))?;
    match file.try_lock() {
        Ok(()) => Ok(Only { _lock: file }),
        Err(TryLockError::WouldBlock) => Err(Fault::new(Kind::Refused, "another Rust brain of JARVIS is running")),
        Err(TryLockError::Error(e)) => Err(Fault::from(e).in_part("the lock of the brain")),
    }
}

/// Whether another program has the voice port: the old brain does while it runs.
pub fn is_taken(port: SocketAddr) -> bool {
    TcpListener::bind(port).is_err_and(|e| e.kind() == std::io::ErrorKind::AddrInUse)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_second_brain_is_refused_until_the_first_is_gone() {
        let data = std::env::temp_dir().join(format!("jarvis-only-{}", std::process::id()));
        let first = claim(&data).unwrap();
        assert_eq!(claim(&data).unwrap_err().kind, Kind::Refused);
        drop(first);
        drop(claim(&data).unwrap());
        std::fs::remove_dir_all(&data).unwrap();
    }

    #[test]
    fn no_place_for_the_lock_is_a_no() {
        let file = std::env::temp_dir().join(format!("jarvis-only-file-{}", std::process::id()));
        std::fs::write(&file, "").unwrap();
        assert!(claim(&file).is_err());
        std::fs::remove_file(&file).unwrap();
    }

    #[test]
    fn a_port_in_use_is_seen() {
        let held = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = held.local_addr().unwrap();
        assert!(is_taken(port));
        drop(held);
        assert!(!is_taken(port));
    }
}
