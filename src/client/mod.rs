//! The client's files: its DBC tables, read for names and edited as rows, and forge's patch
//! MPQ that carries the edited ones.
//!
//! - [`dbc`]: a plain reader of any DBC table (ids, numbers, strings);
//! - [`catalog`]: the names the editors look ids up in (spells, factions, zones, locks…);
//! - [`dbc_table`]: a DBC table read whole, as rows;
//! - [`dbc_file`]: a DBC table as its bytes: one row read or changed, the rest untouched;
//! - [`schemas`]: the tables forge edits and reads, field by field;
//! - [`tables`]: reading them through the client's archives, and writing a change into
//!   forge's patch and the server's copy;
//! - [`mpq_write`]: writing that patch (`patch-F.MPQ`);
//! - [`strings`]: the game's own words (GlobalStrings.lua) and filling a template's numbers in;
//! - [`tooltip`]: what an item's tooltip says that only the client knows (kind names, a
//!   spell's description with its numbers, an item set).

pub mod catalog;
pub mod dbc;
pub mod dbc_file;
pub mod dbc_table;
pub mod mpq_write;
pub mod schemas;
pub mod strings;
pub mod tables;
pub mod tooltip;
