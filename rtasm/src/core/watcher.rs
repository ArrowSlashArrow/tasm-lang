//! Group watcher (`tasmc -w`): shows which groups run while the level plays.
//!
//! For every routine group `n` with triggers, a pulse trigger is put in group `n` at the
//! x-position of the group's first trigger, so it runs whenever the group is spawned, and pulses
//! colour channel `n`. A text object reading `n`, with channel `n` as its detail colour, lights up
//! with it. Only groups below 1000 can be watched: channels 1000 and up are the level's special
//! channels (background, ground, ...). Auxiliary groups (the intermediate spawn triggers of
//! compares) aren't watched, so each label stands for one routine.

use alloc::collections::{BTreeMap, BTreeSet};

use gdlib::cclocallevels::{
    gdlevel::GDLevel,
    gdobj::{
        GDObject, PulseTrigger, TextObject,
        meta::GDObjConfig,
        structs::{Colour, ColourChannel, PulseMode, PulseTarget},
    },
};

/// Groups from this ID up have no colour channel of their own.
pub const FIRST_UNWATCHABLE_GROUP: i16 = 1000;

/// Colour that a channel is pulsed with.
const PULSE_COLOUR: (u8, u8, u8) = (0x00, 0x00, 0x00);
const PULSE_FADE_IN: f32 = 0.0;
const PULSE_HOLD: f32 = 0.0;
const PULSE_FADE_OUT: f32 = 0.15;

/// The labels form a grid left of the item displays (x = -75), growing left and up.
const LABEL_X: f32 = 135.0;
const LABEL_Y: f32 = 45.0;
const LABEL_SPACING: f32 = 20.0;
const LABELS_PER_ROW: usize = 10;

pub struct WatcherSummary {
    /// Groups that got a pulse trigger and a label.
    pub watched: usize,
    /// Groups with triggers that can't be watched (`>= FIRST_UNWATCHABLE_GROUP`).
    pub unwatchable: Vec<i16>,
}

/// Adds the group watcher to a compiled level, for the groups in `routine_groups` (the groups
/// of the program's routines; auxiliary groups are left out). Call it once per level.
pub fn add_group_watcher(level: &mut GDLevel, routine_groups: &[i16]) -> WatcherSummary {
    let routine_groups: BTreeSet<i16> = routine_groups.iter().copied().collect();
    // the left-most spawnable trigger of each group: where the group starts running
    let mut starts: BTreeMap<i16, (f32, f32)> = BTreeMap::new();
    for obj in level.get_objects_ref().into_iter().flatten() {
        if !obj.config.trigger_cfg.spawnable {
            continue;
        }
        let (x, y) = obj.config.pos;
        for &g in &obj.config.groups {
            if g <= 0 || !routine_groups.contains(&g) {
                continue;
            }
            starts
                .entry(g)
                .and_modify(|s| {
                    if x < s.0 {
                        *s = (x, y);
                    }
                })
                .or_insert((x, y));
        }
    }

    let mut summary = WatcherSummary {
        watched: 0,
        unwatchable: vec![],
    };
    let mut objects = vec![];
    for (&group, &(x, y)) in &starts {
        if group >= FIRST_UNWATCHABLE_GROUP {
            summary.unwatchable.push(group);
            continue;
        }
        // same x as the group's first trigger, so it runs in the same tick
        // offset in y so it doesn't cover that trigger in the editor
        let pulse_cfg = GDObjConfig::default()
            .with_pos(x, y - 7.5)
            .with_scale(0.5, 0.5)
            .with_groups([group])
            .with_spawnable(true)
            .with_multitrigger(true);
        objects.push(GDObject::from_config(
            &pulse_cfg,
            PulseTrigger {
                pulse_fade_in_time: PULSE_FADE_IN,
                pulse_hold_time: PULSE_HOLD,
                pulse_fade_out_time: PULSE_FADE_OUT,
                exclusive_pulse: false,
                pulse_target: PulseTarget::Channel(ColourChannel::Channel(group)),
                pulse_mode: PulseMode::Colour(Colour::from_rgb(PULSE_COLOUR)),
            },
        ));

        let (row, col) = (
            summary.watched / LABELS_PER_ROW,
            summary.watched % LABELS_PER_ROW,
        );
        let label_cfg = GDObjConfig::new()
            .with_pos(
                LABEL_X + col as f32 * LABEL_SPACING,
                LABEL_Y + row as f32 * LABEL_SPACING,
            )
            .with_scale(0.5, 0.5)
            .with_base_colour(ColourChannel::Channel(group));

        objects.push(GDObject::from_config(
            &label_cfg,
            TextObject {
                text: group.to_string(),
                kerning: 0,
            },
        ));
        summary.watched += 1;
    }
    level.add_objects(objects);
    summary
}

// #[cfg(test)]
// mod tests {
//     use super::*;
//     use gdlib::cclocallevels::{gdlevel::version::GDVersion, gdobj::ObjectProperties};

//     fn trigger(x: f32, group: i16, spawnable: bool) -> GDObject {
//         let mut cfg = GDObjConfig::default()
//             .with_pos(x, 100.0)
//             .with_groups([group]);
//         cfg.set_spawnable(spawnable);
//         GDObject::from_config(
//             &cfg,
//             TextObject {
//                 text: String::new(),
//                 kerning: 0,
//             },
//         )
//     }

//     #[test]
//     fn one_pulse_per_group_at_its_first_trigger() {
//         let mut level = GDLevel::new(GDVersion::GD22081);
//         level.add_objects([
//             trigger(135.0, 1, true),
//             trigger(105.0, 1, true),
//             trigger(105.0, 2, true),
//             trigger(50.0, 3, false), // not spawnable: not a group that runs
//             trigger(105.0, 1500, true),
//             trigger(90.0, 4, true), // auxiliary group (not a routine): not watched
//         ]);
//         let summary = add_group_watcher(&mut level, &[1, 2, 3, 1500]);
//         assert_eq!(summary.watched, 2);
//         assert_eq!(summary.unwatchable, vec![1500]);

//         let objs = level.get_objects_ref().unwrap();
//         let pulses: Vec<_> = objs
//             .iter()
//             .filter_map(|o| PulseTrigger::from_object(o).map(|p| (o, p)))
//             .collect();
//         assert_eq!(pulses.len(), 2);
//         for (obj, pulse) in &pulses {
//             let g = obj.config.groups[0];
//             assert_eq!(
//                 pulse.pulse_target,
//                 PulseTarget::Channel(ColourChannel::Channel(g))
//             );
//             assert_eq!(obj.config.pos.0, 105.0);
//             assert!(obj.config.trigger_cfg.spawnable);
//         }
//         let labels: Vec<_> = objs[6..]
//             .iter()
//             .filter_map(|o| TextObject::from_object(o).map(|t| (o, t.text)))
//             .collect();
//         assert_eq!(labels.len(), 2);
//         for (obj, text) in labels {
//             let g: i16 = text.parse().unwrap();
//             assert_eq!(obj.config.colour_channels.1, ColourChannel::Channel(g));
//         }
//     }
// }
