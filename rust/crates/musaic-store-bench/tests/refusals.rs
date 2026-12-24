//! The harness works only in scratch folders and never near `~/.musaic`.

use std::path::{Path, PathBuf};
use std::process::Command;

fn bench(home: &Path, args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_musaic-store-bench"))
        .args(args)
        .env("HOME", home)
        .env("USERPROFILE", home)
        .output()
        .expect("run the harness")
}

/// A folder outside the temp directory with no `work` folder above it.
fn outside() -> PathBuf {
    if cfg!(windows) {
        PathBuf::from("C:\\musaic-store-bench-refused")
    } else {
        PathBuf::from("/musaic-store-bench-refused")
    }
}

/// Every command, pointed at `dir`; each must refuse and create nothing.
fn all_refuse(home: &Path, dir: &Path) {
    let dir_arg = dir.to_str().unwrap();
    let library = home.join("library");
    let library = library.to_str().unwrap();
    let commands: [&[&str]; 4] = [
        &["prepare", "--library", library, "--work", dir_arg],
        &["run", "--work", dir_arg, "--store", "sqlite", "--runs", "1"],
        &["build", "--work", dir_arg],
        &["summary", "--work", dir_arg],
    ];
    let existed = dir.exists();
    for args in commands {
        let out = bench(home, args);
        let text = String::from_utf8_lossy(&out.stderr);
        assert!(!out.status.success(), "{args:?} was accepted");
        assert!(text.contains("refused"), "{args:?}: {text}");
        assert_eq!(dir.exists(), existed, "{args:?} created {}", dir.display());
    }
}

#[test]
fn refuses_outside_the_temp_and_work_folders() {
    let home = tempfile::tempdir().unwrap();
    all_refuse(home.path(), &outside());
}

#[test]
fn refuses_the_config_folder_even_under_temp_or_work() {
    let home = tempfile::tempdir().unwrap();
    let config = home.path().join(".musaic");
    all_refuse(home.path(), &config);
    all_refuse(home.path(), &config.join("work").join("bench"));
    assert!(!config.exists());
}

#[cfg(unix)]
#[test]
fn refuses_a_path_that_reaches_a_refused_place_through_a_link() {
    let home = tempfile::tempdir().unwrap();
    std::fs::create_dir(home.path().join(".musaic")).unwrap();
    let link = home.path().join("link");
    std::os::unix::fs::symlink(home.path().join(".musaic"), &link).unwrap();
    all_refuse(home.path(), &link.join("bench"));
    let away = home.path().join("away");
    std::os::unix::fs::symlink("/", &away).unwrap();
    all_refuse(home.path(), &away.join("musaic-store-bench-refused"));
}

#[test]
fn accepts_a_temp_folder_and_refuses_one_it_did_not_make() {
    let home = tempfile::tempdir().unwrap();
    let work = home.path().join("fresh");
    let out = bench(home.path(), &["summary", "--work", work.to_str().unwrap()]);
    let text = String::from_utf8_lossy(&out.stderr);
    assert!(!text.contains("refused"), "{text}");

    let used = home.path().join("used");
    std::fs::create_dir(&used).unwrap();
    std::fs::write(used.join("mine.txt"), "kept").unwrap();
    let used_arg = used.to_str().unwrap();
    let library = home.path().to_str().unwrap();
    for args in [
        &["prepare", "--library", library, "--work", used_arg][..],
        // No run: a build that is not refused would take minutes.
        &["build", "--work", used_arg, "--runs", "0"],
    ] {
        let out = bench(home.path(), args);
        let text = String::from_utf8_lossy(&out.stderr);
        assert!(!out.status.success());
        assert!(text.contains("did not make"), "{args:?}: {text}");
        // Nor is it marked as the harness's, which would open it to `prepare`.
        assert_eq!(std::fs::read_dir(&used).unwrap().count(), 1, "{args:?}");
    }
    assert_eq!(
        std::fs::read_to_string(used.join("mine.txt")).unwrap(),
        "kept"
    );
}

#[test]
fn an_empty_collection_is_refused_before_anything_is_removed() {
    let home = tempfile::tempdir().unwrap();
    let library = home.path().join("library");
    let work = home.path().join("bench");
    std::fs::create_dir(&library).unwrap();
    std::fs::write(library.join(".bench-library"), "").unwrap();
    std::fs::create_dir(&work).unwrap();
    std::fs::write(work.join(".musaic-store-bench"), "").unwrap();
    std::fs::write(work.join("samples.jsonl"), "kept").unwrap();
    let (library, work_arg) = (library.to_str().unwrap(), work.to_str().unwrap());
    let args = ["prepare", "--library", library, "--work", work_arg];
    let out = bench(home.path(), &args);
    let text = String::from_utf8_lossy(&out.stderr);
    assert!(!out.status.success());
    assert!(text.contains("holds no album"), "{text}");
    assert_eq!(
        std::fs::read_to_string(work.join("samples.jsonl")).unwrap(),
        "kept"
    );
}

#[test]
fn the_minimal_program_leaves_an_existing_file_alone() {
    let home = tempfile::tempdir().unwrap();
    let run = |path: &Path| {
        Command::new(env!("CARGO_BIN_EXE_minimal-sqlite"))
            .arg(path)
            .output()
            .expect("run the minimal program")
    };
    let path = home.path().join("library.db");
    assert!(run(&path).status.success());
    let before = std::fs::read(&path).unwrap();
    let out = run(&path);
    let text = String::from_utf8_lossy(&out.stderr);
    assert!(!out.status.success());
    assert!(text.starts_with("Error: \"refused"), "{text}");
    assert_eq!(std::fs::read(&path).unwrap(), before);
}

#[test]
fn has_no_other_commands_or_options() {
    let home = tempfile::tempdir().unwrap();
    for args in [
        &["serve"][..],
        &["run", "--host", "example.org"],
        &["summary", "--work"],
        &[],
    ] {
        assert!(!bench(home.path(), args).status.success(), "{args:?}");
    }
}

#[test]
fn the_stores_that_needed_the_prototype_say_where_it_is() {
    let home = tempfile::tempdir().unwrap();
    let work = home.path().join("fresh");
    let work = work.to_str().unwrap();
    for store in ["redb", "both", "redb-quick-repair"] {
        let out = bench(
            home.path(),
            &["run", "--work", work, "--store", store, "--runs", "1"],
        );
        let text = String::from_utf8_lossy(&out.stderr);
        assert!(!out.status.success(), "{store} was accepted");
        assert!(
            text.contains("c2ef25b1a6fed8dc558aea45d0fa6ca79c92d987"),
            "{store}: {text}"
        );
    }
}
