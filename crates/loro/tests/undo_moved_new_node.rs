//! Undo of a node creation after another peer moved the node.
use loro::{ExportMode, LoroDoc, LoroText, TreeID, UndoManager};

fn sync(from: &LoroDoc, to: &LoroDoc) {
    to.import(&from.export(ExportMode::updates(&to.oplog_vv())).unwrap())
        .unwrap();
}

/// A creates node `n` and writes its text in one commit, B moves `n`, A undoes.
fn run(mergeable: bool) -> (LoroDoc, LoroDoc, TreeID) {
    let a = LoroDoc::new();
    a.set_peer_id(1).unwrap();
    let t = a.get_tree("blocks");
    t.create(None).unwrap();
    t.create(None).unwrap();
    a.commit();
    let b = LoroDoc::new();
    b.set_peer_id(2).unwrap();
    sync(&a, &b);

    let mut undo = UndoManager::new(&a);
    let n = t.create_at(None, 1).unwrap();
    let meta = t.get_meta(n).unwrap();
    let text = if mergeable {
        meta.ensure_mergeable_text("text").unwrap()
    } else {
        meta.insert_container("text", LoroText::new()).unwrap()
    };
    text.insert(0, "zDoc").unwrap();
    a.commit();
    sync(&a, &b);

    b.get_tree("blocks").mov_to(n, None, 2).unwrap();
    b.commit();
    sync(&b, &a);

    assert!(undo.can_undo());
    undo.undo().unwrap();
    sync(&a, &b);
    (a, b, n)
}

#[test]
fn undo_of_a_created_node_another_peer_moved() {
    for mergeable in [false, true] {
        let (a, b, n) = run(mergeable);
        let t = a.get_tree("blocks");
        let deleted = t.is_node_deleted(&n).unwrap();
        let text = t
            .get_meta(n)
            .unwrap()
            .get("text")
            .and_then(|v| v.into_container().ok())
            .and_then(|c| c.into_text().ok())
            .map(|t| t.to_string());
        eprintln!("mergeable={mergeable}: node deleted={deleted}, text={text:?}");
        assert_eq!(a.get_deep_value(), b.get_deep_value());
        // A's text insert is A's op in effect: undo reverts it whether or not the node stays.
        assert!(
            deleted || text.as_deref().unwrap_or("").is_empty(),
            "mergeable={mergeable}: A's text survived the undo of its own insert: {text:?}"
        );
    }
}
