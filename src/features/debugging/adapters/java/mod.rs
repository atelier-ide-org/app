//! Debugging Java: java-debug, a bundle of jdtls, which starts a debug adapter inside the
//! language server and gives its port.

use super::{Adapter, Target};

/// Whether `target` is a Java program this module can debug, told at once.
pub fn supports(_target: &Target) -> bool {
    false
}

/// See [`super::prepare`].
pub fn prepare(_target: &Target, _progress: &dyn Fn(String)) -> Result<Adapter, String> {
    Err(String::new())
}
