//! VERA "base split" receiver tests (`Command::SplitBaseToAi` /
//! `Command::ReclaimBaseFromAi`), beside the delegation receivers they
//! extend.

use crate::map::entities::EntityCategory;
use crate::rules::ini_parser::IniFile;
use crate::rules::ruleset::RuleSet;
use crate::sim::combat::Health;
use crate::sim::command::Command;
use crate::sim::delegation::DelegationIntent;
use crate::sim::game_entity::GameEntity;
use crate::sim::house_state::HouseState;
use crate::sim::world::Simulation;

/// Spawn one bare owned entity of `type_name` for the receiver fixtures.
fn spawn_member(
    sim: &mut Simulation,
    stable_id: u64,
    type_name: &str,
    owner_name: &str,
    category: EntityCategory,
    rules: &RuleSet,
) {
    let owner = sim.interner.intern(owner_name);
    let type_ref = sim.interner.intern(type_name);
    let obj = rules.object(type_name).expect("fixture object type");
    let mut entity = GameEntity::new_at_frame_zero_for_test(
        stable_id,
        20,
        20,
        0,
        0,
        owner,
        Health::new(obj.strength),
        type_ref,
        category,
        0,
        obj.sight.max(0) as u16,
        category == EntityCategory::Unit,
    );
    // A directly-inserted GameEntity keeps the constructed `in_limbo` byte;
    // production spawns clear it through Reveal.
    entity.lifecycle.set_in_limbo_for_test(false);
    sim.substrate.entities.insert(entity);
}

/// A donor house with two structures, seated the way a launch seat is.
fn split_fixture() -> (Simulation, RuleSet) {
    let rules = RuleSet::from_ini(&IniFile::from_str(
        "[BuildingTypes]\n0=POWER\n1=WEAP\n\
         [POWER]\nStrength=1000\n\
         [WEAP]\nStrength=1000\n",
    ))
    .expect("rules");
    let mut sim = Simulation::new();
    let donor = sim.interner.intern("Americans");
    sim.register_house(HouseState::new(donor, 0, Some(donor), true, 500, 10));
    (sim, rules)
}

/// A split transfers its structures to a new allied `{donor}-AI1` house,
/// and a second split reuses that one house instead of naming a second.
#[test]
fn split_transfers_to_one_reused_ai_house() {
    let (mut sim, rules) = split_fixture();
    spawn_member(
        &mut sim,
        1,
        "POWER",
        "Americans",
        EntityCategory::Structure,
        &rules,
    );
    spawn_member(
        &mut sim,
        2,
        "WEAP",
        "Americans",
        EntityCategory::Structure,
        &rules,
    );
    let donor = sim.interner.get("Americans").expect("interned donor");

    assert!(sim.apply_command(
        "Americans",
        &Command::SplitBaseToAi {
            entity_ids: vec![1, 2],
        },
        Some(&rules),
    ));
    let ai = sim.interner.get("Americans-AI1").expect("derived name");
    assert!(sim.houses.contains_key(&ai), "the first split creates it");
    assert_eq!(
        sim.substrate.entities.get(1).map(|e| e.owner()),
        Some(ai),
        "both structures change hands"
    );
    assert_eq!(sim.substrate.entities.get(2).map(|e| e.owner()), Some(ai));
    let ai_state = sim.houses.get(&ai).expect("registered seat");
    assert!(!ai_state.is_human());
    assert!(ai_state.command_driven(), "the seat is command-driven");
    // Allied in both directions, the way the donor can read the AI house
    // and the AI house can read the donor.
    assert!(
        sim.house_alliances().is_allied(&sim.interner, donor, ai)
            && sim.house_alliances().is_allied(&sim.interner, ai, donor)
    );

    // A second split adds to the same AI house: the derived name resolves
    // to the registered house (a second registration would have panicked).
    spawn_member(
        &mut sim,
        3,
        "POWER",
        "Americans",
        EntityCategory::Structure,
        &rules,
    );
    assert!(sim.apply_command(
        "Americans",
        &Command::SplitBaseToAi {
            entity_ids: vec![3],
        },
        Some(&rules),
    ));
    assert_eq!(sim.substrate.entities.get(3).map(|e| e.owner()), Some(ai));
    assert!(
        sim.houses.get(&ai).is_some_and(|state| state.command_driven()),
        "reused, not rebuilt: the seat keeps its treatment"
    );
}

/// One foreign-owned id refuses the whole command: no transfer, no new
/// house, nothing interned.
#[test]
fn split_refuses_a_foreign_id_without_mutation() {
    let (mut sim, rules) = split_fixture();
    spawn_member(
        &mut sim,
        1,
        "POWER",
        "Americans",
        EntityCategory::Structure,
        &rules,
    );
    spawn_member(&mut sim, 2, "WEAP", "Russians", EntityCategory::Structure, &rules);
    sim.interner.intern("Russians");
    let americans = sim.interner.get("Americans").expect("interned donor");
    let russians = sim.interner.get("Russians").expect("interned other");

    assert!(
        !sim.apply_command(
            "Americans",
            &Command::SplitBaseToAi {
                entity_ids: vec![1, 2],
            },
            Some(&rules),
        ),
        "a foreign id drops the whole command"
    );
    assert_eq!(
        sim.substrate.entities.get(1).map(|e| e.owner()),
        Some(americans),
        "no mutation: owners unchanged"
    );
    assert_eq!(sim.substrate.entities.get(2).map(|e| e.owner()), Some(russians));
    assert!(
        sim.interner.get("Americans-AI1").is_none(),
        "the derived name is never interned on a refused split"
    );
}

/// Only the `{X}` of a registered `{X}-AI1` house may reclaim; the donor's
/// reclaim returns every object and leaves the AI house registered, empty.
#[test]
fn reclaim_returns_everything_and_refuses_a_non_donor() {
    let (mut sim, rules) = split_fixture();
    spawn_member(
        &mut sim,
        1,
        "POWER",
        "Americans",
        EntityCategory::Structure,
        &rules,
    );
    spawn_member(
        &mut sim,
        2,
        "WEAP",
        "Americans",
        EntityCategory::Structure,
        &rules,
    );
    assert!(sim.apply_command(
        "Americans",
        &Command::SplitBaseToAi {
            entity_ids: vec![1, 2],
        },
        Some(&rules),
    ));
    let donor = sim.interner.get("Americans").expect("interned donor");
    let ai = sim.interner.get("Americans-AI1").expect("derived name");
    sim.interner.intern("Russians");

    // A foreign caller, and a donor naming another house's AI seat, refuse.
    assert!(!sim.apply_command(
        "Russians",
        &Command::ReclaimBaseFromAi {
            ai_house: "Americans-AI1".to_owned(),
        },
        Some(&rules),
    ));
    assert!(
        !sim.apply_command(
            "Americans",
            &Command::ReclaimBaseFromAi {
                ai_house: "Russians-AI1".to_owned(),
            },
            Some(&rules),
        ),
        "no {donor}-AI1 house of that name exists"
    );
    assert_eq!(
        sim.substrate.entities.get(1).map(|e| e.owner()),
        Some(ai),
        "the refusals transfer nothing"
    );

    assert!(sim.apply_command(
        "Americans",
        &Command::ReclaimBaseFromAi {
            ai_house: "Americans-AI1".to_owned(),
        },
        Some(&rules),
    ));
    assert_eq!(sim.substrate.entities.get(1).map(|e| e.owner()), Some(donor));
    assert_eq!(sim.substrate.entities.get(2).map(|e| e.owner()), Some(donor));
    assert!(
        sim.houses.contains_key(&ai),
        "the AI house stays registered, empty"
    );
}

/// A split removes the transferred ids from the donor's delegation groups,
/// so a handed-over member never stays with the old house's lieutenant.
#[test]
fn split_removes_transferred_ids_from_donor_delegation() {
    let rules = RuleSet::from_ini(&IniFile::from_str(
        "[BuildingTypes]\n0=POWER\n\
         [POWER]\nStrength=1000\n\
         [VehicleTypes]\n0=MTNK\n\
         [MTNK]\nStrength=100\nSpeed=4\n",
    ))
    .expect("rules");
    let mut sim = Simulation::new();
    let donor = sim.interner.intern("Americans");
    sim.register_house(HouseState::new(donor, 0, Some(donor), true, 500, 10));
    spawn_member(&mut sim, 5, "MTNK", "Americans", EntityCategory::Unit, &rules);

    assert!(sim.apply_command(
        "Americans",
        &Command::DelegateAssets {
            entity_ids: vec![5],
            intent: DelegationIntent::AutoReact,
        },
        Some(&rules),
    ));
    assert!(
        sim.delegation().is_delegated(donor, 5),
        "the id is delegated before the split"
    );

    assert!(sim.apply_command(
        "Americans",
        &Command::SplitBaseToAi {
            entity_ids: vec![5],
        },
        Some(&rules),
    ));
    let ai = sim.interner.get("Americans-AI1").expect("derived name");
    assert_eq!(sim.substrate.entities.get(5).map(|e| e.owner()), Some(ai));
    assert!(
        !sim.delegation().is_delegated(donor, 5),
        "the transferred id leaves the donor's registry"
    );
    assert_eq!(sim.delegation().groups_of(donor).count(), 0);
}
