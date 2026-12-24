//! Installer engine. The graphical installer talks to it through the
//! `saphirre-install` command: JSON in, JSON lines out.
pub mod config;
pub mod disk;
pub mod install;
pub mod probe;
