//! The safety rules behind a commit.
//!
//! A real database never switches these off. Here it is possible, so the crash
//! tester can show what each rule is for.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rules {
    /// Write changed pages to the log before changing the database.
    pub write_log: bool,
    /// Wait until the log is safely stored before changing the database.
    pub sync_log: bool,
    /// Ignore a log whose checksums are wrong.
    pub check_log: bool,
    /// Wait until the database is safely stored before emptying the log.
    pub sync_database: bool,
}

impl Default for Rules {
    fn default() -> Self {
        Self {
            write_log: true,
            sync_log: true,
            check_log: true,
            sync_database: true,
        }
    }
}

impl Rules {
    pub const NAMES: [&str; 4] = ["write-log", "sync-log", "check-log", "sync-database"];

    /// Switches one rule off. Returns whether the name is known.
    pub fn switch_off(&mut self, name: &str) -> bool {
        let rule = match name {
            "write-log" => &mut self.write_log,
            "sync-log" => &mut self.sync_log,
            "check-log" => &mut self.check_log,
            "sync-database" => &mut self.sync_database,
            _ => return false,
        };
        *rule = false;
        true
    }
}
