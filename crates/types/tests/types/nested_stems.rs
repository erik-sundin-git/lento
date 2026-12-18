// SPDX-License-Identifier: GPL-3.0-or-later
//! Nested stems (ADR 0011 §1): parent lookup and the mix rule shared by engine and export.

use lento_types::{StemLevel, resolve_nested, stem_parent, stem_parents};

const N: StemLevel = StemLevel {
    gain_db: 0.0,
    mute: false,
    solo: false,
};

fn names() -> Vec<&'static str> {
    vec!["vocals", "drums", "vocals/lead", "vocals/backing", "vocals/choir"]
}

#[test]
fn parent_of_a_path_name_is_found_among_the_loaded_names() {
    assert_eq!(stem_parent("vocals/lead"), Some("vocals"));
    assert_eq!(stem_parent("vocals"), None);
    assert_eq!(stem_parent("/x"), None);
    assert_eq!(
        stem_parents(&names()),
        [None, None, Some(0), Some(0), Some(0)]
    );
    // A child whose parent is not loaded is a plain stem.
    assert_eq!(stem_parents(&["guitar/lead", "bass"]), [None, None]);
}

#[test]
fn flat_names_resolve_to_the_same_levels() {
    let l = vec![
        StemLevel {
            gain_db: -6.0,
            ..N
        },
        StemLevel { mute: true, ..N },
        StemLevel { solo: true, ..N },
    ];
    assert_eq!(resolve_nested(&l, &stem_parents(&["a", "b", "c"])), l);
}

#[test]
fn a_parent_with_children_is_not_summed() {
    let p = stem_parents(&names());
    let r = resolve_nested(&[N; 5], &p);
    assert!(r[0].mute && r[0].gain_db == f32::NEG_INFINITY);
    assert_eq!(&r[1..], &[N; 4]);
}

#[test]
fn muting_the_parent_mutes_every_child_and_its_gain_adds() {
    let p = stem_parents(&names());
    let mut l = [N; 5];
    l[0].mute = true;
    let r = resolve_nested(&l, &p);
    assert!(r[2].mute && r[3].mute && r[4].mute && !r[1].mute);
    l[0] = StemLevel {
        gain_db: -6.0,
        ..N
    };
    l[3].gain_db = -3.0;
    let r = resolve_nested(&l, &p);
    assert_eq!((r[2].gain_db, r[3].gain_db), (-6.0, -9.0));
}

#[test]
fn soloing_the_parent_solos_its_unmuted_children() {
    let p = stem_parents(&names());
    let mut l = [N; 5];
    l[0].solo = true;
    l[4].mute = true;
    let r = resolve_nested(&l, &p);
    assert!(r[0].solo, "the parent stays in the solo count");
    assert!(r[2].solo && r[3].solo && !r[4].solo && !r[1].solo);
}

#[test]
fn solo_of_one_child_is_like_any_stem() {
    let p = stem_parents(&names());
    let mut l = [N; 5];
    l[2].solo = true;
    let r = resolve_nested(&l, &p);
    assert_eq!(r.iter().filter(|x| x.solo).count(), 1);
    assert!(r[2].solo);
}

#[test]
fn grandchildren_inherit_through_the_chain() {
    let n = ["a", "a/b", "a/b/c", "a/b/d"];
    let p = stem_parents(&n);
    assert_eq!(p, [None, Some(0), Some(1), Some(1)]);
    let mut l = [N; 4];
    l[0].mute = true;
    let r = resolve_nested(&l, &p);
    assert!(r[0].mute && r[1].mute && r[1].gain_db == f32::NEG_INFINITY);
    assert!(r[2].mute && r[3].mute && r[2].gain_db == 0.0);
}
