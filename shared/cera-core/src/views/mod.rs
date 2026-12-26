//! The windows' views, as the core hands them out (ARCHITECTURE.md, "How state reaches the windows"): rows with
//! stable keys and fingerprints, and the changes from one snapshot to the next.

pub mod diff;
pub mod feed;
pub mod live;
pub mod merged;
pub mod shape;
