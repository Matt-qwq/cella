//! CPU quota-aware worker count for the row reader.
//!
//! Linux cgroup CPU limits are a fraction of a core: `CPUQuota=150%` is 150000/100000. Rust's
//! `available_parallelism` reports the floor of a quota (1 here), which would leave the reader
//! with one decode thread although half a core of its quota is unused. The reader scales by
//! ceilings instead: ceil(quota) workers, further capped by the online CPUs and the CPUs the
//! process is allowed (cpuset), and at most 8. Without a finite, readable quota (or on every
//! platform other than Linux) the previous `available_parallelism` answer is kept.

#![cfg_attr(not(target_os = "linux"), allow(dead_code))]

/// Workers for a finite quota of `quota` microseconds per `period` microseconds.
///
/// `None` when either value is zero or the quota is `max`/negative (no limit); the caller then
/// falls back to `available_parallelism`.
fn workers_for(quota: u64, period: u64) -> Option<usize> {
    if quota == 0 || period == 0 {
        return None;
    }
    let workers = u128::from(quota).div_ceil(u128::from(period)).clamp(1, 8);
    usize::try_from(workers).ok()
}

/// A cgroup v2 `cpu.max` file: `<quota> <period>` or `max <period>`.
pub(crate) fn cpu_max_workers(text: &str) -> Option<usize> {
    let mut parts = text.split_whitespace();
    let quota = parts.next()?;
    let period = parts.next()?;
    if parts.next().is_some() || quota.eq_ignore_ascii_case("max") {
        return None;
    }
    let quota: u64 = quota.parse().ok()?;
    let period: u64 = period.parse().ok()?;
    workers_for(quota, period)
}

/// cgroup v1 `cpu.cfs_quota_us` and `cpu.cfs_period_us` file contents. `-1` (or any non-positive
/// quota), a zero period and malformed text are all "no finite limit".
pub(crate) fn cfs_workers(quota: &str, period: &str) -> Option<usize> {
    let quota: i64 = quota.trim().parse().ok()?;
    let period: i64 = period.trim().parse().ok()?;
    if quota <= 0 || period <= 0 {
        return None;
    }
    workers_for(u64::try_from(quota).ok()?, u64::try_from(period).ok()?)
}

/// The cgroup v2 path from `/proc/self/cgroup`: a line `0::<path>`.
fn cgroup_v2_path(contents: &str) -> Option<&str> {
    contents.lines().find_map(|line| line.strip_prefix("0::"))
}

/// The cgroup v1 CPU-controller path from `/proc/self/cgroup`: the controller list contains `cpu`.
fn cgroup_v1_cpu_path(contents: &str) -> Option<&str> {
    contents.lines().find_map(|line| {
        let mut fields = line.splitn(3, ':');
        let _id = fields.next()?;
        let controllers = fields.next()?;
        let path = fields.next()?;
        controllers.split(',').any(|c| c == "cpu").then_some(path)
    })
}

/// The file under a cgroup mount for `cgroup`'s path. A root cgroup path (`/`) is the mount root.
fn cgroup_file_path(base: &str, cgroup: &str, file: &str) -> String {
    let path = cgroup.trim().trim_matches('/');
    if path.is_empty() { format!("{base}/{file}") } else { format!("{base}/{path}/{file}") }
}

/// Quota workers from the cgroup file contents a reader supplies. A missing, unreadable, `max`,
/// zero or malformed quota file is `None`, so the caller falls back to `available_parallelism`.
fn quota_from_reader(cgroup: &str, read: &impl Fn(&str) -> Option<String>) -> Option<usize> {
    if let Some(path) = cgroup_v2_path(cgroup) {
        let file = cgroup_file_path("/sys/fs/cgroup", path, "cpu.max");
        if let Some(text) = read(&file)
            && let Some(workers) = cpu_max_workers(&text)
        {
            return Some(workers);
        }
    }
    if let Some(path) = cgroup_v1_cpu_path(cgroup) {
        for base in ["/sys/fs/cgroup/cpu,cpuacct", "/sys/fs/cgroup/cpu"] {
            let quota = read(&cgroup_file_path(base, path, "cpu.cfs_quota_us"));
            let period = read(&cgroup_file_path(base, path, "cpu.cfs_period_us"));
            if let (Some(quota), Some(period)) = (quota, period)
                && let Some(workers) = cfs_workers(&quota, &period)
            {
                return Some(workers);
            }
        }
    }
    None
}

/// The number of CPUs in a Linux CPU list (`0-3,8,10-11`). `None` for empty or malformed input.
fn cpu_list_count(text: &str) -> Option<usize> {
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    let mut count = 0usize;
    for part in text.split(',') {
        let part = part.trim();
        if part.is_empty() {
            return None;
        }
        let mut bounds = part.split('-');
        let start: usize = bounds.next()?.trim().parse().ok()?;
        let end = match bounds.next() {
            Some(end) => {
                let end: usize = end.trim().parse().ok()?;
                if end < start {
                    return None;
                }
                end
            }
            None => start,
        };
        if bounds.next().is_some() {
            return None;
        }
        count = count.saturating_add(end.checked_sub(start)?.checked_add(1)?);
    }
    (count > 0).then_some(count)
}

/// The `Cpus_allowed_list` count from `/proc/self/status` (the process's cpuset).
fn cpus_allowed_count(status: &str) -> Option<usize> {
    status.lines().find_map(|line| line.trim_start().strip_prefix("Cpus_allowed_list:").and_then(cpu_list_count))
}

/// The final worker count: a finite quota's ceiling, capped by the online CPUs and the allowed
/// CPUs, else the caller's `available_parallelism` answer. A missing/invalid online or allowed
/// list falls back to `available` for that bound. Always clamped to 1..=8.
pub(crate) fn choose_workers(quota: Option<usize>, online: Option<usize>, allowed: Option<usize>, available: usize) -> usize {
    let available = available.clamp(1, 8);
    match quota {
        Some(quota) => {
            let online = online.unwrap_or(available).max(1);
            let allowed = allowed.unwrap_or(available).max(1);
            quota.min(online).min(allowed).clamp(1, 8)
        }
        None => available,
    }
}

/// Read this process's cgroup quota, online CPUs and allowed CPUs on Linux and decide the worker
/// count. Unreadable or invalid files fall back to `available` (or no quota). Always returns 1..=8.
#[cfg(target_os = "linux")]
pub(crate) fn detect_workers(available: usize) -> usize {
    let quota =
        std::fs::read_to_string("/proc/self/cgroup").ok().and_then(|cgroup| quota_from_reader(&cgroup, &|path| std::fs::read_to_string(path).ok()));
    let online = std::fs::read_to_string("/sys/devices/system/cpu/online").ok().and_then(|text| cpu_list_count(&text));
    let allowed = std::fs::read_to_string("/proc/self/status").ok().and_then(|text| cpus_allowed_count(&text));
    choose_workers(quota, online, allowed, available)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn v2_quota_reads_integers_fractions_and_limits() {
        assert_eq!(cpu_max_workers("150000 100000\n"), Some(2));
        assert_eq!(cpu_max_workers("100000 100000\n"), Some(1));
        assert_eq!(cpu_max_workers("50000 100000\n"), Some(1), "under one core still one worker");
        assert_eq!(cpu_max_workers("300000 100000\n"), Some(3));
        assert_eq!(cpu_max_workers("900000 100000\n"), Some(8), "capped at eight");
        assert_eq!(cpu_max_workers("1500000 10000\n"), Some(8), "huge ratios are capped");
        assert_eq!(cpu_max_workers("max 100000\n"), None);
        assert_eq!(cpu_max_workers("0 100000\n"), None);
        assert_eq!(cpu_max_workers("150000 0\n"), None);
        assert_eq!(cpu_max_workers("nonsense 100000\n"), None);
        assert_eq!(cpu_max_workers("150000\n"), None);
        assert_eq!(cpu_max_workers("150000 100000 extra\n"), None);
        assert_eq!(cpu_max_workers(""), None);
    }

    #[test]
    fn v1_quota_reads_integers_fractions_and_limits() {
        assert_eq!(cfs_workers("150000\n", "100000\n"), Some(2));
        assert_eq!(cfs_workers("100000", "100000"), Some(1));
        assert_eq!(cfs_workers("50000", "100000"), Some(1), "under one core still one worker");
        assert_eq!(cfs_workers("300000", "100000"), Some(3));
        assert_eq!(cfs_workers("900000", "100000"), Some(8), "capped at eight");
        assert_eq!(cfs_workers("-1", "100000"), None, "unlimited");
        assert_eq!(cfs_workers("0", "100000"), None);
        assert_eq!(cfs_workers("150000", "0"), None);
        assert_eq!(cfs_workers("nonsense", "100000"), None);
        assert_eq!(cfs_workers("150000", "nonsense"), None);
        assert_eq!(cfs_workers("", "100000"), None);
    }

    #[test]
    fn cgroup_paths_and_missing_files_fall_back() {
        let proc = "12:memory:/x\n4:cpu,cpuacct:/user.slice/app.scope\n0::/user.slice/app.scope\n";
        assert_eq!(cgroup_v2_path(proc), Some("/user.slice/app.scope"));
        assert_eq!(cgroup_v1_cpu_path("12:memory:/x\n4:cpu,cpuacct:/a/b\n"), Some("/a/b"));
        assert_eq!(cgroup_v1_cpu_path("12:memory:/x\n4:cpuset:/a/b\n"), None);
        assert_eq!(cgroup_v1_cpu_path("12:cpuacct:/a/b\n"), None);
        assert_eq!(cgroup_file_path("/sys/fs/cgroup", "/", "cpu.max"), "/sys/fs/cgroup/cpu.max");
        assert_eq!(cgroup_file_path("/sys/fs/cgroup", "/a/b/", "cpu.max"), "/sys/fs/cgroup/a/b/cpu.max");

        // A missing file, an unlimited `max`, and malformed content all fall back.
        let missing = |_: &str| None;
        assert_eq!(quota_from_reader("0::/a/b\n", &missing), None);
        let unlimited = |_: &str| Some("max 100000".to_string());
        assert_eq!(quota_from_reader("0::/a/b\n", &unlimited), None);
        let zero = |_: &str| Some("0 100000".to_string());
        assert_eq!(quota_from_reader("0::/a/b\n", &zero), None);
        assert_eq!(choose_workers(None, None, None, 3), 3, "no quota keeps available_parallelism");
        assert_eq!(choose_workers(None, Some(16), Some(16), 1), 1);
        assert_eq!(choose_workers(Some(2), Some(16), Some(16), 1), 2, "150% quota: two workers despite available_parallelism's quota floor of one");
        assert_eq!(choose_workers(Some(8), Some(4), Some(4), 4), 4, "four online CPUs cap a larger quota");
        assert_eq!(choose_workers(Some(8), Some(16), Some(2), 4), 2, "a two-CPU cpuset caps a larger quota");
        assert_eq!(choose_workers(Some(8), None, None, 3), 3, "unreadable online/allowed lists fall back to available_parallelism");
        assert_eq!(choose_workers(Some(8), Some(16), None, 3), 3, "a missing allowed list falls back");
        assert_eq!(choose_workers(Some(8), None, Some(2), 4), 2, "a missing online list falls back");
        assert_eq!(choose_workers(Some(9), Some(16), Some(16), 4), 8, "final ceiling");

        let v2 = |path: &str| (path == "/sys/fs/cgroup/a/b/cpu.max").then(|| "150000 100000".to_string());
        assert_eq!(quota_from_reader("0::/a/b\n", &v2), Some(2));
        let v1 = |path: &str| match path {
            "/sys/fs/cgroup/cpu,cpuacct/a/b/cpu.cfs_quota_us" => Some("150000".to_string()),
            "/sys/fs/cgroup/cpu,cpuacct/a/b/cpu.cfs_period_us" => Some("100000".to_string()),
            _ => None,
        };
        assert_eq!(quota_from_reader("4:cpu:/a/b\n", &v1), Some(2));
        let v1_fallback = |path: &str| match path {
            "/sys/fs/cgroup/cpu/a/b/cpu.cfs_quota_us" => Some("300000".to_string()),
            "/sys/fs/cgroup/cpu/a/b/cpu.cfs_period_us" => Some("100000".to_string()),
            _ => None,
        };
        assert_eq!(quota_from_reader("4:cpu:/a/b\n", &v1_fallback), Some(3));
        assert_eq!(quota_from_reader("4:memory:/a/b\n", &v1), None);
    }

    #[test]
    fn cpu_lists_parse_ranges_counts_and_bad_text() {
        assert_eq!(cpu_list_count("0-3,8,10-11\n"), Some(7));
        assert_eq!(cpu_list_count("0"), Some(1));
        assert_eq!(cpu_list_count("0-0"), Some(1));
        assert_eq!(cpu_list_count(" 0-1 , 4 "), Some(3));
        assert_eq!(cpu_list_count(""), None);
        assert_eq!(cpu_list_count("0-1,"), None);
        assert_eq!(cpu_list_count("3-1"), None);
        assert_eq!(cpu_list_count("0-"), None);
        assert_eq!(cpu_list_count("-1"), None);
        assert_eq!(cpu_list_count("x"), None);
        let status = "Name:\tprobe\nCpus_allowed_list:\t0-1,8\n";
        assert_eq!(cpus_allowed_count(status), Some(3));
        assert_eq!(cpus_allowed_count("Name:\tprobe\n"), None);
        let status = "Name:\tprobe\nCpus_allowed_list:\t0-1,\n";
        assert_eq!(cpus_allowed_count(status), None);
    }
}
