use loro::{ExportMode, IdLp, LoroDoc};

#[test]
fn last_edit_idlp_follows_writes_deletes_and_sync() {
    let a = LoroDoc::new();
    a.set_peer_id(1).unwrap();
    let map = a.get_map("m");
    assert_eq!(map.get_last_edit_idlp("k"), None);
    map.insert("x", 0).unwrap();
    map.insert("k", 1).unwrap();
    assert_eq!(map.get_last_edit_idlp("k"), Some(IdLp::new(1, 1)));
    map.delete("k").unwrap();
    assert_eq!(map.get_last_edit_idlp("k"), Some(IdLp::new(1, 2)));
    a.commit();

    let b = LoroDoc::new();
    b.import(&a.export(ExportMode::Snapshot).unwrap()).unwrap();
    assert_eq!(
        b.get_map("m").get_last_edit_idlp("k"),
        Some(IdLp::new(1, 2))
    );
    assert_eq!(
        b.get_map("m").get_last_edit_idlp("x"),
        Some(IdLp::new(1, 0))
    );
    assert_eq!(loro::LoroMap::new().get_last_edit_idlp("k"), None);
}
