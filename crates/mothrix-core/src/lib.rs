// SPDX-License-Identifier: MPL-2.0

//! Everything of mothrix that is not the terminal: the Matrix backend of each account
//! ([`matrix`]) and several of them at once ([`accounts`]), the plain data
//! a UI shows ([`model`]), and what reads messages for showing them
//! (Markdown, code, polls, emoji, spelling). Nothing here draws or reads
//! keys; the terminal UI is the crate `mothrix-tui`.

pub mod accounts;
pub mod art;
pub mod catch_up;
pub mod changelog;
pub mod checking;
pub mod client_state;
pub mod codeblock;
pub mod composed;
pub mod config;
pub mod convert;
pub mod drafts;
pub mod emoji;
pub mod features;
pub mod fold;
pub mod folders;
pub mod format;
pub mod forward;
pub mod inline;
pub mod keys;
pub mod languagetool;
pub mod matrix;
pub mod member;
pub mod mentions;
pub mod message;
pub mod model;
pub mod omarchy;
pub mod open_polls;
pub mod pref_rows;
pub mod prefs;
pub mod preview;
pub mod push;
pub mod reminders;
pub mod room_key;
pub mod room_list;
pub mod room_settings;
pub mod room_watch;
pub mod search;
pub mod sections;
pub mod sidebar;
pub mod spell;
pub mod stable_polls;
pub mod store_key;
pub mod theme;
pub mod theme_choice;
pub mod theme_files;
#[cfg(windows)]
pub mod toast;
pub mod update;
pub mod verify;

/// The stack of the threads the accounts run on. The SDK reads a
/// message's HTML with one call inside the other for every tag inside
/// a tag, and the two megabytes a runtime gives its threads are used up
/// by some thousand of them: one message could end the program. Only
/// what is used of a stack takes memory.
pub const WORKER_STACK: usize = 64 * 1024 * 1024;
