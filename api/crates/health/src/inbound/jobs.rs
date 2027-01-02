//! The jobs of the worker.
mod phone;
mod weather;

pub use phone::erase_phones;
pub use weather::finalize_weather;
