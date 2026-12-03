//! VERA commander mode's delegation decisions. Selecting never delegates:
//! the selection ledger commits neutrally — a box/click/type select
//! commits in any toggle state and moves no delegation state (the old
//! commit-edge delegation and the arming grab are gone from
//! `reconcile_selection_order_after_sim` and `toggle_takeover_mode`), and
//! handing a group over is the one explicit `DelegateAssets` decision
//! through `takeover_delegate_payload`, which reads no toggle state (the
//! toggle governs P0 production admission alone). Those owners take the
//! whole `AppState` (whose `platform.window` owner a headless test cannot
//! build), so these tests drive the production halves — the ledger's
//! pending→committed commit through `reconcile_selection_order_for_sim`,
//! the explicit handover decision through `takeover_delegate_payload` —
//! and pin: a selection commit delegates nothing, the explicit decision
//! fires on the committed selection whatever the toggle reads, a standing
//! selection is never auto-delegated, and logic-select frames stay plain
//! ledger commits.

use super::{
    production_admission_payload, reclaim_split_base_payload, reconcile_selection_order_for_sim,
    revoke_all_payload, split_base_payload, takeover_delegate_payload,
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

/// The killed bug class: a box/click select commits through the input
/// ledger on a frame with no `ObjectSelected` lifecycle outputs, and that
/// commit used to be the takeover delegation edge — touching a unit stole
/// it from the player ("碰谁抢谁"). The commit is neutral now: the ledger
/// still ends pending→committed exactly as before, and no delegation state
/// moves — the selection stays the player's own, whatever the toggle reads.
#[test]
fn input_select_commit_delegates_nothing() {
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

    // The queued frame: the snapshot has not consumed, so nothing commits.
    reconcile_selection_order_for_sim(&mut input, &sim, Some(&rules), &[]);
    assert!(input.selection_order_pending);
    assert!(input.selection_committed.is_none());

    // The frame that consumes the snapshot carries no ObjectSelected output:
    // the frame boundary extracts the frame-ingress command, the world
    // applies it, the selected bits commit — and nothing delegates.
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
    // The commit left the delegation registry alone: nothing the player
    // selected sits in the lieutenant's hands.
    assert!(!sim.delegation().is_delegated(owner, 1));
    assert!(!sim.delegation().is_delegated(owner, 2));
    assert!(sim.delegation().groups_of(owner).next().is_none());
}

/// The explicit handover: the `DelegateSelection` command reads the
/// committed selection the player holds and asks the payload owner for the
/// one `DelegateAssets` decision. The takeover toggle is not an input of
/// it — handing a group over is valid with the toggle armed or not; the
/// toggle governs production admission alone, which stays silent with it
/// off.
#[test]
fn explicit_delegate_selection_answers_for_the_committed_selection() {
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

    // Frames pass with nothing new; the committed selection the explicit
    // command reads does not move, and the payload decision is the same
    // whatever the toggle state the player left behind.
    reconcile_selection_order_for_sim(&mut input, &sim, Some(&rules), &[]);
    let committed = input
        .selection_committed
        .as_ref()
        .expect("still committed")
        .order
        .clone();
    assert_eq!(committed, [1, 2]);
    assert_eq!(
        takeover_delegate_payload(&sim, &rules, owner, &committed),
        Some(Command::DelegateAssets {
            entity_ids: vec![1, 2],
            intent: DelegationIntent::AutoReact,
        })
    );
    // The toggle still governs production admission alone: off, a factory
    // completion delegates nothing while the manual handover above stays
    // valid.
    assert_eq!(
        production_admission_payload(&sim, &rules, owner, &[3], false),
        None
    );
}

/// A standing committed selection is never auto-delegated — not at toggle
/// arming (arming grabs nothing), not on later frames: it persists as the
/// player's own inspect-and-manage state, and only the explicit
/// `DelegateSelection` decision (pinned above) can hand it over.
#[test]
fn standing_committed_selection_is_never_auto_delegated() {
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

    // Frames pass with nothing new: the standing committed selection the
    // player holds neither moves nor delegates itself.
    reconcile_selection_order_for_sim(&mut input, &sim, Some(&rules), &[]);
    let standing = input
        .selection_committed
        .as_ref()
        .expect("still committed")
        .order
        .clone();
    assert_eq!(standing, [1, 2]);
    assert!(sim.delegation().groups_of(owner).next().is_none());
}

/// A logic Select (crew, parasite, planning reselects) lands in a ledger
/// that is not pending. The reconcile still admits it into the committed
/// ledger, and like every selection frame it opens no delegation edge —
/// nothing here reaches the lieutenant.
#[test]
fn logic_select_frames_commit_the_ledger_and_delegate_nothing() {
    let (mut sim, rules, owner) = fixture();
    let mut input = MatchInputState::new(Default::default());
    assert!(!input.selection_order_pending);

    // The game selected the object itself: the tick's ObjectSelected already
    // ran (the bit is committed) and the frame reports the logic Select.
    sim.entity_mut_for_test(1)
        .unwrap()
        .selection
        .set_selected_for_test(true);
    reconcile_selection_order_for_sim(&mut input, &sim, Some(&rules), &[1]);
    // Native reconcile admits the logic Select into the committed ledger;
    // no frame state here hands anything over.
    assert!(!input.selection_order_pending);
    assert_eq!(input.selection_order, [1]);
    assert!(input.selection_committed.is_some());
    assert!(!sim.delegation().is_delegated(owner, 1));
}

/// The P0 production-admission decision: a completed factory product with
/// the takeover toggle on delegates — a plain new group while none lives,
/// the union re-delegate into the house's newest live group once one does
/// — and the toggle off admits nothing.
#[test]
fn p0_admission_delegates_completed_units_and_merges_into_the_newest_group() {
    let (mut sim, rules, owner) = fixture();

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

/// Base-split payload admission: every entity category owned by the local
/// house qualifies — including unarmed structures that `takeover_delegate_payload`
/// excludes — while foreign or missing ids are dropped, duplicates collapse in
/// first-seen order, and an empty or foreign-only selection returns `None`.
#[test]
fn split_base_payload_includes_unarmed_structures_filters_foreign_and_dedups() {
    let (mut sim, _rules, owner) = fixture();
    let power_type = sim.intern("POWER");
    let mut structure = GameEntity::new_at_frame_zero_for_test(
        10,
        0,
        0,
        0,
        0,
        owner,
        Health::new(500),
        power_type,
        EntityCategory::Structure,
        0,
        5,
        false,
    );
    structure.lifecycle.set_object_alive_for_test(true);
    structure.lifecycle.set_in_limbo_for_test(false);
    sim.entities_mut_for_test().insert(structure);

    let enemy = sim.intern("enemy");
    let unit_type = sim.intern("UNIT");
    let mut foreign = GameEntity::new_at_frame_zero_for_test(
        20,
        0,
        0,
        0,
        0,
        enemy,
        Health::new(100),
        unit_type,
        EntityCategory::Unit,
        0,
        5,
        false,
    );
    foreign.lifecycle.set_object_alive_for_test(true);
    foreign.lifecycle.set_in_limbo_for_test(false);
    sim.entities_mut_for_test().insert(foreign);

    assert_eq!(
        split_base_payload(&sim, owner, &[10, 1, 10, 20, 999, 1, 2]),
        Some(Command::SplitBaseToAi {
            entity_ids: vec![10, 1, 2],
        })
    );
    assert_eq!(split_base_payload(&sim, owner, &[]), None);
    assert_eq!(split_base_payload(&sim, owner, &[20, 999]), None);
}

/// Reclaim-base payload tracks both `{donor}-AI1` registration and asset
/// ownership: `None` before any split, `Some(ReclaimBaseFromAi { ai_house })`
/// while the split seat owns transferred entities, and `None` again once
/// reclaimed (even though the empty seat stays registered).
#[test]
fn reclaim_split_base_payload_tracks_split_house_presence_and_objects() {
    let (mut sim, rules, owner) = fixture();
    assert_eq!(reclaim_split_base_payload(&sim, owner), None);

    let split_cmd =
        split_base_payload(&sim, owner, &[1, 2]).expect("local units qualify for base split");
    assert!(sim.apply_command("local", &split_cmd, Some(&rules)));

    let reclaim_cmd = reclaim_split_base_payload(&sim, owner);
    assert_eq!(
        reclaim_cmd,
        Some(Command::ReclaimBaseFromAi {
            ai_house: "local-AI1".to_owned(),
        })
    );

    assert!(sim.apply_command(
        "local",
        &reclaim_cmd.expect("reclaim payload present while split seat owns units"),
        Some(&rules),
    ));
    assert_eq!(reclaim_split_base_payload(&sim, owner), None);
}

/// Reclaim-base donor isolation: another house's live `{other}-AI1` split seat
/// never unlocks a reclaim payload for the local house.
#[test]
fn reclaim_split_base_payload_ignores_other_houses_split_seat() {
    let (mut sim, rules, owner) = fixture();
    let other = sim.intern("other");
    sim.houses_mut_for_test()
        .register(HouseState::new(other, 0, None, true, 0, 10));
    let type_ref = sim.intern("UNIT");
    let mut other_unit = GameEntity::new_at_frame_zero_for_test(
        10,
        0,
        0,
        0,
        0,
        other,
        Health::new(100),
        type_ref,
        EntityCategory::Unit,
        0,
        5,
        false,
    );
    other_unit.lifecycle.set_object_alive_for_test(true);
    other_unit.lifecycle.set_in_limbo_for_test(false);
    sim.entities_mut_for_test().insert(other_unit);

    assert!(sim.apply_command(
        "other",
        &Command::SplitBaseToAi {
            entity_ids: vec![10],
        },
        Some(&rules),
    ));
    assert_eq!(reclaim_split_base_payload(&sim, owner), None);
    assert_eq!(
        reclaim_split_base_payload(&sim, other),
        Some(Command::ReclaimBaseFromAi {
            ai_house: "other-AI1".to_owned(),
        })
    );
}
