//! Changes: the changes folder is the truth. Every edit is a small text file there, then
//! rows in the game.
//!
//! - [`history`]: the engine. `record` writes a change (the files, then the game); `sync`
//!   makes the game match the folder; undo and redo for this session; Restore;
//! - [`content`]: the folder's files (one per changed record) and the check that decides
//!   what may be written;
//! - [`applied`]: what forge last made of each row, so a row changed outside forge is told
//!   from one forge has yet to write;
//! - [`folder`]: where the folder is, and whether it and the database login can be used;
//! - [`snapshot`]: a copy of the world database's rows, to find rows changed outside forge;
//! - [`updates`]: VMaNGOS' own migrations, run by forge;
//! - [`store`]: replacing a file whole (written beside, renamed over).

pub mod applied;
pub mod content;
pub mod folder;
pub mod history;
pub mod snapshot;
pub mod store;
pub mod updates;
