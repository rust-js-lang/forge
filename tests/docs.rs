use std::{collections::BTreeSet, fs, path::Path};

#[test]
fn architecture_links_to_an_index_of_unique_decisions() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let design = fs::read_to_string(root.join("DESIGN.md")).unwrap();
    assert!(design.contains("](adr/README.md)"));
    let dir = root.join("adr");
    let index = fs::read_to_string(dir.join("README.md")).unwrap();
    let mut ids = BTreeSet::new();
    for item in fs::read_dir(&dir).unwrap() {
        let name = item.unwrap().file_name().into_string().unwrap();
        if name == "README.md" || !name.ends_with(".md") {
            continue;
        }
        let (id, _) = name.split_once('-').expect("numbered ADR filename");
        assert!(
            id.len() == 4 && id.bytes().all(|b| b.is_ascii_digit()),
            "{name}"
        );
        assert!(ids.insert(id.to_owned()), "duplicate ADR {id}");
        assert!(index.contains(&format!("]({name})")), "unindexed {name}");
    }
    for link in index.split("](").skip(1) {
        let (file, _) = link.split_once(')').expect("closed Markdown link");
        if !file.contains("://") {
            assert!(dir.join(file).is_file(), "broken ADR link {file}");
        }
    }
}
