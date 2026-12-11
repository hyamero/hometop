mod support;

use hometop::state::{handle_key, visible_tools};
use support::{apply_patch, key, load_fixture_state, scenarios};

#[test]
fn every_scenario_patches_and_presses_its_keys() {
    let all = scenarios();
    assert!(all.len() > 20);
    for scenario in &all {
        let mut state = load_fixture_state();
        let patch = scenario.patch.as_ref();
        if let Some(patch) = patch {
            apply_patch(&mut state, patch);
            if let Some(tab) = patch.tab {
                assert_eq!(state.tab, tab, "{}", scenario.name);
            }
            if let Some(scene) = &patch.scene {
                assert_eq!(&state.config.wallpaper.scene, scene, "{}", scenario.name);
            }
            if let Some(menu) = &patch.menu {
                let open = state.menu.as_ref().expect("menu patched in");
                assert_eq!((open.page, open.index), (menu.page, menu.index));
            }
            if patch.tweak.as_deref() == Some("limit-red-95") {
                let tool = *visible_tools(&state).first().expect("a visible tool");
                let window = &state.limits[&tool].value.as_ref().unwrap().windows[0];
                assert_eq!(window.used_percent, 95.0, "{}", scenario.name);
            }
            if let Some(offset) = patch.now_offset_ms {
                assert_eq!(state.now, 1796841720000.0 + offset, "{}", scenario.name);
            }
        }
        for name in &scenario.keys {
            handle_key(&mut state, &key(name));
        }
        for (x, y) in scenario.hover.into_iter().chain(scenario.click) {
            assert!(
                x < scenario.columns && y < scenario.rows,
                "{}",
                scenario.name
            );
        }
        assert!(scenario.frames.unwrap_or(0) < 100, "{}", scenario.name);
    }
}

#[test]
fn proc_sort_scenario_ends_on_memory() {
    let scenario = scenarios()
        .into_iter()
        .find(|scenario| scenario.name == "proc-sort-mem")
        .expect("scenario");
    let mut state = load_fixture_state();
    for name in &scenario.keys {
        handle_key(&mut state, &key(name));
    }
    assert_eq!(state.tab, 1);
    assert_eq!(state.proc_sort, hometop::state::ProcSort::Mem);
}
