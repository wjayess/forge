//! The client's files: its DBC tables, read for names and edited as rows, and forge's patch
//! MPQ that carries the edited ones.
//!
//! - [`dbc`]: a plain reader of any DBC table (ids, numbers, strings);
//! - [`catalog`]: the names the editors look ids up in (spells, factions, zones, locks…);
//! - [`dbc_table`]: a DBC table that can be edited and written back byte for byte;
//! - [`schemas`]: the tables forge edits and reads, field by field;
//! - [`tables`]: reading them through the client's archives, and writing a change into
//!   forge's patch and the server's copy;
//! - [`mpq_write`]: writing that patch (`patch-F.MPQ`).

pub mod catalog;
pub mod dbc;
pub mod dbc_table;
pub mod mpq_write;
pub mod schemas;
pub mod tables;
