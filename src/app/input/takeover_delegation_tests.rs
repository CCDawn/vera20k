//! VERA commander mode's takeover auto-delegation driver (the input
//! selection commit edge). `reconcile_selection_order_after_sim` and
//! `toggle_takeover_mode` own the edge itself and take the whole `AppState`
//! (whose `platform.window` owner a headless test cannot build), so these
//! tests drive the two production halves the edge composes — the ledger's
//! pending→committed commit through `reconcile_selection_order_for_sim` and
//! the `DelegateAssets` decision through `takeover_delegate_payload` — and
//! pin the transition facts the delegation gate reads: a frame with no
//! `ObjectSelected` lifecycle outputs (a box/click/type select) commits and
//! delegates; a queued-but-unconsumed snapshot and a logic-select-only frame
//! open no commit edge.

use super::{
    production_admission_payload, reconcile_selection_order_for_sim, revoke_all_payload,
    takeover_delegate_payload,
};
use crate::app::input::commands::schedule_command_in_sim;
use crate::app::input::state::MatchInputState;
use crate::map::entities::EntityCategory;
use crate::rules::{ini_parser::IniFile, ruleset::RuleSet};
use crate::sim::command::Command;
use crate::sim::combat::Health;
use crate::sim::delegation::DelegationIntent;
use crate::sim::game_entity::GameEntity;
use crate::sim::house_state::HouseState;
use crate::sim::intern::InternedId;
use crate::sim::world::Simulation;

/// The local human player's two vehicles over the minimal rules they need.
/// This is the world a live box select commits into: input selections apply
/// as `Command::Select` snapshots that raise no `ObjectSelected`.
fn fixture() -> (Simulation, RuleSet, InternedId) {
    let rules = RuleSet::from_ini(&IniFile::from_str(
        "[VehicleTypes]\n1=UNIT\n2=HARV\n[UNIT]\nStrength=100\n[HARV]\nStrength=100\nHarvester=yes\n",
    ))
    .unwrap();
    let mut sim = Simulation::new();
    let owner = sim.intern("local");
    sim.session_mut_for_test()
        .set_current_house_for_test(Some(owner));
    sim.session_mut_for_test()
        .set_game_mode(crate::sim::scenario_session::ScenarioGameMode::from_legacy_nonzero(true));
    sim.houses_mut_for_test()
        .register(HouseState::new(owner, 0, None, true, 0, 10));
    let type_ref = sim.intern("UNIT");
    for id in 1..=3 {
        let mut entity = GameEntity::new_at_frame_zero_for_test(
            id, 0, 0, 0, 0, owner, Health::new(100), type_ref, EntityCategory::Unit, 0, 5, false,
        );
        entity.lifecycle.set_object_alive_for_test(true);
        entity.lifecycle.set_in_limbo_for_test(false);
        sim.entities_mut_for_test().insert(entity);
    }
    (sim, rules, owner)
}

/// The live-play bug: a box/click select commits through the input ledger on
/// a frame with no `ObjectSelected` lifecycle outputs, and exactly that
/// commit — not a logic Select — yields the takeover delegation payload.
/// While the snapshot is still queued nothing commits, so nothing delegates.
#[test]
fn input_select_commit_without_logic_selects_reaches_the_delegation_payload() {
    let (mut sim, rules, owner) = fixture();
    let mut input = MatchInputState::new(Default::default());
    // What apply_selection_mutation leaves behind: the new order, still
    // pending, with the Select snapshot queued into the simulation.
    input.selection_order = vec![1, 2];
    input.selection_order_pending = true;
    assert!(schedule_command_in_sim(
        &mut sim,
        "local",
        Command::Select {
            entity_ids: vec![1, 2],
            additive: false,
        },
    )
    .is_some());

    // The queued frame: the snapshot has not consumed, so no commit edge.
    reconcile_selection_order_for_sim(&mut input, &sim, Some(&rules), &[]);
    assert!(input.selection_order_pending);
    assert!(input.selection_committed.is_none());

    // The frame that consumes the snapshot carries no ObjectSelected output:
    // the frame boundary extracts the frame-ingress command, the world
    // applies it, the selected bits commit and the delegation payload
    // follows.
    assert_eq!(sim.take_due_commands().len(), 1);
    assert!(sim.apply_command(
        "local",
        &Command::Select {
            entity_ids: vec![1, 2],
            additive: false,
        },
        Some(&rules),
    ));
    reconcile_selection_order_for_sim(&mut input, &sim, Some(&rules), &[]);
    assert!(!input.selection_order_pending);
    assert_eq!(input.selection_order, [1, 2]);
    let committed = input
        .selection_committed
        .as_ref()
        .expect("the input select committed")
        .order
        .clone();
    assert_eq!(committed, [1, 2]);
    assert_eq!(
        takeover_delegate_payload(&sim, &rules, owner, &committed, true),
        Some(Command::DelegateAssets {
            entity_ids: vec![1, 2],
            intent: DelegationIntent::AutoReact,
        })
    );
    assert_eq!(
        takeover_delegate_payload(&sim, &rules, owner, &committed, false),
        None,
        "the toggle off delegates nothing"
    );
}

/// Select-first, toggle-second: the committed ledger survives the frames
/// between the selection and the arming press, and the arming read
/// (`selection_committed.order`) is a delegable payload the moment the
/// toggle arms.
#[test]
fn standing_committed_selection_stays_delegable_until_the_toggle_arms() {
    let (mut sim, rules, owner) = fixture();
    let mut input = MatchInputState::new(Default::default());
    input.selection_order = vec![1, 2];
    input.selection_order_pending = true;
    assert!(sim.apply_command(
        "local",
        &Command::Select {
            entity_ids: vec![1, 2],
            additive: false,
        },
        Some(&rules),
    ));
    reconcile_selection_order_for_sim(&mut input, &sim, Some(&rules), &[]);
    assert!(!input.selection_order_pending);

    // Frames pass with nothing new; the standing committed selection the
    // arming reads does not move.
    reconcile_selection_order_for_sim(&mut input, &sim, Some(&rules), &[]);
    let standing = input
        .selection_committed
        .as_ref()
        .expect("still committed")
        .order
        .clone();
    assert_eq!(standing, [1, 2]);
    assert_eq!(
        takeover_delegate_payload(&sim, &rules, owner, &standing, true),
        Some(Command::DelegateAssets {
            entity_ids: vec![1, 2],
            intent: DelegationIntent::AutoReact,
        })
    );
}

/// The old driver delegated any frame with logic Selects. A logic Select
/// lands in a ledger that is not pending (crew, parasite, planning
/// reselects), so no pending→committed transition happens and the commit
/// edge the delegation gate reads never opens on such a frame.
#[test]
fn logic_select_frames_open_no_commit_edge() {
    let (mut sim, rules, _owner) = fixture();
    let mut input = MatchInputState::new(Default::default());
    assert!(!input.selection_order_pending);

    // The game selected the object itself: the tick's ObjectSelected already
    // ran (the bit is committed) and the frame reports the logic Select.
    sim.entity_mut_for_test(1)
        .unwrap()
        .selection
        .set_selected_for_test(true);
    reconcile_selection_order_for_sim(&mut input, &sim, Some(&rules), &[1]);
    // Native reconcile admits the logic Select into the committed ledger,
    // yet the ledger was never pending: no commit edge, no delegation.
    assert!(!input.selection_order_pending);
    assert_eq!(input.selection_order, [1]);
    assert!(input.selection_committed.is_some());
}

/// The P0 production-admission decision: a completed factory product with
/// the takeover toggle on delegates — a plain new group while none lives,
/// the union re-delegate into the house's newest live group once one does
/// — and the toggle off admits nothing.
#[test]
fn p0_admission_delegates_completed_units_and_merges_into_the_newest_group() {
    let (sim, rules, owner) = fixture();

    // The toggle off: a completed batch delegates nothing.
    assert_eq!(
        production_admission_payload(&sim, &rules, owner, &[3], false),
        None
    );

    // The toggle on, no live group: the completed unit is a plain new group.
    assert_eq!(
        production_admission_payload(&sim, &rules, owner, &[3], true),
        Some(Command::DelegateAssets {
            entity_ids: vec![3],
            intent: DelegationIntent::AutoReact,
        })
    );

    // A live group turns the batch into a union re-delegate: the registry
    // moves the overlap ids out of the older group, so one fresh group
    // carries the members and the batch together.
    assert!(sim.apply_command(
        "local",
        &Command::DelegateAssets {
            entity_ids: vec![1, 2],
            intent: DelegationIntent::AutoReact,
        },
        Some(&rules),
    ));
    assert_eq!(
        production_admission_payload(&sim, &rules, owner, &[3], true),
        Some(Command::DelegateAssets {
            entity_ids: vec![1, 2, 3],
            intent: DelegationIntent::AutoReact,
        })
    );
}

/// The economy exclusion the Super AI's own combat rule reads: a completed
/// `Harvester=yes` type never enters the lieutenant's hands, whatever the
/// toggle reads.
#[test]
fn p0_admission_never_delegates_a_harvester() {
    let (mut sim, rules, owner) = fixture();
    let harv_type = sim.intern("HARV");
    let mut entity = GameEntity::new_at_frame_zero_for_test(
        4, 0, 0, 0, 0, owner, Health::new(100), harv_type, EntityCategory::Unit, 0, 5, false,
    );
    entity.lifecycle.set_object_alive_for_test(true);
    entity.lifecycle.set_in_limbo_for_test(false);
    sim.entities_mut_for_test().insert(entity);
    assert_eq!(
        production_admission_payload(&sim, &rules, owner, &[4], true),
        None,
        "the harvester type stays at the economy"
    );
}

/// Revoke-all: the payload is the union of every live group of the local
/// house in registry order, and `None` while no group lives.
#[test]
fn revoke_all_payload_is_the_union_of_the_live_groups() {
    let (mut sim, rules, owner) = fixture();
    assert_eq!(revoke_all_payload(&sim, owner), None);
    for ids in [&[1u64, 2][..], &[3u64][..]] {
        assert!(sim.apply_command(
            "local",
            &Command::DelegateAssets {
                entity_ids: ids.to_vec(),
                intent: DelegationIntent::AutoReact,
            },
            Some(&rules),
        ));
    }
    assert_eq!(
        revoke_all_payload(&sim, owner),
        Some(Command::RevokeAssets {
            entity_ids: vec![1, 2, 3],
        })
    );
}
