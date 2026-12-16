//! Planning and execution engine.
//!
//! Current status: an opaque, provider-neutral shell plan only; nothing is scheduled or executed.
//! Accepted design and open choices are recorded in the repository PLAN.md.
//! This crate does not establish runtime support or security/compatibility guarantees.

use std::time::Duration;

/// Jobs in planned order, each with its prerequisites, owned `sh` scripts in step order and an
/// optional declared timeout that is retained but neither defaulted nor enforced.
///
/// Private and unstable: not a public plan schema. Scripts are never rendered, so the type has
/// no `Debug`, `Clone` or serialization. Equality is exact, including order and timeouts.
#[derive(PartialEq, Eq)]
pub struct ShellPlan {
    jobs: Vec<PlannedJob>,
}

#[derive(PartialEq, Eq)]
struct PlannedJob {
    id: String,
    needs: Vec<String>,
    scripts: Vec<String>,
    timeout: Option<Duration>,
}

impl ShellPlan {
    /// Plan `(id, needs, scripts)` jobs in the given order, taking ownership of each script.
    /// None unless there is at least one job, IDs are nonempty and unique, every prerequisite is an earlier
    /// job, and each job has one or more nonblank scripts without NUL.
    pub fn new(jobs: impl IntoIterator<Item = (String, Vec<String>, Vec<String>)>) -> Option<Self> {
        Self::with_timeouts(jobs.into_iter().map(|(id, needs, s)| (id, needs, s, None)))
    }

    /// As [`ShellPlan::new`], with each job's optional timeout retained as given.
    pub fn with_timeouts(
        jobs: impl IntoIterator<Item = (String, Vec<String>, Vec<String>, Option<Duration>)>,
    ) -> Option<Self> {
        let mut planned = Vec::new();
        let mut known = std::collections::HashSet::new();
        for (id, needs, scripts, timeout) in jobs {
            let literal = |script: &String| !script.trim().is_empty() && !script.contains('\0');
            let valid = !scripts.is_empty() && scripts.iter().all(literal);
            if id.is_empty()
                || !needs.iter().all(|need| known.contains(need))
                || !known.insert(id.clone())
                || !valid
            {
                return None;
            }
            planned.push(PlannedJob {
                id,
                needs,
                scripts,
                timeout,
            });
        }
        (!planned.is_empty()).then_some(ShellPlan { jobs: planned })
    }

    /// The planned shell; the only one this plan holds.
    pub fn shell(&self) -> &'static str {
        "sh"
    }

    /// Each job's ID, prerequisites and script lengths in bytes, in planned order.
    pub fn jobs(&self) -> impl Iterator<Item = (&str, &[String], Vec<usize>)> {
        self.jobs.iter().map(|job| {
            let lens = job.scripts.iter().map(String::len).collect();
            (job.id.as_str(), job.needs.as_slice(), lens)
        })
    }

    /// Each job's ID and retained timeout, in planned order.
    pub fn timeouts(&self) -> impl Iterator<Item = (&str, Option<Duration>)> {
        self.jobs.iter().map(|job| (job.id.as_str(), job.timeout))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn job(id: &str, needs: &[&str], scripts: &[&str]) -> (String, Vec<String>, Vec<String>) {
        let owned = |items: &[&str]| items.iter().map(|item| item.to_string()).collect();
        (id.to_owned(), owned(needs), owned(scripts))
    }

    #[test]
    fn owns_distinct_equal_length_scripts_in_order_with_dependencies() {
        let plan = ShellPlan::new([
            job("b", &[], &["echo one", "echo two"]),
            job("a", &["b", "b"], &["echo two"]),
        ])
        .unwrap();
        let ids: Vec<_> = plan.jobs.iter().map(|job| job.id.as_str()).collect();
        assert_eq!((plan.shell(), ids), ("sh", vec!["b", "a"]));
        assert_eq!(plan.jobs[0].scripts, ["echo one", "echo two"]);
        assert_eq!(
            (&plan.jobs[1].needs, &plan.jobs[1].scripts),
            (&vec!["b".to_owned(); 2], &vec!["echo two".to_owned()])
        );
        let views: Vec<_> = plan
            .jobs()
            .map(|(id, needs, lens)| (id, needs.len(), lens))
            .collect();
        assert_eq!(views, [("b", 0, vec![8, 8]), ("a", 2, vec![8])]);
        assert_eq!(
            plan.timeouts().collect::<Vec<_>>(),
            [("b", None), ("a", None)]
        );
    }

    #[test]
    fn retains_distinct_job_timeouts_without_defaults() {
        let timed = |(id, needs, scripts): (String, Vec<String>, Vec<String>),
                     secs: Option<u64>| {
            (id, needs, scripts, secs.map(Duration::from_secs))
        };
        let plan = ShellPlan::with_timeouts([
            timed(job("a", &[], &["true"]), Some(300)),
            timed(job("b", &["a"], &["true"]), Some(60)),
            timed(job("c", &[], &["true"]), None),
        ])
        .unwrap();
        let expected = [Some(300), Some(60), None].map(|s| s.map(Duration::from_secs));
        let found: Vec<_> = plan.timeouts().collect();
        assert_eq!(found, [("a", expected[0]), ("b", expected[1]), ("c", None)]);
        let bad = [timed(job("b", &["a"], &["true"]), Some(60))];
        assert!(ShellPlan::with_timeouts(bad).is_none());
    }

    #[test]
    fn equality_covers_ids_edges_scripts_order_and_timeouts() {
        let plan = |needs: &[&str], script: &str, secs: Option<u64>| {
            let (id, needs, scripts) = job("b", needs, &[script, "true"]);
            let first = ("a".to_owned(), vec![], vec!["true".to_owned()], None);
            let second = (id, needs, scripts, secs.map(Duration::from_secs));
            ShellPlan::with_timeouts([first, second]).unwrap()
        };
        let base = plan(&["a"], "echo one", None);
        assert!(base == plan(&["a"], "echo one", None));
        assert!(base != plan(&["a"], "echo two", None));
        assert!(base != plan(&["a", "a"], "echo one", None));
        assert!(base != plan(&["a"], "echo one", Some(60)));
        let pair = |ids: [&str; 2]| ShellPlan::new(ids.map(|id| job(id, &[], &["true"])));
        assert!(pair(["a", "b"]) != pair(["b", "a"]));
    }

    #[test]
    fn refuses_invalid_plans() {
        let ok = || job("a", &[], &["true"]);
        let refused = [
            vec![],
            vec![job("a", &[], &[])],
            vec![job("a", &[], &[" \n"])],
            vec![job("a", &[], &["true", "a\0"])],
            vec![ok(), ok()],
            vec![job("", &[], &["true"])],
            vec![job("b", &["a"], &["true"]), ok()],
            vec![job("a", &["a"], &["true"])],
        ];
        for jobs in refused {
            assert!(ShellPlan::new(jobs).is_none());
        }
    }
}
