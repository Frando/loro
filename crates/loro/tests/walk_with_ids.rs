//! The walks that return ids or editors with the values, against the lookups per element.

use loro::{
    ContainerTrait, ContainerType, ExportMode, LoroDoc, LoroMap, LoroValue, ValueOrContainer,
};
use loro_common::mergeable_marker;

fn doc(peer: u64) -> LoroDoc {
    let d = LoroDoc::new();
    d.set_peer_id(peer).unwrap();
    d
}

fn sync(a: &LoroDoc, b: &LoroDoc) {
    a.import(&b.export(ExportMode::updates(&a.oplog_vv())).unwrap())
        .unwrap();
    b.import(&a.export(ExportMode::updates(&b.oplog_vv())).unwrap())
        .unwrap();
}

fn entries(m: &LoroMap) -> Vec<(String, ValueOrContainer, u64)> {
    let mut out = Vec::new();
    m.for_each_with_editor(|k, v, peer| {
        if let Some(v) = v {
            out.push((k.to_string(), v, peer));
        }
    });
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

fn shown(v: &ValueOrContainer) -> LoroValue {
    match v {
        ValueOrContainer::Value(v) => v.clone(),
        ValueOrContainer::Container(c) => LoroValue::Container(c.id()),
    }
}

#[test]
fn list_walk_matches_ids_and_values() {
    let a = doc(1);
    let b = doc(2);
    let la = a.get_list("l");
    let lb = b.get_list("l");
    la.insert(0, 1).unwrap();
    la.insert_container(1, LoroMap::new()).unwrap();
    lb.insert(0, "b").unwrap();
    lb.insert(1, "c").unwrap();
    a.commit();
    b.commit();
    sync(&a, &b);
    la.delete(1, 1).unwrap();
    a.commit();
    sync(&a, &b);
    for l in [&la, &lb] {
        let mut walked = Vec::new();
        l.for_each_with_id(|id, v| walked.push((id, shown(&v))));
        let looked: Vec<_> = (0..l.len())
            .map(|i| (l.get_id_at(i).unwrap(), shown(&l.get(i).unwrap())))
            .collect();
        assert_eq!(walked, looked);
        assert_eq!(walked.len(), 3);
    }
}

#[test]
fn map_walk_matches_editors_and_children() {
    let a = doc(1);
    let b = doc(2);
    let ma = a.get_map("m");
    ma.insert("x", 1).unwrap();
    ma.ensure_mergeable_text("t")
        .unwrap()
        .insert(0, "hi")
        .unwrap();
    a.commit();
    sync(&a, &b);
    let mb = b.get_map("m");
    mb.insert("x", 2).unwrap();
    mb.insert("y", 3).unwrap();
    mb.delete("y").unwrap();
    b.commit();
    sync(&a, &b);
    for m in [&ma, &mb] {
        let got = entries(m);
        let keys: Vec<_> = got.iter().map(|e| e.0.as_str()).collect();
        assert_eq!(keys, ["t", "x"]);
        for (k, v, peer) in &got {
            assert_eq!(Some(*peer), m.get_last_editor(k));
            assert_eq!(shown(v), shown(&m.get(k).unwrap()));
        }
        assert_eq!(
            shown(&got[0].1),
            LoroValue::Container(ma.ensure_mergeable_text("t").unwrap().id())
        );
        let mut deleted = Vec::new();
        m.for_each_with_editor(|k, v, peer| {
            if v.is_none() {
                deleted.push((k.to_string(), peer));
            }
        });
        assert_eq!(deleted, [("y".to_string(), 2)]);
        assert_eq!(m.get_last_editor("y"), Some(2));
    }
}

#[test]
fn walk_does_not_activate_copied_or_replaced_markers() {
    let d = doc(1);
    let m = d.get_map("m");
    m.ensure_mergeable_map("c").unwrap();
    assert!(matches!(entries(&m)[0].1, ValueOrContainer::Container(_)));
    let copy = mergeable_marker(&m.id(), "c", ContainerType::Map);
    m.insert("d", copy.clone()).unwrap();
    d.get_map("n").insert("c", copy.clone()).unwrap();
    m.insert("c", mergeable_marker(&m.id(), "c", ContainerType::List))
        .unwrap();
    let got = entries(&m);
    let ValueOrContainer::Container(c) = &got[0].1 else {
        panic!("a marker for a list at c is a list");
    };
    assert_eq!(c.id().container_type(), ContainerType::List);
    assert_eq!(shown(&got[1].1), copy);
    assert_eq!(shown(&entries(&d.get_map("n"))[0].1), copy);
    m.insert("c", LoroValue::Binary(vec![0; 8].into())).unwrap();
    assert!(matches!(entries(&m)[0].1, ValueOrContainer::Value(_)));
}

#[test]
fn text_and_marks_match_the_delta() {
    let d = doc(1);
    d.config_text_style(loro::StyleConfigMap::default_rich_text_config());
    let t = d.get_map("m").ensure_mergeable_text("t").unwrap();
    t.insert(0, "héllo wörld").unwrap();
    t.mark(1..4, "bold", true).unwrap();
    t.mark(2..8, "link", "x").unwrap();
    t.unmark(6..7, "link").unwrap();
    d.commit();
    // Typed one character at a time inside the link by another peer, so the run of the link
    // spans many chunks.
    let e = doc(2);
    e.import(&d.export(ExportMode::all_updates()).unwrap())
        .unwrap();
    let te = e.get_map("m").ensure_mergeable_text("t").unwrap();
    for (i, c) in "abc".chars().enumerate() {
        te.insert(4 + i, &c.to_string()).unwrap();
        e.commit();
    }
    sync(&d, &e);
    let (text, marks) = t.text_and_marks();
    assert_eq!(text, t.to_string());
    let mut want = Vec::new();
    let mut at = 0;
    for d in t.to_delta() {
        let loro::TextDelta::Insert { insert, attributes } = d else {
            continue;
        };
        let end = at + insert.chars().count();
        for (k, v) in attributes.into_iter().flatten() {
            if v != LoroValue::Null {
                want.push((k, v, at, end));
            }
        }
        at = end;
    }
    let mut got: Vec<_> = (marks.into_iter())
        .map(|m| (m.key.to_string(), m.value, m.start, m.end))
        .collect();
    // Runs of equal styles may split where the delta joins them; compare per position.
    let spread = |v: &mut Vec<(String, LoroValue, usize, usize)>| {
        let mut out: Vec<_> = (v.drain(..))
            .flat_map(|(k, val, s, e)| (s..e).map(move |i| (k.clone(), val.clone(), i)))
            .collect();
        out.sort_by(|a, b| (&a.0, a.2).cmp(&(&b.0, b.2)));
        out
    };
    assert_eq!(
        got.len(),
        want.len(),
        "one mark per run of equal styles, as the delta"
    );
    let got = spread(&mut got);
    assert_eq!(got, spread(&mut want));
    assert_eq!(
        got.len(),
        6 + 8,
        "bold and link each grow by the 3 inserted characters"
    );
}
