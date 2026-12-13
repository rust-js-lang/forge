//! Per-invocation estimates. These reserve scheduler capacity, not OS resources.
use super::{Manifest, Task};
use crate::Result;
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, env, thread};

#[derive(Clone, Copy, Deserialize, Serialize, Debug, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(super) struct Size {
    cpus: u32,
    memory_mib: u32,
}
impl Size {
    pub(super) fn valid(self) -> bool {
        self.cpus > 0 && self.memory_mib > 0
    }
    pub(super) fn fits(self, other: Self) -> bool {
        self.cpus <= other.cpus && self.memory_mib <= other.memory_mib
    }
    fn intersect(self, other: Self) -> Self {
        Self {
            cpus: self.cpus.min(other.cpus),
            memory_mib: self.memory_mib.min(other.memory_mib),
        }
    }
    fn host() -> Result<Self> {
        let pages = unsafe { libc::sysconf(libc::_SC_PHYS_PAGES) };
        let size = unsafe { libc::sysconf(libc::_SC_PAGESIZE) };
        if pages <= 0 || size <= 0 {
            return Err("cannot determine physical RAM".into());
        }
        let host = Self {
            cpus: thread::available_parallelism()?.get().try_into()?,
            memory_mib: ((pages as u64)
                .checked_mul(size as u64)
                .ok_or("RAM overflow")?
                >> 20)
                .try_into()?,
        };
        #[cfg(target_os = "linux")]
        let host = linux_limits(
            host,
            std::path::Path::new("/sys/fs/cgroup"),
            &std::fs::read_to_string("/proc/self/cgroup")?,
        )?;
        Ok(host)
    }
}

// Include visible cgroup v2 ceilings on Linux. The OS can apply other
// restrictions too, so users can declare a lower project budget.
#[cfg(any(target_os = "linux", test))]
fn linux_limits(mut host: Size, root: &std::path::Path, groups: &str) -> Result<Size> {
    use std::{
        fs,
        path::{Component, Path},
    };
    let Some(path) = groups.lines().find_map(|line| line.strip_prefix("0::/")) else {
        return Ok(host);
    };
    let suffix = Path::new(path);
    let mut dir = root.to_owned();
    if suffix
        .components()
        .all(|c| matches!(c, Component::Normal(_)))
    {
        dir.push(suffix);
    }
    for folder in dir.ancestors().take_while(|p| p.starts_with(root)) {
        let file = folder.join("memory.max");
        if file.try_exists()? {
            let value = fs::read_to_string(file)?;
            if value.trim() != "max" {
                host.memory_mib = host.memory_mib.min(
                    (value.trim().parse::<u64>()? >> 20)
                        .try_into()
                        .unwrap_or(u32::MAX),
                );
            }
        }
    }
    Ok(host)
}

#[derive(Serialize)]
pub(super) struct Schedule {
    pub jobs: usize,
    os: &'static str,
    arch: &'static str,
    host: Option<Size>,
    budget: Option<Size>,
    effective: Option<Size>,
    requests: BTreeMap<String, Size>,
    reservations: BTreeMap<String, Size>,
    cargo_jobs: BTreeMap<String, u32>,
}

impl Schedule {
    pub fn new(manifest: &Manifest, tasks: &[&Task]) -> Result<Self> {
        let host = manifest.budget.map(|_| Size::host()).transpose()?;
        let cap = if tasks.iter().any(|t| t.cargo_jobs) {
            env::var_os("CARGO_BUILD_JOBS")
                .map(|value| {
                    value
                        .into_string()
                        .map_err(|_| "invalid CARGO_BUILD_JOBS")?
                        .parse::<u32>()
                        .ok()
                        .filter(|n| *n > 0)
                        .ok_or("expected positive integer CARGO_BUILD_JOBS")
                })
                .transpose()?
        } else {
            None
        };
        Self::resolve(manifest, tasks, host, cap)
    }
    fn resolve(
        manifest: &Manifest,
        tasks: &[&Task],
        host: Option<Size>,
        cap: Option<u32>,
    ) -> Result<Self> {
        let effective = manifest.budget.zip(host).map(|(b, h)| b.intersect(h));
        let mut plan = Self {
            jobs: manifest.jobs,
            os: env::consts::OS,
            arch: env::consts::ARCH,
            host,
            budget: manifest.budget,
            effective,
            requests: BTreeMap::new(),
            reservations: BTreeMap::new(),
            cargo_jobs: BTreeMap::new(),
        };
        if let Some(limit) = effective {
            for t in tasks {
                let mut size = t.reserve.ok_or("missing task reservation")?;
                plan.requests.insert(t.name.clone(), size);
                if t.cargo_jobs {
                    size.cpus = size.cpus.min(limit.cpus).min(cap.unwrap_or(u32::MAX));
                    plan.cargo_jobs.insert(t.name.clone(), size.cpus);
                }
                if !size.valid() || !size.fits(limit) {
                    return Err(format!(
                        "{} requires {size:?}, available budget {limit:?}",
                        t.name
                    )
                    .into());
                }
                plan.reservations.insert(t.name.clone(), size);
            }
        }
        Ok(plan)
    }
    pub fn admits<'a>(&self, candidate: &Task, active: impl Iterator<Item = &'a Task>) -> bool {
        let Some(mut left) = self.effective else {
            return true;
        };
        for task in active {
            let used = self.reservations[&task.name];
            if !used.fits(left) {
                return false;
            }
            left.cpus -= used.cpus;
            left.memory_mib -= used.memory_mib;
        }
        self.reservations[&candidate.name].fits(left)
    }
    pub fn jobs_for(&self, task: &Task) -> Option<u32> {
        self.cargo_jobs.get(&task.name).copied()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn visible_linux_memory_limits() {
        let root = std::env::temp_dir().join(format!("forge-cgroup-{}", std::process::id()));
        std::fs::create_dir(&root).unwrap();
        std::fs::create_dir_all(root.join("a/b")).unwrap();
        std::fs::write(root.join("memory.max"), "max\n").unwrap();
        std::fs::write(root.join("a/memory.max"), "536870912\n").unwrap();
        std::fs::write(root.join("a/b/memory.max"), "1073741824\n").unwrap();
        let host = Size {
            cpus: 8,
            memory_mib: 8192,
        };
        assert_eq!(
            linux_limits(host, &root, "0::/a/b").unwrap().memory_mib,
            512
        );
        assert_eq!(linux_limits(host, &root, "0::/../../a").unwrap(), host);
        std::fs::write(root.join("a/memory.max"), "bad").unwrap();
        assert!(linux_limits(host, &root, "0::/a/b").is_err());
        std::fs::remove_dir_all(root).unwrap();
    }

    fn fixture() -> Manifest {
        let tasks = [
            ("compile", 8, 100),
            ("second", 2, 20),
            ("tiny", 1, 10),
            ("wide", 1, 100),
            ("large", 10, 400),
        ]
        .map(|(name, cpus, memory)| {
            json!({
                "name":name,"argv":["true"],"timeout_seconds":10,"cargo_jobs":name=="compile",
                "reserve":{"cpus":cpus,"memory_mib":memory}
            })
        });
        serde_json::from_value(
            json!({"version":2,"jobs":4,"budget":{"cpus":10,"memory_mib":400},"tasks":tasks}),
        )
        .unwrap()
    }
    #[test]
    fn intersects_and_conserves_both_dimensions() {
        let m = fixture();
        let host = Some(Size {
            cpus: 9,
            memory_mib: 120,
        });
        let tasks = m.tasks.iter().collect::<Vec<_>>();
        assert!(Schedule::resolve(&m, &tasks, host, None).is_err());
        let plan = Schedule::resolve(&m, &tasks[..4], host, None).unwrap();
        let [compile, second, tiny, wide, ..] = tasks[..] else {
            unreachable!()
        };
        assert!(!plan.admits(second, [compile].into_iter())); // CPU
        assert!(!plan.admits(wide, [compile].into_iter())); // RAM
        assert!(plan.admits(tiny, [compile].into_iter())); // backfill
        assert!(plan.admits(second, [wide].into_iter())); // exact RAM fit
        assert!(!plan.admits(tiny, [wide, second].into_iter()));
        assert!(plan.admits(wide, [tiny].into_iter())); // release
        let small = Some(Size {
            cpus: 3,
            memory_mib: 120,
        });
        let plan = Schedule::resolve(&m, &tasks[..4], small, None).unwrap();
        assert_eq!(plan.jobs_for(compile), Some(3));
        assert_eq!(plan.jobs_for(tiny), None);
        let plan = Schedule::resolve(&m, &tasks[..4], small, Some(1)).unwrap();
        assert!(plan.admits(second, [compile].into_iter()));
        assert_eq!(plan.jobs_for(compile), Some(1));
        let big = Some(Size {
            cpus: u32::MAX,
            memory_mib: u32::MAX,
        });
        let plan = Schedule::resolve(&m, &tasks, big, None).unwrap();
        assert_eq!(plan.effective, m.budget);
    }
}
