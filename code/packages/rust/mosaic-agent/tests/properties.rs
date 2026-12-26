//! Hostile sequences: random and forged references, old references, acts
//! between removals, renames and state changes, budgets running out, and
//! collaborators failing. After every request an independent model of the
//! rules is compared with what the surface did.

mod common;

use coding_adventures_test_bootstrap::fuzz::{fuzz_target, FuzzOptions, FuzzOutcome};
use coding_adventures_test_bootstrap::pbt::{check_property, gen_bytes_slice, PbtOptions};
use coding_adventures_test_bootstrap::Verdict;
use common::*;
use mosaic_agent::*;
use mosaic_kit::authored_name;
use mosaic_semantics::{
    ActionKind, Limits, Name, Node, NodeId, RiskClass, Role, TextClasses, ViewText,
};

const ACTS: usize = 6;
const WINDOW: u64 = 40;

/// The rules, written again from the specification's words and not from the
/// surface's code.
fn model(host: &Host, spec: &GrantSpec, target: NodeId, action: ActionKind) -> ActOutcome {
    let tree = &host.tree;
    if tree.root().is_none() {
        return ActOutcome::OutOfGrant;
    }
    let Ok(node) = tree.get(target) else {
        return ActOutcome::Stale;
    };
    let mut around = vec![target];
    while let Some(up) = tree.parent(*around.last().unwrap()).unwrap() {
        around.push(up);
    }
    let any = |f: &dyn Fn(&mosaic_semantics::States) -> bool| {
        around.iter().any(|&id| f(&tree.get(id).unwrap().states()))
    };
    if any(&|s| s.hidden) || spec.subtree.is_some_and(|root| !around.contains(&root)) {
        return ActOutcome::Stale;
    }
    let performed = matches!(action, ActionKind::Invoke | ActionKind::Focus);
    let Some(risk) = node.risk(action) else {
        return ActOutcome::OutOfGrant;
    };
    if !performed || !spec.actions.contains(&action) {
        return ActOutcome::OutOfGrant;
    }
    if risk > spec.max_risk {
        return ActOutcome::NeedsConfirmation;
    }
    if action == ActionKind::Focus {
        let presses: Vec<_> = ActionKind::ALL
            .iter()
            .filter(|&&a| !matches!(a, ActionKind::Focus | ActionKind::ScrollIntoView))
            .filter_map(|&a| node.risk(a).map(|r| (a, r)))
            .collect();
        if presses.iter().any(|p| !spec.actions.contains(&p.0)) {
            return ActOutcome::OutOfGrant;
        }
        if presses.iter().any(|p| p.1 > spec.max_risk) {
            return ActOutcome::NeedsConfirmation;
        }
    }
    if any(&|s| s.disabled) {
        return ActOutcome::RefusedDisabled;
    }
    let lost = node.name().is_some() && !matches!(tree.resolve_name(target), Ok(Some(_)));
    let modal = tree.preorder().into_iter().rev().find(|&id| {
        let mut at = Some(id);
        while let Some(up) = at {
            if tree.get(up).unwrap().states().hidden {
                return false;
            }
            at = tree.parent(up).unwrap();
        }
        tree.get(id).unwrap().is_modal()
    });
    if lost {
        return ActOutcome::Blocked;
    }
    if let Some(modal) = modal.filter(|m| !around.contains(m)) {
        let mut at = Some(modal);
        let mut mine = spec.subtree.is_none();
        while let Some(up) = at {
            mine |= spec.subtree == Some(up);
            at = tree.parent(up).unwrap();
        }
        return if mine {
            ActOutcome::Blocked
        } else {
            ActOutcome::Stale
        };
    }
    if action == ActionKind::Invoke && !host.events.contains_key(&target) {
        return ActOutcome::OutOfGrant;
    }
    ActOutcome::Done
}

struct Bytes<'a>(&'a [u8]);

impl Bytes<'_> {
    fn next(&mut self) -> Option<u8> {
        let (&first, rest) = self.0.split_first()?;
        self.0 = rest;
        Some(first)
    }
    fn pick<T: Copy>(&mut self, from: &[T]) -> Option<T> {
        let at = usize::from(self.next().unwrap_or(0));
        from.get(at % from.len().max(1)).copied()
    }
}

/// Run a byte program. `false` when an invariant breaks.
fn holds(program: &[u8]) -> bool {
    let mut bytes = Bytes(program);
    let flavour = bytes.next().unwrap_or(0);
    let mut host = Host::new(1, Limits::default());
    let root = host.root();
    let pane = host.group(root);
    let mut held = vec![root, pane];
    held.push(host.button(root, Node::button(authored_name!("Save")), "a"));
    held.push(host.button(pane, Node::button(authored_name!("Send")), "b"));
    let mild = Node::button(authored_name!("Mild"))
        .with_declared_action(ActionKind::Invoke, RiskClass::Mutating);
    held.push(host.button(pane, mild, "c"));
    let both = Node::button(authored_name!("Both"))
        .with_declared_action(ActionKind::Invoke, RiskClass::Safe)
        .with_declared_action(ActionKind::Toggle, RiskClass::Mutating);
    held.push(host.button(pane, both, "d"));

    let mut spec = full();
    spec.budget.acts = ACTS as u32;
    spec.budget.window_millis = WINDOW;
    spec.text = TextClasses::default();
    if flavour & 1 != 0 {
        spec.subtree = Some(pane);
    }
    if flavour & 2 != 0 {
        spec.max_risk = [RiskClass::Safe, RiskClass::Mutating][usize::from(flavour >> 7)];
    }
    if flavour & 4 != 0 {
        spec.actions = vec![ActionKind::Invoke];
    }
    if flavour & 8 != 0 {
        spec.actions = vec![ActionKind::Focus, ActionKind::Toggle];
    }
    let mut allowed = grant(spec.clone());
    let (mut ui, clock, audit) = surface(host);
    let mut admitted: Vec<u64> = Vec::new();
    let mut latest = 0u64;
    // When a refusal of each kind was last written, and whether this clock
    // outage was.
    let (mut act_told, mut snapshot_told): (Option<u64>, Option<u64>) = (None, None);
    let mut clock_told: Option<u64> = None;
    let told = |at: Option<u64>, now: u64| at.is_some_and(|at| now - at < WINDOW);
    // Requests made, and requests the log accounts for.
    let mut asked = 0u64;
    let mut unwritable = 0u64;

    while let Some(step) = bytes.next() {
        let tree = &ui.host().tree;
        let live = tree.preorder();
        match step % 16 {
            // Ask: a held reference, a live one, or a forged one.
            0..=7 => {
                let target = match step / 16 % 3 {
                    0 => bytes.pick(&held),
                    1 => bytes.pick(&live),
                    _ => Some(NodeId::from_parts(
                        u32::from(bytes.next().unwrap_or(0) % 3),
                        u32::from(bytes.next().unwrap_or(0) % 12),
                        u32::from(bytes.next().unwrap_or(0) % 4),
                    )),
                }
                .unwrap_or(root);
                let action = bytes
                    .pick(&[
                        ActionKind::Invoke,
                        ActionKind::Invoke,
                        ActionKind::Focus,
                        ActionKind::Toggle,
                        ActionKind::ScrollIntoView,
                    ])
                    .unwrap_or(ActionKind::Invoke);
                let broken = step % 8 == 7;
                let unwritten = step % 8 == 6;
                clock.broken.set(broken);
                audit.fail_write.set(unwritten);
                let before = (ui.host().sent.len(), ui.host().focused.len());
                let records = audit.records.borrow().len();
                let want = model(ui.host(), &spec, target, action);
                let answer = ui.act(&mut allowed, target, action);
                clock.broken.set(false);
                audit.fail_write.set(false);
                let after = (ui.host().sent.len(), ui.host().focused.len());
                asked += 1;
                // Whether this request should write a record.
                let mut writes = !unwritten;
                let want = if broken {
                    // Judged by the latest time seen, as the clock cannot say.
                    let folded = told(clock_told, latest);
                    writes &= !folded;
                    unwritable += u64::from(!folded && unwritten);
                    if writes {
                        clock_told = Some(latest);
                    }
                    Err(ActFault::Clock)
                } else {
                    latest = latest.max(clock.now.get());
                    admitted.retain(|&at| latest - at < WINDOW);
                    let room = admitted.len() < ACTS;
                    if room {
                        admitted.push(latest);
                    }
                    let outcome = if room {
                        want
                    } else {
                        ActOutcome::BudgetExceeded
                    };
                    let folded = !room && told(act_told, latest);
                    writes &= !folded;
                    unwritable += u64::from(!folded && unwritten);
                    if !room && writes {
                        act_told = Some(latest);
                    }
                    if folded {
                        Ok(outcome)
                    } else if unwritten {
                        Err(ActFault::Unrecorded)
                    } else {
                        Ok(outcome)
                    }
                };
                if answer != want {
                    return false;
                }
                let done = answer == Ok(ActOutcome::Done);
                let expected = match action {
                    ActionKind::Invoke if done => (before.0 + 1, before.1),
                    ActionKind::Focus if done => (before.0, before.1 + 1),
                    _ => before,
                };
                if after != expected {
                    return false;
                }
                if done && action == ActionKind::Invoke {
                    let (id, _, who) = ui.host().sent.last().unwrap();
                    if (*id, *who) != (target, Some(7)) {
                        return false;
                    }
                }
                let written = audit.records.borrow().len() - records;
                if written != usize::from(writes) {
                    return false;
                }
            }
            // The app changes under the agent.
            8 => {
                let target = bytes.pick(&live).unwrap_or(root);
                if target != root {
                    ui.host_mut().tree.remove(target).unwrap();
                    ui.host_mut().events.retain(|&id, _| id != target);
                }
            }
            9 => {
                let target = bytes.pick(&live).unwrap_or(root);
                let renamed = ui.host_mut().tree.rename(target, authored_name!("Other"));
                if let Ok(renamed) = renamed {
                    let event = ui.host_mut().events.remove(&target);
                    if let Some(event) = event {
                        ui.host_mut().events.insert(renamed.id, event);
                    }
                    held.push(renamed.id);
                }
            }
            10 => {
                let target = bytes.pick(&live).unwrap_or(root);
                let what = bytes.next().unwrap_or(0);
                ui.host_mut().set(target, |s| match what % 4 {
                    0 => s.disabled = true,
                    1 => s.disabled = false,
                    2 => s.hidden = true,
                    _ => s.hidden = false,
                });
            }
            11 => {
                let parent = bytes.pick(&live).unwrap_or(root);
                let host = ui.host_mut();
                if host.tree.len() < 24 {
                    let node = match step / 16 % 3 {
                        0 => Node::button(authored_name!("New")),
                        1 => Node::named(Role::Dialog, authored_name!("Box")).modal(),
                        _ => Node::button(Name::labelled_by(bytes.pick(&live).unwrap_or(root))),
                    };
                    if let Ok(id) = host.tree.insert(Some(parent), node) {
                        host.events
                            .insert(id, mosaic_kit::EventName::new("n").unwrap());
                        held.push(id);
                    }
                }
            }
            12 => clock
                .now
                .set(clock.now.get() + u64::from(bytes.next().unwrap_or(0))),
            13 => clock
                .now
                .set(clock.now.get().saturating_sub(u64::from(step))),
            _ => {
                let records = audit.records.borrow().len();
                let view = ui.snapshot(&mut allowed);
                latest = latest.max(clock.now.get());
                asked += 1;
                let refused = view == Err(SnapshotRefusal::BudgetExceeded);
                let folded = refused && told(snapshot_told, latest);
                if refused && !folded {
                    snapshot_told = Some(latest);
                }
                if audit.records.borrow().len() != records + usize::from(!folded) {
                    return false;
                }
                if let Ok(view) = view {
                    let ids: Vec<NodeId> = view.nodes.iter().map(|n| n.id).collect();
                    let honest = view.nodes.iter().all(|n| {
                        let linked = n.parent.iter().chain(&n.children).chain(&n.owner);
                        let tree = &ui.host().tree;
                        let text_ok = match &n.name {
                            Some(ViewText::Shown { provenance, .. }) => {
                                *provenance == mosaic_semantics::Provenance::Authored
                            }
                            _ => true,
                        };
                        linked.into_iter().all(|id| ids.contains(id))
                            && text_ok
                            && !tree.get(n.id).unwrap().states().hidden
                            // Whatever is offered can be asked for.
                            && n.actions.iter().all(|&(action, _)| {
                                matches!(
                                    model(ui.host(), &spec, n.id, action),
                                    ActOutcome::Done | ActOutcome::NeedsConfirmation
                                ) || (action == ActionKind::Invoke
                                    && !ui.host().events.contains_key(&n.id))
                            })
                    });
                    if !honest {
                        return false;
                    }
                }
            }
        }
    }
    // Every request is in the log, counted in it, or still counted in the
    // grant, except those whose own write failed.
    let logged: u64 = audit
        .records
        .borrow()
        .iter()
        .map(|r| 1 + u64::from(r.suppressed))
        .sum();
    logged + u64::from(allowed.suppressed()) + unwritable == asked
}

#[test]
fn any_requests_between_any_changes_keep_the_rules() {
    let options = PbtOptions {
        num_tests: 3000,
        is_ci: true,
        ..PbtOptions::default()
    };
    let verdict = check_property(
        0xa9e7_0001,
        &options,
        |rng| Ok(gen_bytes_slice(rng, 0, 400)),
        |program| holds(program),
        |value, _| (value, 0),
    );
    assert_eq!(verdict, Verdict::Pass);
}

#[test]
fn fuzz_the_surface_is_total() {
    const ITERATIONS: usize = 20_000;
    let corpus = vec![
        vec![0, 0, 2, 0, 0, 2, 1],
        vec![1, 11, 0, 3, 16, 1, 0, 8, 2, 0, 3, 0],
        vec![6, 10, 2, 0, 14, 0, 2, 0, 9, 2, 0, 2, 0],
    ];
    let options = FuzzOptions {
        max_iterations: ITERATIONS,
        seed: 0xa9e7_1001,
        max_input_len: 512,
        ..FuzzOptions::default()
    };
    let report = fuzz_target(&corpus, &options, |input, coverage| {
        coverage.record_edge(input.len());
        coverage.record_edge(1000 + usize::from(input.first().copied().unwrap_or(0)));
        for pair in input.windows(2).take(64) {
            coverage.record_edge(2000 + usize::from(pair[0] % 16) * 16 + usize::from(pair[1] % 16));
        }
        match std::panic::catch_unwind(|| holds(input)) {
            Ok(true) => FuzzOutcome::Pass,
            Ok(false) => FuzzOutcome::Crash {
                kind: "property".into(),
                frames: vec![],
            },
            Err(_) => FuzzOutcome::Crash {
                kind: "panic".into(),
                frames: vec![],
            },
        }
    });
    assert_eq!(report.iterations, ITERATIONS);
    assert!(report.is_clean(), "{} crashes", report.crashes.len());
}
