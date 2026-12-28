// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! «فوق الكل»: the window in front above the others. The work is atheer-platform's
//! (`windows/topmost.rs`); this is the name the app reaches it by, as with the rest of that
//! crate's Windows code.

#[cfg(not(windows))]
pub(crate) use super::unported::topmost::toggle;
#[cfg(windows)]
pub(crate) use super::windows::topmost::toggle;
