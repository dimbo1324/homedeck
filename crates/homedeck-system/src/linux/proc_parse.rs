//! Parsers for the per-process and machine-wide files of `/proc`.

use crate::model::CpuTicks;

const BYTES_PER_KIB: u64 = 1024;
const MILLIS_PER_SEC: u64 = 1_000;

/// Indexes among the whitespace-separated fields that follow `(comm)` in
/// `/proc/[pid]/stat`: field N of proc(5) is at N - 3, `state` being field 3.
const STAT_PPID_INDEX: usize = 1;
const STAT_FLAGS_INDEX: usize = 6;
const STAT_USER_TICKS_INDEX: usize = 11;
const STAT_SYSTEM_TICKS_INDEX: usize = 12;
const STAT_NICE_INDEX: usize = 16;
const STAT_THREADS_INDEX: usize = 17;
const STAT_START_TICKS_INDEX: usize = 19;

/// `PF_KTHREAD` of `include/linux/sched.h`.
const KERNEL_THREAD_FLAG: u64 = 0x0020_0000;
/// `kthreadd`, the parent of every kernel thread.
const KTHREADD_PID: u32 = 2;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct StatFields {
    pub(crate) name: String,
    pub(crate) parent_pid: Option<u32>,
    flags: Option<u64>,
    user_ticks: Option<u64>,
    system_ticks: Option<u64>,
    pub(crate) nice: Option<i32>,
    pub(crate) threads: Option<u32>,
    /// Clock ticks between boot and the start of the process.
    pub(crate) start_ticks: Option<u64>,
}

impl StatFields {
    pub(crate) fn is_kernel_thread(&self, pid: u32) -> bool {
        pid == KTHREADD_PID
            || self.parent_pid == Some(KTHREADD_PID)
            || self
                .flags
                .is_some_and(|flags| flags & KERNEL_THREAD_FLAG != 0)
    }

    pub(crate) fn cpu_time_ms(&self, ticks_per_second: u64) -> Option<u64> {
        let ticks = self.user_ticks?.checked_add(self.system_ticks?)?;
        ticks_to_ms(ticks, ticks_per_second)
    }

    /// Unix epoch milliseconds, from the boot time in whole seconds.
    pub(crate) fn started_at_ms(&self, boot_time: u64, ticks_per_second: u64) -> Option<u64> {
        let since_boot = ticks_to_ms(self.start_ticks?, ticks_per_second)?;
        boot_time
            .checked_mul(MILLIS_PER_SEC)?
            .checked_add(since_boot)
    }
}

fn ticks_to_ms(ticks: u64, ticks_per_second: u64) -> Option<u64> {
    ticks
        .checked_mul(MILLIS_PER_SEC)?
        .checked_div(ticks_per_second)
}

/// The command name may itself contain spaces and `)`, so it ends at the *last* `)`.
pub(crate) fn parse_stat(text: &str) -> Option<StatFields> {
    let open = text.find('(')?;
    let close = text.rfind(')')?;
    if close < open {
        return None;
    }
    let name = text[open + 1..close].to_owned();
    let rest: Vec<&str> = text[close + 1..].split_whitespace().collect();
    let number = |index: usize| rest.get(index).and_then(|field| field.parse::<u64>().ok());
    Some(StatFields {
        name,
        parent_pid: number(STAT_PPID_INDEX)
            .and_then(|pid| u32::try_from(pid).ok())
            .filter(|&pid| pid != 0),
        flags: number(STAT_FLAGS_INDEX),
        user_ticks: number(STAT_USER_TICKS_INDEX),
        system_ticks: number(STAT_SYSTEM_TICKS_INDEX),
        nice: rest
            .get(STAT_NICE_INDEX)
            .and_then(|field| field.parse().ok()),
        threads: number(STAT_THREADS_INDEX).and_then(|count| u32::try_from(count).ok()),
        start_ticks: number(STAT_START_TICKS_INDEX),
    })
}

/// The first number after `key` on the line that starts with it.
fn keyed_number(text: &str, key: &str) -> Option<u64> {
    text.lines()
        .find_map(|line| line.strip_prefix(key))?
        .split_whitespace()
        .next()?
        .parse()
        .ok()
}

fn keyed_kib(text: &str, key: &str) -> Option<u64> {
    keyed_number(text, key)?.checked_mul(BYTES_PER_KIB)
}

pub(crate) fn parse_vm_rss(status: &str) -> Option<u64> {
    keyed_kib(status, "VmRSS:")
}

/// Whether the real, effective and saved user ids in `/proc/[pid]/status` are all
/// `uid`. A set-user-id program started by the user does not count as theirs.
pub(crate) fn owned_by(status: &str, uid: u32) -> Option<bool> {
    let line = status.lines().find_map(|line| line.strip_prefix("Uid:"))?;
    let ids: Vec<u32> = line
        .split_whitespace()
        .take(3)
        .map(str::parse)
        .collect::<Result<_, _>>()
        .ok()?;
    (ids.len() == 3).then(|| ids.iter().all(|&id| id == uid))
}

/// Storage bytes read and written, from `/proc/[pid]/io`.
pub(crate) fn parse_io(io: &str) -> (Option<u64>, Option<u64>) {
    (
        keyed_number(io, "read_bytes:"),
        keyed_number(io, "write_bytes:"),
    )
}

/// The boot time in Unix seconds, from `/proc/stat`.
pub(crate) fn parse_boot_time(stat: &str) -> Option<u64> {
    keyed_number(stat, "btime ")
}

/// Total and available bytes, from `/proc/meminfo`.
pub(crate) fn parse_meminfo(meminfo: &str) -> (Option<u64>, Option<u64>) {
    (
        keyed_kib(meminfo, "MemTotal:"),
        keyed_kib(meminfo, "MemAvailable:"),
    )
}

/// The aggregate `cpu` line of `/proc/stat`: user, nice, system, idle, iowait, irq,
/// softirq and steal, in clock ticks. Guest time is already inside user and nice.
pub(crate) fn parse_cpu_ticks(stat: &str) -> Option<CpuTicks> {
    const FIELDS: usize = 8;
    const IDLE: usize = 3;
    const IOWAIT: usize = 4;
    let line = stat
        .lines()
        .find(|line| line.split_whitespace().next() == Some("cpu"))?;
    let mut values = [0u64; FIELDS];
    let mut count = 0;
    for (slot, field) in values.iter_mut().zip(line.split_whitespace().skip(1)) {
        *slot = field.parse().ok()?;
        count += 1;
    }
    if count <= IOWAIT {
        return None;
    }
    let total = values
        .iter()
        .fold(0u64, |sum, &value| sum.saturating_add(value));
    let idle = values[IDLE].saturating_add(values[IOWAIT]);
    Some(CpuTicks {
        busy: total.saturating_sub(idle),
        total,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cpu_line_sums_fields_and_counts_iowait_as_idle() {
        let stat = "cpu  100 10 50 800 20 5 5 10 0 0\ncpu0 1 2 3 4 5 6 7 8 0 0\nintr 1\n";
        assert_eq!(
            parse_cpu_ticks(stat),
            Some(CpuTicks {
                busy: 180,
                total: 1000
            })
        );
    }

    #[test]
    fn old_kernel_cpu_line_without_steal_still_parses() {
        assert_eq!(
            parse_cpu_ticks("cpu 1 2 3 4 5\n"),
            Some(CpuTicks { busy: 6, total: 15 })
        );
    }

    #[test]
    fn missing_or_malformed_cpu_line_is_none() {
        assert_eq!(parse_cpu_ticks("cpu0 1 2 3 4 5\n"), None);
        assert_eq!(parse_cpu_ticks("cpu 1 2 x 4 5\n"), None);
        assert_eq!(parse_cpu_ticks("cpu 1 2\n"), None);
        assert_eq!(parse_cpu_ticks(""), None);
    }

    const BASH: &str = "1234 (bash) S 1000 1234 1234 34816 1234 4194304 1 2 3 4 150 50 7 8 20 \
                        -5 3 0 100 1000 200 18446744073709551615";

    #[test]
    fn stat_with_a_plain_name() {
        let fields = parse_stat(BASH).unwrap();
        assert_eq!(fields.name, "bash");
        assert_eq!(fields.parent_pid, Some(1000));
        assert_eq!(fields.threads, Some(3));
        assert_eq!(fields.nice, Some(-5));
        assert_eq!(fields.start_ticks, Some(100));
        assert_eq!(fields.cpu_time_ms(100), Some(2_000));
        assert_eq!(
            fields.started_at_ms(1_700_000_000, 100),
            Some(1_700_000_001_000)
        );
        assert!(!fields.is_kernel_thread(1234));
    }

    #[test]
    fn stat_name_with_spaces_and_closing_parentheses() {
        let text = "77 (my (odd) name) ) R 5 77 77 0 -1 0 0 0 0 0 0 0 0 0 20 0 12 0 9 9 9";
        let fields = parse_stat(text).unwrap();
        assert_eq!(fields.name, "my (odd) name) ");
        assert_eq!(fields.parent_pid, Some(5));
        assert_eq!(fields.threads, Some(12));
        assert_eq!(fields.start_ticks, Some(9));
    }

    #[test]
    fn stat_parent_zero_means_no_parent() {
        let text = "1 (systemd) S 0 1 1 0 -1 0 0 0 0 0 0 0 0 0 20 0 1 0 1 1 1";
        assert_eq!(parse_stat(text).unwrap().parent_pid, None);
    }

    #[test]
    fn stat_truncated_or_garbled_is_handled() {
        assert_eq!(parse_stat("no parentheses here"), None);
        assert_eq!(parse_stat("1 )odd( S"), None);
        let short = parse_stat("9 (short) S").unwrap();
        assert_eq!(short.name, "short");
        assert_eq!(short.parent_pid, None);
        assert_eq!(short.threads, None);
        assert_eq!(short.cpu_time_ms(100), None);
        assert_eq!(short.started_at_ms(1, 100), None);
        assert_eq!(parse_stat(BASH).unwrap().cpu_time_ms(0), None);
    }

    #[test]
    fn kernel_threads_are_recognised_by_flag_or_parent() {
        let flagged = "50 (worker) I 7 0 0 0 -1 69238880 0 0";
        assert!(parse_stat(flagged).unwrap().is_kernel_thread(50));
        let child = "51 (worker) I 2 0 0 0 -1 0 0 0";
        assert!(parse_stat(child).unwrap().is_kernel_thread(51));
        let kthreadd = "2 (kthreadd) S 0 0 0 0 -1 0 0 0";
        assert!(parse_stat(kthreadd).unwrap().is_kernel_thread(2));
    }

    #[test]
    fn vm_rss_is_converted_from_kib() {
        let status = "Name:\tbash\nVmPeak:\t  9000 kB\nVmRSS:\t    5120 kB\nThreads:\t1\n";
        assert_eq!(parse_vm_rss(status), Some(5120 * 1024));
        assert_eq!(parse_vm_rss("Name:\tkthreadd\nThreads:\t1\n"), None);
    }

    #[test]
    fn ownership_needs_all_three_ids() {
        let status = |ids: &str| format!("Name:\tx\nUid:\t{ids}\nGid:\t0\t0\t0\t0\n");
        assert_eq!(
            owned_by(&status("1000\t1000\t1000\t1000"), 1000),
            Some(true)
        );
        // `sudo` or another set-user-id program started by the user.
        assert_eq!(owned_by(&status("1000\t0\t0\t0"), 1000), Some(false));
        assert_eq!(owned_by(&status("1000\t1000\t0\t1000"), 1000), Some(false));
        assert_eq!(owned_by(&status("0\t1000\t1000\t1000"), 1000), Some(false));
        assert_eq!(owned_by(&status("1000\t1000"), 1000), None);
        assert_eq!(owned_by("Name:\tx\n", 1000), None);
    }

    #[test]
    fn io_boot_time_and_memory_are_read_by_key() {
        let io = "rchar: 9\nwchar: 9\nread_bytes: 4096\nwrite_bytes: 8192\n\
                  cancelled_write_bytes: 1\n";
        assert_eq!(parse_io(io), (Some(4096), Some(8192)));
        assert_eq!(parse_io(""), (None, None));
        assert_eq!(
            parse_boot_time("cpu  1 2 3\nbtime 1700000000\nprocesses 5\n"),
            Some(1_700_000_000)
        );
        assert_eq!(parse_boot_time("cpu 1\n"), None);
        let meminfo = "MemTotal:       16000 kB\nMemFree: 1 kB\nMemAvailable:    8000 kB\n";
        assert_eq!(parse_meminfo(meminfo), (Some(16_384_000), Some(8_192_000)));
    }

    #[test]
    fn meminfo_without_available_memory_keeps_the_total() {
        let old_kernel = "MemTotal:       16000 kB\nMemFree:         100 kB\n";
        assert_eq!(parse_meminfo(old_kernel), (Some(16_384_000), None));
    }

    #[test]
    fn malformed_meminfo_yields_no_figures() {
        assert_eq!(parse_meminfo(""), (None, None));
        assert_eq!(parse_meminfo("MemTotal: lots kB\n"), (None, None));
        assert_eq!(parse_meminfo("MemTotal:\nMemAvailable:\n"), (None, None));
        assert_eq!(parse_meminfo("MemTotal: -5 kB\n"), (None, None));
        assert_eq!(parse_meminfo("  MemTotal: 5 kB\n"), (None, None));
    }

    #[test]
    fn meminfo_value_that_overflows_in_bytes_is_none() {
        let meminfo = format!("MemTotal: {} kB\n", u64::MAX);
        assert_eq!(parse_meminfo(&meminfo), (None, None));
    }

    #[test]
    fn cpu_line_ignores_fields_after_steal() {
        assert_eq!(
            parse_cpu_ticks("cpu 1 2 3 4 5 6 7 8 9 10\n"),
            Some(CpuTicks {
                busy: 27,
                total: 36
            })
        );
    }

    #[test]
    fn cpu_line_with_negative_or_bare_content_is_none() {
        assert_eq!(parse_cpu_ticks("cpu 1 -2 3 4 5\n"), None);
        assert_eq!(parse_cpu_ticks("cpu\n"), None);
        assert_eq!(parse_cpu_ticks("cpu 1 2 3 4\n"), None);
        assert_eq!(parse_cpu_ticks("intr 1 2 3 4 5\n"), None);
    }

    #[test]
    fn cpu_line_of_zeros_and_huge_values_does_not_overflow() {
        assert_eq!(
            parse_cpu_ticks("cpu 0 0 0 0 0\n"),
            Some(CpuTicks { busy: 0, total: 0 })
        );
        let huge = format!("cpu {} {} 0 0 0\n", u64::MAX, u64::MAX);
        assert_eq!(
            parse_cpu_ticks(&huge),
            Some(CpuTicks {
                busy: u64::MAX,
                total: u64::MAX
            })
        );
    }

    #[test]
    fn cpu_line_separated_by_tabs_parses() {
        assert_eq!(
            parse_cpu_ticks("cpu\t1\t2\t3\t4\t5\n"),
            Some(CpuTicks { busy: 6, total: 15 })
        );
    }

    #[test]
    fn malformed_boot_time_is_none() {
        assert_eq!(parse_boot_time("btime soon\n"), None);
        assert_eq!(parse_boot_time("btime\n"), None);
        assert_eq!(parse_boot_time("btime 1700000000"), Some(1_700_000_000));
    }

    #[test]
    fn malformed_vm_rss_is_none() {
        assert_eq!(parse_vm_rss("VmRSS:\tmuch kB\n"), None);
        assert_eq!(parse_vm_rss(&format!("VmRSS: {} kB\n", u64::MAX)), None);
        assert_eq!(parse_vm_rss(""), None);
    }
}
