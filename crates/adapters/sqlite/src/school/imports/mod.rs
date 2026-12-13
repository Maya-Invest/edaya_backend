//! Batch lifecycle, row persistence and school record lookups.
mod batches;
mod identities;
mod records;
mod rows;

// A single JSON parameter per chunk avoids a parameter per cell and keeps
// work bounded for the native and Durable Object drivers.
const CHUNK: usize = 128;
