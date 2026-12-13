//! Validated FIFO dependency order over job IDs and needs only.

use std::collections::{BTreeMap, VecDeque};

/// Job indices in ready order, with the prerequisite that released each job last.
pub(super) struct Order {
    pub(super) jobs: Vec<usize>,
    pub(super) parents: Vec<Option<usize>>,
}

/// Rejects duplicate IDs, unknown needs and cycles. Repeated needs count once per edge.
pub(super) fn order(jobs: &[(&str, &[String])]) -> anyhow::Result<Order> {
    let mut indices = BTreeMap::new();
    for (index, (id, _)) in jobs.iter().enumerate() {
        anyhow::ensure!(indices.insert(*id, index).is_none(), "duplicate job '{id}'");
    }
    let mut dependents = vec![Vec::new(); jobs.len()];
    let mut remaining = Vec::with_capacity(jobs.len());
    let mut ready = VecDeque::new();
    for (index, (id, needs)) in jobs.iter().enumerate() {
        remaining.push(needs.len());
        if needs.is_empty() {
            ready.push_back(index);
        }
        for need in needs.iter() {
            let &parent = indices
                .get(need.as_str())
                .ok_or_else(|| anyhow::anyhow!("job '{id}' needs unknown job '{need}'"))?;
            dependents[parent].push(index);
        }
    }
    let mut order = Order {
        jobs: Vec::with_capacity(jobs.len()),
        parents: vec![None; jobs.len()],
    };
    while let Some(index) = ready.pop_front() {
        order.jobs.push(index);
        for &child in &dependents[index] {
            remaining[child] -= 1;
            if remaining[child] == 0 {
                // FIFO drains jobs by depth. The final prerequisite to release
                // a job is always one of its deepest parents.
                order.parents[child] = Some(index);
                ready.push_back(child);
            }
        }
    }
    anyhow::ensure!(order.jobs.len() == jobs.len(), "dependency cycle");
    Ok(order)
}

#[cfg(test)]
mod tests {
    use super::order;

    fn ids(graph: &[(&str, &[&str])]) -> anyhow::Result<Vec<usize>> {
        let owned: Vec<(&str, Vec<String>)> = graph
            .iter()
            .map(|(id, needs)| (*id, needs.iter().map(|n| n.to_string()).collect()))
            .collect();
        let jobs: Vec<(&str, &[String])> =
            owned.iter().map(|(id, n)| (*id, n.as_slice())).collect();
        order(&jobs).map(|order| order.jobs)
    }

    #[test]
    fn orders_by_fifo_release_with_declaration_ties_and_repeated_edges() {
        let graph: &[(&str, &[&str])] = &[
            ("d", &["b", "c", "c"]),
            ("c", &["a"]),
            ("b", &[]),
            ("a", &[]),
        ];
        assert_eq!(ids(graph).unwrap(), [2, 3, 1, 0]);
    }

    #[test]
    fn records_deepest_releasing_parent() {
        let needs = [String::from("a"), String::from("b")];
        let b_needs = [String::from("a")];
        let jobs: [(&str, &[String]); 3] = [("a", &[]), ("b", &b_needs), ("c", &needs)];
        assert_eq!(order(&jobs).unwrap().parents, [None, Some(0), Some(1)]);
    }

    #[test]
    fn rejects_duplicate_unknown_and_cyclic_graphs() {
        let error = |graph: &[(&str, &[&str])]| ids(graph).unwrap_err().to_string();
        assert_eq!(error(&[("a", &[]), ("a", &[])]), "duplicate job 'a'");
        assert_eq!(error(&[("a", &["z"])]), "job 'a' needs unknown job 'z'");
        assert_eq!(
            error(&[("a", &["b"]), ("b", &["a"]), ("c", &[])]),
            "dependency cycle"
        );
    }
}
