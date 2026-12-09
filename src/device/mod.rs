//! Device discovery and domain model.

pub mod detector;
pub mod model;

pub use detector::{detect_devices, DetectOptions};
pub use model::{DeviceInfo, DiskType, Interface};
