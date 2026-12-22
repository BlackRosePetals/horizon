use super::*;
use crate::browser::horizon::tests::sample;
use horizon_platform::mod_package::mod_surface::uses;
use std::io::Write;

const ID: &str = "coords_hud";
const PLAYED: &str = "1111111111111111111111111111111111111111";
const OTHER: &str = "2222222222222222222222222222222222222222";
const PIN: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const MIXINS: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

fn browser(index: Index, build: LocalFit) -> Browser {
    Browser {
        loaded: Loaded {
            index: Arc::new(index),
            files: Files::LOCAL,
            at: Instant::now(),
        },
        build: Some(build),
        others: std::cell::OnceCell::from(BTreeMap::new()),
    }
}

fn native(dir: &Path, version: &str, hash: &str) -> Index {
    native_table(dir, version, Some(serde_json::json!({"schema":uses::USES_SCHEMA, "made_for":PIN, "entries":[{"id":"fn:give", "hash":hash}]}).to_string()))
}

fn native_table(dir: &Path, version: &str, table: Option<String>) -> Index {
    let mut index = sample();
    let p = &mut index.projects[0];
    p.kind = index::Kind::NativeMod;
    p.key = None;
    let v = &mut p.versions[0];
    let path = dir.join(format!("{version}.hmod"));
    let mut zip = zip::ZipWriter::new(fs::File::create(&path).unwrap());
    for (name, text) in [
        ("Cargo.toml", format!("[package]\nname='{ID}'\nversion='{version}'\n[dependencies]\nhorizon-mod-api={{ path = '.horizon/sdk/api/crates/horizon-mod-api' }}\n")),
        ("src/lib.rs", "compile_error!(\"the browser must not compile me\");".into()),
        ("horizon-mod.toml", format!("id='{ID}'\nname='HUD'\nversion='{version}'\napi='0.2'\ncapabilities=['registries']\n[native]\ngame='{GAME}'\nhorizon='{PIN}'\nmixins='{MIXINS}'\n")),
    ].into_iter().chain(table.map(|text| (uses::USES_FILE, text))) {
        zip.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
        zip.write_all(text.as_bytes()).unwrap();
    }
    zip.finish().unwrap();
    v.api = format!("native-1/{PIN}/{MIXINS}");
    v.version = version.into();
    v.game = GAME.into();
    v.side = None;
    v.capabilities = Default::default();
    v.requires.clear();
    v.file.name = "hud.hmod".into();
    // The index drops a URL that isn't `file:///`, as a Windows path's `C:\` would be.
    let slashed = path.display().to_string().replace('\\', "/");
    v.file.url = format!("file:///{}", slashed.trim_start_matches('/'));
    v.file.size = fs::metadata(&path).unwrap().len();
    v.file.sha256 = index::sha256_file(&path).unwrap();
    v.file.signature = None;
    index::check_file(
        &index,
        &index.projects[0],
        &index.projects[0].versions[0],
        &path,
    )
    .unwrap();
    index
}

#[test]
fn a_verified_gap_becomes_offerable_without_installing_and_the_cache_tracks_file_build_and_sdk() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let mut page = browser(
        native(root, "1.0.0", "match"),
        LocalFit::for_registry_test(root, PLAYED, "match"),
    );
    let initial = page.about(ID, false).unwrap();
    assert!(initial.checking && initial.offer.is_none());
    assert_eq!(initial.verdict, Verdict::Unchecked);
    assert!(page.offer(ID).is_none());
    let checked = page.about(ID, true).unwrap();
    assert_eq!(checked.verdict, Verdict::Fits);
    let offer = checked.offer.unwrap();
    assert!(offer.native());
    assert!(!root.join("horizon-native-mods").exists());
    fs::remove_file(root.join("1.0.0.hmod")).unwrap();
    assert_eq!(page.offer(ID).as_ref(), Some(&offer));
    assert_eq!(page.about(ID, true).unwrap().verdict, Verdict::Fits);
    let original = page.build.replace(LocalFit::for_registry_test(
        &root.join("new"),
        OTHER,
        "match",
    ));
    assert!(page.offer(ID).is_none());
    assert_eq!(page.about(ID, true).unwrap().verdict, Verdict::Unchecked);
    page.build = Some(LocalFit::for_registry_test(
        &root.join("replacement"),
        PLAYED,
        "other",
    ));
    assert!(page.offer(ID).is_none());
    page.build = original;
    assert_eq!(page.offer(ID).as_ref(), Some(&offer));
    page.loaded.index = Arc::new(native(root, "1.0.0", "changed"));
    assert!(page.offer(ID).is_none());
    assert_eq!(page.about(ID, true).unwrap().verdict, Verdict::Incompatible);
    fs::remove_file(root.join("1.0.0.hmod")).unwrap();
    assert_eq!(
        page.about(ID, false).unwrap().verdict,
        Verdict::Incompatible
    );
}

#[test]
fn the_newest_release_that_fits_is_offered_and_rows_distinguish_all_three_outcomes() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let mut index = native(root, "2.0.0", "changed");
    let mut old = native(root, "1.2.0", "right")
        .projects
        .remove(0)
        .versions
        .remove(0);
    let mut revoked = old.clone();
    revoked.version = "3.0.0".into();
    revoked.file.sha256 = "f".repeat(64);
    index.revoked.push(index::Revoked {
        id: ID.into(),
        sha256: Some(revoked.file.sha256.clone()),
        reason: "withdrawn".into(),
        date: "2026-10-10".into(),
    });
    let versions = &mut index.projects[0].versions;
    versions.insert(0, revoked);
    versions.push(old.clone());
    old.api = format!("native-1/{OTHER}/{MIXINS}");
    old.version = "0.9.0".into();
    versions.push(old);
    let page = browser(index, LocalFit::for_registry_test(root, PLAYED, "right"));
    assert!(page.about(ID, false).unwrap().checking);
    let result = page.about(ID, true).unwrap();
    assert_eq!(result.verdict, Verdict::Fits);
    assert_eq!(result.offer.as_ref().unwrap().0.version, "1.2.0");
    assert_eq!(page.offer(ID), result.offer);
    let said = "Installs 1.2.0, the newest version that fits this game";
    assert!(result.lines.iter().any(|line| line == said));
    let index = &page.loaded.index;
    let p = index.project(ID).unwrap();
    let row = |i| version_of(index, p, &p.versions[i]);
    let report = result.report(&row(1)).unwrap();
    assert_eq!(report.target, "Built for aaaaaaa");
    let details = report.details();
    assert!(details.contains("Fits: aaaaaaa"), "{details}");
    assert!(
        details.contains("Doesn't fit: 1111111 (selected)"),
        "{details}"
    );
    assert!(details.contains("Unchecked: 2222222"), "{details}");
    assert_eq!(result.report(&row(2)).unwrap().verdict, Verdict::Fits);
    assert_eq!(result.report(&row(3)).unwrap().verdict, Verdict::Unchecked);
    assert_eq!(result.report(&row(0)).unwrap().verdict, Verdict::Unchecked);
}

#[test]
fn failed_verification_is_not_a_verdict_and_revocation_overrides_a_cached_fit() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let mut page = browser(
        native(root, "3.1.0", "same"),
        LocalFit::for_registry_test(root, PLAYED, "same"),
    );
    let path = root.join("3.1.0.hmod");
    let bytes = fs::read(&path).unwrap();
    fs::write(&path, vec![0; bytes.len()]).unwrap();
    assert_eq!(page.about(ID, true).unwrap().verdict, Verdict::Unchecked);
    fs::write(&path, bytes).unwrap();
    assert!(page.about(ID, true).unwrap().offer.is_some());
    Arc::make_mut(&mut page.loaded.index).projects[0].key = sample().projects[0].key.clone();
    assert!(page.offer(ID).is_none());
    assert_eq!(page.about(ID, true).unwrap().verdict, Verdict::Unchecked);
    let index = Arc::make_mut(&mut page.loaded.index);
    index.projects[0].key = None;
    index.revoked.push(index::Revoked {
        id: ID.into(),
        sha256: None,
        reason: "withdrawn".into(),
        date: "2026-10-10".into(),
    });
    assert!(page.offer(ID).is_none());
}

#[test]
fn an_exact_pin_needs_no_download_but_an_unverified_source_or_damaged_surface_cannot_fill_a_gap() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let mut page = browser(
        native(root, "1.5.0", "valid"),
        LocalFit::for_registry_test(root, PLAYED, "valid"),
    );
    page.loaded.files = Files::default();
    assert!(!page.about(ID, false).unwrap().checking);
    assert_eq!(page.about(ID, true).unwrap().verdict, Verdict::Unchecked);
    page.loaded.files = Files::LOCAL;
    fs::write(
        root.join("kept").join(PLAYED).join("surface.json"),
        "invalid",
    )
    .unwrap();
    assert_eq!(page.about(ID, true).unwrap().verdict, Verdict::Unchecked);
    fs::remove_file(root.join("1.5.0.hmod")).unwrap();
    page.build = Some(LocalFit::for_registry_test(root, PIN, "different"));
    let about = page.about(ID, false).unwrap();
    assert!(!about.checking);
    assert!(about.offer.unwrap().native());
}

#[test]
fn a_missing_broken_or_foreign_uses_table_is_not_a_proven_mismatch() {
    let dir = tempfile::tempdir().unwrap();
    let mut page = browser(
        sample(),
        LocalFit::for_registry_test(dir.path(), PLAYED, "same"),
    );
    let foreign = serde_json::json!({"schema":uses::USES_SCHEMA,"made_for":OTHER,"entries":[]});
    for table in [None, Some("bad json".into()), Some(foreign.to_string())] {
        page.loaded.index = Arc::new(native_table(dir.path(), "4.0.0", table));
        let result = page.about(ID, true).unwrap();
        assert_eq!(result.verdict, Verdict::Unchecked);
        assert!(result.offer.is_none() && !result.checking);
        let p = page.loaded.index.project(ID).unwrap();
        let row = version_of(&page.loaded.index, p, &p.versions[0]);
        assert_eq!(result.report(&row).unwrap().verdict, Verdict::Unchecked);
    }
}

#[test]
fn game_code_answers_come_from_the_signed_archive_not_a_same_length_edit() {
    use base64::{engine::general_purpose::STANDARD, Engine};
    use horizon_platform::mod_package::build_data::{ARCHIVE, FUNCTIONS};
    // USTAR + xz: the four build-data files for PLAYED, with game::tick = "right".
    let archive = STANDARD.decode("/Td6WFoAAATm1rRGAgAhARYAAAB0L+Wj4Cf/ANpdADMdSf+pYfsTCEx6/NS1x9gg3trWrAmozP+Z0oZ4SABlLQqtlZzW2IaerAbqzAVQJkrrBU6OULx9ySUtpCImUs6qvHZyvbh19TagvZwQHquc8VG9RzqTCVa5cpwuxZ2HZKYUOPXSTZR0JOETgilikKP8UMXqDN632vgBcqQx7XXDYFKdkJe8wAZ26IJ7qjwHIXZ674E65emTi/TBhVDr2Dqi0X9CWmZrC8+x13BcILeSW04KyFDTClmWlX4NmrgNvBm/3BK4FEOy+8uWuDtNqdi/bPALff9kwosAAAAAl+FtlJh38rYAAfYBgFAAAOKfG7yxxGf7AgAAAAAEWVo=").unwrap();
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let bundle = |hash: &str| {
        native_table(
            root,
            "4.1.0",
            Some(
                serde_json::json!({
                    "schema":uses::USES_SCHEMA,"made_for":PIN,
                    "entries":[{"id":"game:fn:game::tick","hash":hash}]
                })
                .to_string(),
            ),
        )
    };
    let build = || LocalFit::registry_sdk(root, PLAYED, "same", Some(&archive));
    let mut page = browser(bundle("wrong"), build());
    let retry = build();
    let sdk = root.join("kept").join(PLAYED);
    let extracted = sdk.join("build-data").join(FUNCTIONS);
    let text = fs::read_to_string(&extracted).unwrap();
    fs::write(&extracted, text.replace("right", "wrong")).unwrap();
    let kept = sdk.join(ARCHIVE);
    assert_eq!(fs::read(&kept).unwrap(), archive);
    fs::write(&kept, vec![0; archive.len()]).unwrap();
    assert_eq!(page.about(ID, true).unwrap().verdict, Verdict::Unchecked);
    assert!(page.offer(ID).is_none());
    fs::write(&kept, archive).unwrap();
    page.build = Some(retry);
    assert_eq!(page.about(ID, true).unwrap().verdict, Verdict::Incompatible);
    page.loaded.index = Arc::new(bundle("right"));
    assert!(page.about(ID, true).unwrap().offer.is_some());
}

#[test]
fn palette_caps_ranked_actions_not_raw_matches_and_keeps_removals() {
    let dir = tempfile::tempdir().unwrap();
    let mut index = native(dir.path(), "5.0.0", "palette");
    let template = index.projects.remove(0);
    index.projects = (0..10)
        .map(|i| {
            let mut p = template.clone();
            p.name = format!("HUD {i}");
            p.id = format!("hud_{i}");
            p.downloads = 100 - i;
            if i >= 5 {
                p.versions[0].api = format!("native-1/{PLAYED}/{MIXINS}");
            }
            p
        })
        .collect();
    let page = browser(
        index,
        LocalFit::for_registry_test(dir.path(), PLAYED, "palette"),
    );
    let (found, offers) = page.palette("hud", &["hud_4".to_owned()].into());
    assert_eq!(
        found.iter().map(|p| p.id.as_str()).collect::<Vec<_>>(),
        ["hud_4", "hud_5", "hud_6", "hud_7"]
    );
    assert!(!offers.contains_key("hud_4"));
    assert!(offers["hud_5"].native());
}

#[test]
fn install_rechecks_the_pin_after_download_before_publishing() {
    use crate::{backend, instances};
    const CHILD: &str = "HORIZON_TEST_REGISTRY_PIN";
    let Some(root) = std::env::var_os(CHILD).map(PathBuf::from) else {
        let scratch = tempfile::tempdir().unwrap();
        let root = scratch.path();
        assert!(std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--include-ignored",
                "--exact",
                "browser::horizon::fit::tests::install_rechecks_the_pin_after_download_before_publishing",
            ])
            .env(CHILD, root)
            .env("HORIZON_HOME", root.join("game"))
            .env("HORIZON_LAUNCHER_HOME", root.join("launcher"))
            .env("HORIZON_LAUNCHER_LOCATION_FILE", root.join("location.json"))
            .env("HORIZON_MOD_INDEX", root.join("registry.json"))
            .status()
            .unwrap()
            .success());
        // Libtest also exits successfully when an exact filter selects no test.
        assert!(root
            .join("game")
            .join(crate::native_mods::INSTALLED)
            .join("coords_hud.hmod")
            .is_file());
        return;
    };
    let mut index = native(&root, "5.1.0", "unused");
    index.projects.truncate(1);
    fs::write(
        root.join("registry.json"),
        serde_json::to_vec(&index).unwrap(),
    )
    .unwrap();
    let first = "developer-first";
    let second = "developer-second";
    for (tag, revision) in [(first, PIN), (second, OTHER)] {
        let dir = backend::version_dir(tag);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join(backend::COMPLETE), "").unwrap();
        fs::write(
            dir.join("developer.json"),
            serde_json::json!({"revision":revision}).to_string(),
        )
        .unwrap();
    }
    let id = instances::selected().id;
    let select = |tag: &str| instances::pin_installed_version(&id, Some(tag)).unwrap();
    let instance = select(first);
    let offer = Browser::new(Some(&instance)).unwrap().offer(ID).unwrap();
    let home = &instance.home;
    let error = install(&offer, home, &|_, _| {
        select(second);
    })
    .unwrap_err();
    assert!(error.contains("game build changed"), "{error}");
    assert_eq!(instances::selected().version.as_deref(), Some(second));
    assert!(installed::Installed::load(home).unwrap().entries.is_empty());
    assert!(!home
        .join(crate::native_mods::INSTALLED)
        .join("coords_hud.hmod")
        .exists());
    select(first);
    let installed = install(&offer, home, &|_, _| {}).unwrap();
    assert!(home.join(&installed[0].file).is_file());
    assert_eq!(instances::selected().version.as_deref(), Some(first));
}

#[test]
fn a_content_mod_needs_the_selected_builds_api_not_a_package_or_a_registry_build_listing() {
    let dir = tempfile::tempdir().unwrap();
    let mut index = sample();
    index.projects[0].versions[0].file.url = "file:///not-downloaded.hmod".into();
    let mut page = browser(
        index,
        LocalFit::for_registry_test(dir.path(), PLAYED, "same"),
    );
    let result = page.about(ID, true).unwrap();
    assert_eq!(result.verdict, Verdict::Fits);
    assert!(!result.offer.unwrap().native());
    assert!(result
        .lines
        .iter()
        .any(|line| line == "Built for content API 0.2"));
    page.build.as_mut().unwrap().content_api = Some("0.1".into());
    assert_eq!(page.about(ID, true).unwrap().verdict, Verdict::Incompatible);
    assert!(page.offer(ID).is_none());
    page.build = None;
    assert_eq!(page.about(ID, true).unwrap().verdict, Verdict::Unchecked);
}

/// `versions` as releases of one native mod, newest first.
fn releases(dir: &Path, versions: &[(&str, &str)]) -> Index {
    let mut index = native(dir, versions[0].0, versions[0].1);
    index.projects.truncate(1);
    for (version, hash) in &versions[1..] {
        let mut older = native(dir, version, hash).projects.remove(0);
        index.projects[0].versions.push(older.versions.remove(0));
    }
    index
}

/// Runs `run` as an operation on a game of build [`PLAYED`] whose API is `hash`.
fn on_build(dir: &Path, hash: &str, run: impl FnOnce()) {
    crate::game_shader_api::tests::with_game(&[], || {
        let target = crate::game_shader_api::wasm_target().unwrap();
        target.plays_native(LocalFit::for_registry_test(&dir.join(hash), PLAYED, hash));
        run()
    });
}

#[test]
fn installing_and_updating_take_the_newest_release_that_fits_the_game() {
    let dir = tempfile::tempdir().unwrap();
    let mods = |name: &str| {
        let folder = dir.path().join(name);
        fs::create_dir_all(&folder).unwrap();
        folder
    };
    let index = releases(
        &mods("files"),
        &[("6.3.0", "new"), ("6.2.0", "old"), ("6.1.0", "old")],
    );
    let home = mods("profile");
    let item = project_of(&index, &index.projects[0]).unwrap();
    let install = || install_from(&index, &Files::LOCAL, &item, &home, &|_, _| {});
    let entry = || installed::Installed::load(&home).unwrap().entries.remove(0);
    let offer = || update_from(&index, &Files::LOCAL, &home, &entry()).map(|v| v.map(|v| v.number));
    on_build(dir.path(), "neither", || {
        let error = install().unwrap_err();
        assert!(error.starts_with("No version of "), "{error}");
        assert!(installed::Installed::load(&home)
            .unwrap()
            .entries
            .is_empty());
    });
    on_build(dir.path(), "old", || {
        assert_eq!(install().unwrap()[0].version, "6.2.0");
        // The newest doesn't fit and the installed one does: nothing to offer.
        assert_eq!(offer().unwrap(), None);
    });
    // What the search leaves out is what was shown not to fit.
    let mut query = Query::new("", Kind::Mod);
    query.plays = Some(crate::native_fit::Plays {
        revision: PLAYED.into(),
    });
    let listed = |query: &Query| !search(&index, query).is_empty();
    on_build(dir.path(), "neither", || assert!(!listed(&query)));
    on_build(dir.path(), "old", || assert!(listed(&query)));
    // The game moved on: the newest fits it now.
    on_build(dir.path(), "new", || {
        assert_eq!(offer().unwrap().as_deref(), Some("6.3.0"));
        assert_eq!(install().unwrap()[0].version, "6.3.0");
        assert_eq!(offer().unwrap(), None);
    });
    // And back: the installed one doesn't fit any more, an older one does. It is on offer, but
    // an update never goes back to it: only an install the player asked for does.
    on_build(dir.path(), "old", || {
        assert_eq!(offer().unwrap().as_deref(), Some("6.2.0"));
        assert!(goes_back(&entry(), "6.2.0") && !goes_back(&entry(), "6.4.0"));
        let p = &index.projects[0];
        let error = install_planned(&index, &Files::LOCAL, p, &home, true, || Ok(()), &|_, _| {});
        assert!(error.unwrap_err().contains("6.2.0 does, but it is older"));
        assert_eq!(entry().version, "6.3.0");
        assert_eq!(install().unwrap()[0].version, "6.2.0");
    });
    on_build(dir.path(), "neither", || assert!(offer().is_err()));
}

#[test]
fn a_damaged_download_or_an_unknown_build_never_falls_back() {
    let dir = tempfile::tempdir().unwrap();
    let index = releases(dir.path(), &[("7.1.0", "gone"), ("7.0.0", "here")]);
    let home = dir.path().join("profile");
    fs::create_dir_all(&home).unwrap();
    let item = project_of(&index, &index.projects[0]).unwrap();
    let install = || install_from(&index, &Files::LOCAL, &item, &home, &|_, _| {});
    let newest = dir.path().join("7.1.0.hmod");
    let bytes = fs::read(&newest).unwrap();
    fs::write(&newest, vec![0; bytes.len()]).unwrap();
    on_build(dir.path(), "here", || {
        assert!(install().is_err());
        assert!(installed::Installed::load(&home)
            .unwrap()
            .entries
            .is_empty());
    });
    fs::write(&newest, bytes).unwrap();
    // No SDK to compare with: nothing is installed unchecked, as the Mods page offers nothing.
    crate::game_shader_api::tests::with_game(&[], || {
        let error = install().unwrap_err();
        assert!(error.starts_with("Couldn't check whether"), "{error}");
        assert!(installed::Installed::load(&home)
            .unwrap()
            .entries
            .is_empty());
        // A version the player names is still theirs to install.
        let p = &index.projects[0];
        install_version(&index, &Files::LOCAL, p, &p.versions[0], &home, &|_, _| {}).unwrap();
    });
}

#[test]
fn an_unreadable_or_unknown_release_is_neither_a_misfit_nor_a_reason_to_go_back() {
    let dir = tempfile::tempdir().unwrap();
    // The newest can't be read, and an older one is made for this very build.
    let mut index = releases(dir.path(), &[("3.1.0", "gone"), ("3.0.0", "gone")]);
    index.projects[0].versions[1].api = format!("native-1/{PLAYED}/{MIXINS}");
    fs::write(dir.path().join("3.1.0.hmod"), "damaged").unwrap();
    let build = || LocalFit::for_registry_test(dir.path(), PLAYED, "here");
    let about = browser(index, build()).about(ID, true).unwrap();
    assert!(about.offer.is_none() && about.verdict == Verdict::Unchecked);
    // The newest doesn't fit, and an older one doesn't say.
    let mut index = releases(dir.path(), &[("2.1.0", "gone")]);
    let silent = native_table(dir.path(), "2.0.0", None).projects.remove(0);
    index.projects[0]
        .versions
        .extend(silent.versions.into_iter().take(1));
    let about = browser(index, build()).about(ID, true).unwrap();
    assert_eq!(about.verdict, Verdict::Unchecked);
    // Neither does: the page says so, and what to do.
    let index = releases(dir.path(), &[("1.1.0", "gone"), ("1.0.0", "gone")]);
    let about = browser(index, build()).about(ID, true).unwrap();
    assert_eq!(about.verdict, Verdict::Incompatible);
    let said = about.lines.last().unwrap();
    assert!(said.starts_with("No version of "), "{said}");
}

#[test]
fn a_native_mod_changed_by_hand_is_never_replaced() {
    let dir = tempfile::tempdir().unwrap();
    let index = releases(dir.path(), &[("5.1.0", "same"), ("5.0.0", "same")]);
    let home = dir.path().join("profile");
    fs::create_dir_all(&home).unwrap();
    let p = &index.projects[0];
    let item = project_of(&index, p).unwrap();
    on_build(dir.path(), "same", || {
        let old =
            install_version(&index, &Files::LOCAL, p, &p.versions[1], &home, &|_, _| {}).unwrap();
        let file = home.join(&old.file);
        // The player's own build of the same mod.
        let theirs = dir.path().join("theirs");
        fs::create_dir_all(&theirs).unwrap();
        native(&theirs, "5.0.5", "same");
        fs::copy(theirs.join("5.0.5.hmod"), &file).unwrap();
        let before = fs::read(&file).unwrap();
        assert_eq!(
            update_from(&index, &Files::LOCAL, &home, &old)
                .unwrap()
                .map(|v| v.number),
            None
        );
        let error = install_from(&index, &Files::LOCAL, &item, &home, &|_, _| {}).unwrap_err();
        assert!(error.contains("changed by hand"), "{error}");
        assert_eq!(fs::read(&file).unwrap(), before);
    });
}

#[test]
fn a_release_past_the_bound_leaves_the_answer_open() {
    let dir = tempfile::tempdir().unwrap();
    let names: Vec<String> = (0..=MOST_COMPARED)
        .rev()
        .map(|n| format!("4.{n}.0"))
        .collect();
    let mut list: Vec<_> = names.iter().map(|name| (name.as_str(), "gone")).collect();
    list.last_mut().unwrap().1 = "here";
    let index = releases(dir.path(), &list);
    let home = dir.path().join("profile");
    fs::create_dir_all(&home).unwrap();
    let item = project_of(&index, &index.projects[0]).unwrap();
    let mut query = Query::new("", Kind::Mod);
    query.plays = Some(crate::native_fit::Plays {
        revision: PLAYED.into(),
    });
    on_build(dir.path(), "here", || {
        let error = install_from(&index, &Files::LOCAL, &item, &home, &|_, _| {}).unwrap_err();
        assert!(error.contains("Older ones weren't checked"), "{error}");
        assert!(!search(&index, &query).is_empty());
    });
    let page = browser(
        index,
        LocalFit::for_registry_test(dir.path(), PLAYED, "here"),
    );
    let about = page.about(ID, true).unwrap();
    assert_eq!(about.verdict, Verdict::Unchecked);
}

#[test]
fn an_older_release_made_for_the_game_is_found_without_comparing_all_between() {
    let dir = tempfile::tempdir().unwrap();
    let names: Vec<String> = (0..20).rev().map(|n| format!("8.{n}.0")).collect();
    let list: Vec<_> = names.iter().map(|name| (name.as_str(), "gone")).collect();
    let mut index = releases(dir.path(), &list);
    let versions = &mut index.projects[0].versions;
    versions[19].api = format!("native-1/{PLAYED}/{MIXINS}");
    // Never read: an exact pin needs no file, and the others are past the bound.
    for v in &versions[MOST_COMPARED..] {
        fs::remove_file(dir.path().join(format!("{}.hmod", v.version))).unwrap();
    }
    let page = browser(index, LocalFit::for_registry_test(dir.path(), PLAYED, "x"));
    let about = page.about(ID, true).unwrap();
    assert_eq!(about.offer.unwrap().0.version, "8.0.0");
}

#[test]
fn a_build_never_compared_with_fetches_its_sdk_once_asked() {
    let dir = tempfile::tempdir().unwrap();
    // The SDK is kept in the launcher's own folder: another process, with its own.
    const CHILD: &str = "HORIZON_TEST_REGISTRY_SDK";
    if std::env::var_os(CHILD).is_none() {
        assert!(std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--include-ignored",
                "--exact",
                "browser::horizon::fit::tests::a_build_never_compared_with_fetches_its_sdk_once_asked",
            ])
            .env(CHILD, "1")
            .env("HORIZON_HOME", dir.path().join("game"))
            .env("HORIZON_LAUNCHER_HOME", dir.path().join("launcher"))
            .env("HORIZON_LAUNCHER_LOCATION_FILE", dir.path().join("location.json"))
            .status()
            .unwrap()
            .success());
        return;
    }
    let page = browser(
        native(dir.path(), "9.0.0", "same"),
        LocalFit::published(dir.path(), PLAYED, "same", None, false),
    );
    let before = page.about(ID, false).unwrap();
    assert!(before.checking && before.offer.is_none());
    page.prepare();
    fs::remove_dir_all(dir.path().join("server")).unwrap();
    page.prepare();
    assert!(page.about(ID, true).unwrap().offer.is_some());
}
