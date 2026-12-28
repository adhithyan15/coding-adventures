//! `act`: each refusal with its reason, each next to the request that
//! succeeds when only that one thing is changed.

mod common;

use common::*;
use mosaic_agent::*;
use mosaic_kit::authored_name;
use mosaic_semantics::{ActionKind, Limits, Name, Node, NodeId, RiskClass, Role};

use ActionKind::{Focus, Invoke};

#[test]
fn a_granted_invoke_dispatches_once_as_the_agent() {
    let (host, save) = one_button();
    let (mut ui, _, audit) = surface(host);
    let mut all = grant(full());
    assert_eq!(ui.act(&mut all, save, Invoke), Ok(ActOutcome::Done));
    assert_eq!(ui.host().sent, [(save, "onSave".to_owned(), Some(7))]);
    let record = audit.records.borrow()[0];
    assert_eq!(
        record,
        AuditRecord {
            seq: 1,
            actor: RequestedBy::Agent,
            grant: GrantId(7),
            request: Request::Act {
                target: save,
                action: Invoke
            },
            role: Some(Role::Button),
            risk: Some(RiskClass::Irreversible),
            outcome: Recorded::Outcome(ActOutcome::Done),
            at_millis: Some(1),
            clock_millis: Some(1),
            suppressed: Suppressed::default(),
        }
    );
}

#[test]
fn a_granted_focus_moves_focus_and_dispatches_nothing() {
    let (host, save) = one_button();
    let (mut ui, _, audit) = surface(host);
    assert_eq!(
        ui.act(&mut grant(full()), save, Focus),
        Ok(ActOutcome::Done)
    );
    assert_eq!(ui.host().focused, [save]);
    assert!(ui.host().sent.is_empty());
    assert_eq!(audit.records.borrow()[0].risk, Some(RiskClass::Safe));
}

/// The request succeeds under `control` and is answered `want` under `spec`,
/// with nothing done and one record of the refusal.
fn refused(spec: GrantSpec, action: ActionKind, want: ActOutcome) {
    let (host, save) = one_button();
    let (mut ui, _, audit) = surface(host);
    assert_eq!(ui.act(&mut grant(spec), save, action), Ok(want));
    assert!(ui.host().sent.is_empty() && ui.host().focused.is_empty());
    assert_eq!(audit.outcomes(), [Recorded::Outcome(want)]);
    // The control: the full grant does the very same thing.
    assert_eq!(
        ui.act(&mut grant(full()), save, action),
        Ok(ActOutcome::Done)
    );
}

#[test]
fn an_action_outside_the_grant_is_refused() {
    let mut spec = full();
    spec.actions = vec![Focus];
    refused(spec, Invoke, ActOutcome::OutOfGrant);
    let mut spec = full();
    spec.actions = vec![Invoke];
    refused(spec, Focus, ActOutcome::OutOfGrant);
    let mut spec = full();
    spec.actions = Vec::new();
    refused(spec, Invoke, ActOutcome::OutOfGrant);
}

#[test]
fn an_irreversible_action_needs_a_grant_that_says_so() {
    for ceiling in [RiskClass::Safe, RiskClass::Mutating] {
        let mut spec = full();
        spec.max_risk = ceiling;
        refused(spec, Invoke, ActOutcome::NeedsConfirmation);
    }
}

#[test]
fn a_mutating_action_above_a_safe_ceiling_needs_confirmation() {
    let mut host = Host::new(1, Limits::default());
    let root = host.root();
    let node =
        Node::button(authored_name!("Draft")).with_declared_action(Invoke, RiskClass::Mutating);
    let draft = host.button(root, node, "onDraft");
    let (mut ui, _, _) = surface(host);
    let mut spec = full();
    spec.max_risk = RiskClass::Safe;
    assert_eq!(
        ui.act(&mut grant(spec.clone()), draft, Invoke),
        Ok(ActOutcome::NeedsConfirmation)
    );
    spec.max_risk = RiskClass::Mutating;
    assert_eq!(
        ui.act(&mut grant(spec), draft, Invoke),
        Ok(ActOutcome::Done)
    );
}

#[test]
fn an_action_the_element_does_not_offer_or_the_surface_does_not_perform() {
    let (host, save) = one_button();
    let (mut ui, _, _) = surface(host);
    let mut spec = full();
    spec.actions = ActionKind::ALL.to_vec();
    let mut all = grant(spec);
    for &action in ActionKind::ALL {
        let want = match action {
            Invoke | Focus => ActOutcome::Done,
            // A button offers scroll-into-view, and nothing performs it yet.
            _ => ActOutcome::OutOfGrant,
        };
        assert_eq!(ui.act(&mut all, save, action), Ok(want), "{action:?}");
    }
}

#[test]
fn an_element_with_no_event_cannot_be_invoked() {
    let (mut host, save) = one_button();
    host.events.clear();
    let (mut ui, _, _) = surface(host);
    let mut all = grant(full());
    assert_eq!(ui.act(&mut all, save, Invoke), Ok(ActOutcome::OutOfGrant));
    assert_eq!(ui.act(&mut all, save, Focus), Ok(ActOutcome::Done));
}

#[test]
fn a_disabled_element_is_refused_and_read_at_the_time_of_the_act() {
    let (host, save) = one_button();
    let (mut ui, _, _) = surface(host);
    let mut all = grant(full());
    // The reference is taken while the button is enabled. Disabling gives no
    // new generation, so only a re-check can catch it.
    let held = ui.snapshot(&mut all).unwrap().nodes[1].id;
    assert_eq!(held, save);
    ui.host_mut().set(save, |s| s.disabled = true);
    for action in [Invoke, Focus] {
        assert_eq!(
            ui.act(&mut all, held, action),
            Ok(ActOutcome::RefusedDisabled)
        );
    }
    assert!(ui.host().sent.is_empty() && ui.host().focused.is_empty());
    ui.host_mut().set(save, |s| s.disabled = false);
    assert_eq!(ui.act(&mut all, held, Invoke), Ok(ActOutcome::Done));
}

/// Every way a reference can fail to name an element of the grant's tree has
/// one answer.
#[test]
fn every_bad_reference_reads_the_same() {
    let (mut host, save) = one_button();
    let root = host.root();
    let gone = host.button(root, Node::button(authored_name!("Gone")), "onGone");
    let hidden = host.button(root, Node::button(authored_name!("Hidden")), "onHidden");
    let renamed = host.button(root, Node::button(authored_name!("Old")), "onOld");
    let boxed = host.group(root);
    let inside = host.button(boxed, Node::button(authored_name!("In")), "onIn");
    host.tree.remove(gone).unwrap();
    host.set(boxed, |s| s.hidden = true);
    host.set(hidden, |s| s.hidden = true);
    host.tree.rename(renamed, authored_name!("New")).unwrap();
    let (mut ui, _, audit) = surface(host);
    let mut all = grant(full());
    let (tag, slot, generation) = save.parts();
    let bad = [
        gone,
        hidden,
        inside,
        renamed,
        NodeId::from_parts(tag + 1, slot, generation),
        NodeId::from_parts(tag, u32::MAX, generation),
        NodeId::from_parts(tag, slot, generation + 1),
        NodeId::from_parts(u32::MAX, u32::MAX, u32::MAX),
    ];
    for target in bad {
        // The same answer whatever is asked, granted or not.
        for &action in ActionKind::ALL {
            assert_eq!(
                ui.act(&mut all, target, action),
                Ok(ActOutcome::Stale),
                "{target:?} {action:?}"
            );
        }
    }
    assert!(audit
        .records
        .borrow()
        .iter()
        .all(|r| r.role.is_none() && r.risk.is_none()));
    assert!(ui.host().sent.is_empty() && ui.host().focused.is_empty());
    assert_eq!(ui.act(&mut all, save, Invoke), Ok(ActOutcome::Done));
}

#[test]
fn outside_the_subtree_is_not_in_the_agents_tree() {
    let (mut host, save) = one_button();
    let root = host.root();
    let pane = host.group(root);
    let inside = host.button(pane, Node::button(authored_name!("In")), "onIn");
    let (mut ui, _, _) = surface(host);
    let mut spec = full();
    spec.subtree = Some(pane);
    let mut narrow = grant(spec);
    assert_eq!(ui.act(&mut narrow, save, Invoke), Ok(ActOutcome::Stale));
    assert_eq!(ui.act(&mut narrow, root, Focus), Ok(ActOutcome::Stale));
    assert_eq!(ui.act(&mut narrow, inside, Invoke), Ok(ActOutcome::Done));
    // The subtree's root is removed: nothing is left in it.
    ui.host_mut().tree.remove(pane).unwrap();
    assert_eq!(ui.act(&mut narrow, inside, Invoke), Ok(ActOutcome::Stale));
    assert_eq!(ui.act(&mut narrow, save, Invoke), Ok(ActOutcome::Stale));
}

#[test]
fn another_window_or_an_expired_grant_gets_nothing() {
    let mut spec = full();
    spec.window = 2;
    refused(spec, Invoke, ActOutcome::OutOfGrant);
    let mut spec = full();
    spec.expires_at_millis = 1; // the clock reads 1
    refused(spec, Invoke, ActOutcome::OutOfGrant);
}

#[test]
fn an_expired_grant_is_not_revived_by_the_clock_going_back() {
    let (host, save) = one_button();
    let (mut ui, clock, _) = surface(host);
    let mut spec = full();
    spec.expires_at_millis = 100;
    let mut short = grant(spec);
    clock.now.set(99);
    assert_eq!(ui.act(&mut short, save, Invoke), Ok(ActOutcome::Done));
    clock.now.set(100);
    assert_eq!(ui.act(&mut short, save, Invoke), Ok(ActOutcome::OutOfGrant));
    clock.now.set(0);
    assert_eq!(ui.act(&mut short, save, Invoke), Ok(ActOutcome::OutOfGrant));
}

/// The time goes with the grant: a second surface whose clock is behind does
/// not renew it.
#[test]
fn another_surface_does_not_renew_a_grant() {
    let mut spec = full();
    spec.expires_at_millis = 100;
    let mut short = grant(spec);
    let (host, save) = one_button();
    let (mut first, clock, _) = surface(host);
    clock.now.set(100);
    assert_eq!(
        first.act(&mut short, save, Invoke),
        Ok(ActOutcome::OutOfGrant)
    );
    let (host, save) = one_button();
    let (mut second, _, _) = surface(host);
    assert_eq!(
        second.act(&mut short, save, Invoke),
        Ok(ActOutcome::OutOfGrant)
    );
}

#[test]
fn behind_a_modal_and_a_lost_name_are_blocked() {
    let (mut host, save) = one_button();
    let root = host.root();
    let label = host.add(root, Node::button(authored_name!("Label")));
    let lost = host.button(root, Node::button(Name::labelled_by(label)), "onLost");
    host.tree.remove(label).unwrap();
    let (mut ui, _, _) = surface(host);
    let mut all = grant(full());
    assert_eq!(ui.act(&mut all, lost, Invoke), Ok(ActOutcome::Blocked));
    let dialog = ui.host_mut().add(
        root,
        Node::named(Role::Dialog, authored_name!("Sure?")).modal(),
    );
    let yes = ui
        .host_mut()
        .button(dialog, Node::button(authored_name!("Yes")), "onYes");
    assert_eq!(ui.act(&mut all, save, Invoke), Ok(ActOutcome::Blocked));
    assert_eq!(ui.act(&mut all, save, Focus), Ok(ActOutcome::Blocked));
    assert_eq!(ui.act(&mut all, yes, Invoke), Ok(ActOutcome::Done));
    ui.host_mut().tree.remove(dialog).unwrap();
    assert_eq!(ui.act(&mut all, save, Invoke), Ok(ActOutcome::Done));
}

#[test]
fn a_flood_is_refused_and_the_window_slides() {
    let (host, save) = one_button();
    let (mut ui, clock, audit) = surface(host);
    let mut spec = full();
    spec.budget.acts = 2;
    spec.budget.window_millis = 100;
    let mut slow = grant(spec);
    let mut at = |ui: &mut Surface, millis| {
        clock.now.set(millis);
        ui.act(&mut slow, save, Invoke).unwrap()
    };
    assert_eq!(at(&mut ui, 50), ActOutcome::Done);
    assert_eq!(at(&mut ui, 90), ActOutcome::Done);
    for _ in 0..1000 {
        assert_eq!(at(&mut ui, 90), ActOutcome::BudgetExceeded);
    }
    // No burst across an edge: the first slot frees 100 after it was taken.
    assert_eq!(at(&mut ui, 149), ActOutcome::BudgetExceeded);
    assert_eq!(at(&mut ui, 150), ActOutcome::Done);
    assert_eq!(at(&mut ui, 150), ActOutcome::BudgetExceeded);
    // A clock wound back refills nothing.
    assert_eq!(at(&mut ui, 0), ActOutcome::BudgetExceeded);
    assert_eq!(ui.host().sent.len(), 3);
    // Three admitted and one refusal: the other 1,002 refusals are counted.
    assert_eq!(audit.records.borrow().len(), 4);
}

#[test]
fn refused_requests_cost_budget_too() {
    let (host, save) = one_button();
    let (mut ui, _, _) = surface(host);
    let mut spec = full();
    spec.budget.acts = 3;
    let mut slow = grant(spec);
    for slot in 0..3 {
        let probe = NodeId::from_parts(1, 500 + slot, 0);
        assert_eq!(ui.act(&mut slow, probe, Invoke), Ok(ActOutcome::Stale));
    }
    assert_eq!(
        ui.act(&mut slow, save, Invoke),
        Ok(ActOutcome::BudgetExceeded)
    );
}

#[test]
fn a_bound_port_asks_under_its_grant_only() {
    let (host, save) = one_button();
    let (mut ui, _, _) = surface(host);
    let mut all = grant(full());
    let port: &mut dyn AgentPort = &mut ui.bind(&mut all);
    assert_eq!(port.snapshot().unwrap().nodes.len(), 2);
    assert_eq!(port.act(save, Invoke), Ok(ActOutcome::Done));
}

#[test]
fn a_grant_that_could_not_limit_is_not_issued() {
    let mut spec = full();
    spec.budget.window_millis = 0;
    assert_eq!(Grant::issue(spec).unwrap_err(), GrantError::EmptyWindow);
    for field in 0..2 {
        let mut spec = full();
        if field == 0 {
            spec.budget.acts = MAX_BUDGET + 1;
        } else {
            spec.budget.snapshots = MAX_BUDGET + 1;
        }
        assert_eq!(Grant::issue(spec).unwrap_err(), GrantError::BudgetTooLarge);
    }
    assert!(Grant::issue(full()).is_ok());
    let least = GrantSpec::read_only(GrantId(1), 1, 1, budget());
    assert!(least.actions.is_empty() && least.max_risk == RiskClass::Safe);
    assert!(!least.text.allows(mosaic_semantics::Provenance::User));
    assert!(!least.text.allows(mosaic_semantics::Provenance::Remote));
}

/// Focus decides what a person's next Enter does, so it needs the authority to
/// do that itself (security review M1).
#[test]
fn focus_needs_the_authority_to_activate_the_target() {
    // The grant may focus, and may not invoke.
    let mut spec = full();
    spec.actions = vec![Focus];
    spec.max_risk = RiskClass::Safe;
    refused(spec, Focus, ActOutcome::OutOfGrant);
    // It may name both, below the risk of the press.
    for ceiling in [RiskClass::Safe, RiskClass::Mutating] {
        let mut spec = full();
        spec.max_risk = ceiling;
        refused(spec, Focus, ActOutcome::NeedsConfirmation);
    }
}

/// A declared mutating press is judged at that class.
#[test]
fn focus_is_judged_by_every_activation() {
    let mut host = Host::new(1, Limits::default());
    let root = host.root();
    let node =
        Node::button(authored_name!("Draft")).with_declared_action(Invoke, RiskClass::Mutating);
    let draft = host.button(root, node, "onDraft");
    let (mut ui, _, _) = surface(host);
    let mut spec = full();
    spec.max_risk = RiskClass::Safe;
    assert_eq!(
        ui.act(&mut grant(spec.clone()), draft, Focus),
        Ok(ActOutcome::NeedsConfirmation)
    );
    spec.max_risk = RiskClass::Mutating;
    assert_eq!(
        ui.act(&mut grant(spec.clone()), draft, Focus),
        Ok(ActOutcome::Done)
    );
    spec.actions = vec![Focus];
    assert_eq!(
        ui.act(&mut grant(spec), draft, Focus),
        Ok(ActOutcome::OutOfGrant)
    );
}

/// Review L4: a subtree grant is not told that a modal elsewhere is what
/// stands in the way.
#[test]
fn a_modal_outside_the_subtree_is_not_named() {
    let mut host = Host::new(1, Limits::default());
    let root = host.root();
    let mine = host.group(root);
    let go = host.button(mine, Node::button(authored_name!("Go")), "onGo");
    let (mut ui, _, _) = surface(host);
    let mut spec = full();
    spec.subtree = Some(mine);
    let mut narrow = grant(spec);
    let dialog = |ui: &mut Surface, under| {
        ui.host_mut().add(
            under,
            Node::named(Role::Dialog, authored_name!("Pay?")).modal(),
        )
    };
    let outside = dialog(&mut ui, root);
    for action in [Invoke, Focus] {
        assert_eq!(ui.act(&mut narrow, go, action), Ok(ActOutcome::Stale));
    }
    let view = ui.snapshot(&mut narrow).unwrap();
    assert!(view.nodes.iter().all(|n| n.actions.is_empty()));
    assert!(ui.host().sent.is_empty() && ui.host().focused.is_empty());
    // The whole-window grant sees the dialog, and is told it is in the way.
    assert_eq!(
        ui.act(&mut grant(full()), go, Invoke),
        Ok(ActOutcome::Blocked)
    );
    // A modal inside the subtree is the agent's own business.
    ui.host_mut().tree.remove(outside).unwrap();
    dialog(&mut ui, mine);
    assert_eq!(ui.act(&mut narrow, go, Invoke), Ok(ActOutcome::Blocked));
}

/// Re-review INFO-3: focus needs **every** activation action the element
/// offers, and `act` answers for each in the same words: not named is
/// `OutOfGrant`, above the ceiling is `NeedsConfirmation`.
#[test]
fn every_activation_counts_and_answers_alike() {
    let mut host = Host::new(1, Limits::default());
    let root = host.root();
    let node = Node::button(authored_name!("Mixed"))
        .with_declared_action(Invoke, RiskClass::Safe)
        .with_declared_action(ActionKind::Toggle, RiskClass::Mutating);
    let mixed = host.button(root, node, "onMixed");
    let (mut ui, _, _) = surface(host);
    let spec = |actions: &[ActionKind], max_risk| {
        let mut spec = full();
        spec.actions = actions.to_vec();
        spec.max_risk = max_risk;
        spec
    };
    use ActionKind::Toggle;
    let cases = [
        // Naming only the riskiest leaves what Enter does unnamed.
        (
            vec![Focus, Toggle],
            RiskClass::Mutating,
            ActOutcome::OutOfGrant,
        ),
        (
            vec![Focus, Invoke],
            RiskClass::Mutating,
            ActOutcome::OutOfGrant,
        ),
        (
            vec![Focus, Invoke, Toggle],
            RiskClass::Safe,
            ActOutcome::NeedsConfirmation,
        ),
        (
            vec![Focus, Invoke, Toggle],
            RiskClass::Mutating,
            ActOutcome::Done,
        ),
    ];
    for (actions, ceiling, want) in cases {
        let mut held = grant(spec(&actions, ceiling));
        let offered: Vec<ActionKind> = ui
            .snapshot(&mut held)
            .unwrap()
            .nodes
            .iter()
            .find(|n| n.id == mixed)
            .unwrap()
            .actions
            .iter()
            .map(|a| a.0)
            .collect();
        // Offered exactly when the grant can focus it.
        assert_eq!(
            offered.contains(&Focus),
            want == ActOutcome::Done,
            "{actions:?}"
        );
        assert_eq!(ui.act(&mut held, mixed, Focus), Ok(want), "{actions:?}");
    }
    // `act` itself: a mutating action above the ceiling.
    let node =
        Node::button(authored_name!("Draft")).with_declared_action(Invoke, RiskClass::Mutating);
    let draft = ui.host_mut().button(root, node, "onDraft");
    let mut safe = grant(spec(&[Focus, Invoke], RiskClass::Safe));
    for action in [Invoke, Focus] {
        assert_eq!(
            ui.act(&mut safe, draft, action),
            Ok(ActOutcome::NeedsConfirmation),
            "{action:?}"
        );
    }
}
