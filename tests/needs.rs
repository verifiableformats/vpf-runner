//! What the folder must hold for a proof by needs.

use std::fs;
use std::path::Path;

use vpf::Need;
use vpf_runner::needs::meets;

fn write(folder: &Path, path: &str, text: &str) {
    let file = folder.join(path);
    fs::create_dir_all(file.parent().expect("a parent")).expect("a folder");
    fs::write(file, text).expect("a file");
}

fn files(path: &str, at_least: Option<u32>) -> Need {
    Need::Files {
        path: path.to_owned(),
        at_least,
    }
}

#[test]
fn files_count_what_matches_within_a_name() {
    let folder = tempfile::tempdir().expect("a folder");
    let folder = folder.path();
    write(folder, "photos/a.jpg", "a");
    write(folder, "photos/b.jpg", "b");
    write(folder, "photos/notes.txt", "c");
    write(folder, "photos/old/c.jpg", "d");

    assert!(meets(folder, &files("photos/*.jpg", None)).is_ok());
    assert!(meets(folder, &files("photos/*.jpg", Some(2))).is_ok());
    let missing = meets(folder, &files("photos/*.jpg", Some(3))).expect_err("too few");
    assert!(missing.contains("2 of 3"), "{missing}");
    assert!(meets(folder, &files("photos/*/*.jpg", None)).is_ok());
    assert!(meets(folder, &files("report.md", None)).is_err());
}

#[test]
fn a_folder_must_have_something_in_it() {
    let folder = tempfile::tempdir().expect("a folder");
    let folder = folder.path();
    fs::create_dir(folder.join("empty")).expect("a folder");
    write(folder, "full/a.txt", "a");
    let need = |path: &str| Need::Folder {
        path: path.to_owned(),
    };

    assert!(meets(folder, &need("full")).is_ok());
    assert!(meets(folder, &need("empty")).is_err());
    assert!(meets(folder, &need("none")).is_err());
}

#[test]
fn names_need_each_matching_file_named() {
    let folder = tempfile::tempdir().expect("a folder");
    let folder = folder.path();
    write(folder, "invoices/march.pdf", "");
    write(folder, "invoices/april.pdf", "");
    write(folder, "list.md", "- march.pdf\n");
    let need = Need::Names {
        path: "list.md".to_owned(),
        files: "invoices/*.pdf".to_owned(),
    };

    let missing = meets(folder, &need).expect_err("april is not named");
    assert!(missing.contains("april.pdf"), "{missing}");
    write(folder, "list.md", "- march.pdf\n- april.pdf\n");
    assert!(meets(folder, &need).is_ok());
}

#[test]
fn headings_need_words_under_them() {
    let folder = tempfile::tempdir().expect("a folder");
    let folder = folder.path();
    write(
        folder,
        "report.md",
        "# Report\n\n## Sales\n\nThey grew.\n\n## Costs\n\n### Rent\n\nThe same.\n\n## Risks\n",
    );
    let need = |headings: &[&str]| Need::Headings {
        path: "report.md".to_owned(),
        headings: headings.iter().map(|&h| h.to_owned()).collect(),
    };

    assert!(meets(folder, &need(&["Sales", "Costs", "rent"])).is_ok());
    let empty = meets(folder, &need(&["Risks"])).expect_err("no words under it");
    assert!(empty.contains("Risks"), "{empty}");
    assert!(meets(folder, &need(&["Plans"])).is_err());
}

#[test]
fn a_repository_is_on_its_branch() {
    let folder = tempfile::tempdir().expect("a folder");
    let folder = folder.path();
    write(folder, "app/.git/HEAD", "ref: refs/heads/main\n");
    let need = |branch: Option<&str>| Need::Repository {
        path: "app".to_owned(),
        branch: branch.map(str::to_owned),
    };

    assert!(meets(folder, &need(None)).is_ok());
    assert!(meets(folder, &need(Some("main"))).is_ok());
    let wrong = meets(folder, &need(Some("release"))).expect_err("on main");
    assert!(wrong.contains("main"), "{wrong}");
    assert!(
        meets(
            folder,
            &Need::Repository {
                path: "none".to_owned(),
                branch: None
            }
        )
        .is_err()
    );
}

#[test]
fn a_path_never_leaves_the_folder() {
    let folder = tempfile::tempdir().expect("a folder");
    let folder = folder.path();
    write(folder, "a.txt", "a");
    for path in [
        "../a.txt",
        "/etc/passwd",
        "\\a.txt",
        "C:/a.txt",
        "",
        "a/../../b",
    ] {
        let refused = meets(folder, &files(path, None)).expect_err(path);
        assert!(refused.contains("leaves the folder"), "{path}: {refused}");
    }
}
