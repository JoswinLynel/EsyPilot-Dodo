//! Milestone 2's Windows automation engine: find, launch, read and operate apps, verifying every action.
//! Reachable only from `--automation-test` and, later, `--inspect` (D-030); no page or model drives it.
pub mod diagnose;
pub mod excel;
pub mod files;
pub mod fixture;
pub mod front;
pub mod input;
pub mod inspect;
pub mod ocr;
pub mod suite;
pub mod snapshot;
pub mod tools;
pub mod uia;
pub mod apps;
pub mod error;
pub mod permits;
pub mod windows;
