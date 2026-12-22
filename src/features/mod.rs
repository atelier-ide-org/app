//! The IDE's own tool windows: Find in Files, Problems, TODO, Structure, Services, Tests, Debug,
//! Coverage and Profiler. They are part of the IDE as the Project and Terminal windows are, not
//! plugins: they are not listed in the plugins page and cannot be turned off. They share the tool
//! window interface of the built-in plugins ([`crate::plugins::builtin::BuiltinPlugin`]), which
//! reports them as `core`.

pub mod ai;
pub mod coverage;
pub mod debugging;
pub mod local_history;
pub mod problems;
pub mod profiler;
pub mod search;
pub mod services;
pub mod structure;
pub mod testing;
pub mod todo;
