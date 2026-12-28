use crate::state::IcydogPaths;
use std::collections::VecDeque;
use std::fs;
use std::path::PathBuf;

pub fn log_dir(paths: &IcydogPaths) -> PathBuf {
    paths.root.join("logs")
}

/// Route `tracing` events to daily-rotated `logs/icydog.log.<date>` files.
/// Console output stays untouched so CLI JSON and the MCP stdio protocol keep
/// working. The default filter is `info`; `RUST_LOG` overrides it.
pub fn init(paths: &IcydogPaths) {
    let dir = log_dir(paths);
    if fs::create_dir_all(&dir).is_err() {
        return;
    }
    let appender = tracing_appender::rolling::daily(&dir, "icydog.log");
    let filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info"));
    let _ = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(appender)
        .with_ansi(false)
        .try_init();
}

/// Remove all rotated log files so the desktop app starts each session with a
/// fresh log.
pub fn clear(paths: &IcydogPaths) {
    let Ok(entries) = fs::read_dir(log_dir(paths)) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_file()
            && path
                .file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.starts_with("icydog.log"))
        {
            let _ = fs::remove_file(path);
        }
    }
}

/// Read at most `max_lines` trailing lines across all rotated log files, oldest
/// file first.
pub fn read_recent(paths: &IcydogPaths, max_lines: usize) -> Vec<String> {
    if max_lines == 0 {
        return Vec::new();
    }
    let Ok(entries) = fs::read_dir(log_dir(paths)) else {
        return Vec::new();
    };
    let mut files: Vec<PathBuf> = entries
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .filter(|path| {
            path.is_file()
                && path
                    .file_name()
                    .and_then(|name| name.to_str())
                    .is_some_and(|name| name.starts_with("icydog.log"))
        })
        .collect();
    files.sort();
    let mut lines: VecDeque<String> = VecDeque::new();
    for file in files {
        let Ok(text) = fs::read_to_string(&file) else {
            continue;
        };
        for line in text.lines() {
            if lines.len() == max_lines {
                lines.pop_front();
            }
            lines.push_back(line.to_string());
        }
    }
    lines.into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_tail_across_rotated_files_in_order() {
        let tmp = tempfile::tempdir().unwrap();
        let paths = IcydogPaths::new(tmp.path().to_path_buf());
        let dir = log_dir(&paths);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("icydog.log.2026-12-20"), "a\nb\n").unwrap();
        fs::write(dir.join("icydog.log.2026-12-21"), "c\nd\n").unwrap();
        fs::write(dir.join("other.txt"), "ignored\n").unwrap();

        assert_eq!(read_recent(&paths, 10), vec!["a", "b", "c", "d"]);
        assert_eq!(read_recent(&paths, 2), vec!["c", "d"]);
        assert!(read_recent(&paths, 0).is_empty());
        assert!(read_recent(&IcydogPaths::new(tmp.path().join("missing")), 5).is_empty());

        clear(&paths);
        assert!(read_recent(&paths, 10).is_empty());
        assert!(dir.join("other.txt").exists());
    }
}
