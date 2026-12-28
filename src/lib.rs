pub mod categories;
pub mod scan;

pub use categories::{CATEGORIES, Category, Kind, MissingEnvVar, Roots, Source, source};
pub use scan::{CategorySize, ScanReport, scan};
