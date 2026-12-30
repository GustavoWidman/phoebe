//! which node answers a command: any of them holds the whole fleet, so the
//! one closest at hand that has the stores the command reads

use futures_util::{StreamExt, stream};

use crate::web::{
    live::registry::Registry,
    query::Refusal,
    ready::{Store, Stores},
    wire::Hostname,
};

/// the node `asked` for, or else this machine, if it is one, and then the
/// registry's in order. all are asked at once whether `stores` answer, and the
/// first in that order whose do is the one
pub async fn choose(
    registry: &Registry,
    asked: Option<&str>,
    stores: &[Store],
) -> Result<Hostname, Refusal> {
    let mut nodes = registry.nodes.clone();
    match asked {
        Some(asked) => nodes.retain(|node| node.0 == asked),
        // false sorts first, and the others keep their order
        None => nodes.sort_by_key(|node| *node != registry.machine),
    }
    if let (Some(asked), true) = (asked, nodes.is_empty()) {
        return Err(Refusal::Missing(format!(
            "{asked} is not a node; the nodes are {}",
            listed(&registry.nodes)
        )));
    }
    let asking = nodes.into_iter().map(|node| async move {
        let troubles = Stores::of(registry, &node, stores).troubles().await;
        (node, troubles)
    });
    let at_once = registry.nodes.len().max(1);
    let mut answers = stream::iter(asking).buffered(at_once);
    let mut lacking = Vec::new();
    while let Some((node, troubles)) = answers.next().await {
        if troubles.is_empty() {
            return Ok(node);
        }
        lacking.push(format!("{node}'s {}", troubles.join(" and ")));
    }
    let lacking = lacking.join("; ");
    Err(Refusal::Unavailable(match asked {
        Some(_) => lacking,
        None => format!("no node can answer: {lacking}"),
    }))
}

fn listed(names: &[Hostname]) -> String {
    let names: Vec<&str> = names.iter().map(|name| name.0.as_str()).collect();
    names.join(", ")
}
