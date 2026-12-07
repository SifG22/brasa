use std::path::Path;

use super::*;

fn project(text: &str) -> DevProject {
    DevProject::from_package_json(Path::new("/nonexistent/site"), text).expect("a dev project")
}

fn plain_program(name: &str) -> String {
    name.to_string()
}

#[test]
fn astro_site_runs_its_dev_script_on_the_chosen_port() {
    let astro = project(
        r#"{"scripts": {"build": "astro build", "dev": "astro dev"},
            "dependencies": {"astro": "^5.0.0"}, "packageManager": "pnpm@9.1.0"}"#,
    );
    assert_eq!(astro.framework, DevFramework::Astro);
    assert_eq!(astro.package_manager, PackageManager::Pnpm);
    assert!(astro.takes_port);
    assert!(astro.needs_install);
    assert_eq!(
        astro.command(4322, false, plain_program),
        "pnpm install && pnpm run dev --port 4322"
    );
}

#[test]
fn npm_gets_the_port_after_a_separator_quoted_for_powershell() {
    let mut vite = project(r#"{"scripts": {"dev": "vite"}, "devDependencies": {"vite": "6"}}"#);
    vite.needs_install = false;
    assert_eq!(vite.framework, DevFramework::Vite);
    assert_eq!(vite.package_manager, PackageManager::Npm);
    assert_eq!(
        vite.command(5173, false, plain_program),
        "npm run dev -- --port 5173"
    );
    assert_eq!(
        vite.command(5173, true, |name| format!("{name}.cmd")),
        "npm.cmd run dev '--' --port 5173"
    );
}

#[test]
fn powershell_installs_without_and_and() {
    let next =
        project(r#"{"scripts": {"dev": "next dev --turbopack"}, "dependencies": {"next": "15"}}"#);
    assert_eq!(next.framework, DevFramework::Next);
    assert_eq!(
        next.command(3000, true, plain_program),
        "npm install; if ($?) { npm run dev '--' --port 3000 }"
    );
}

#[test]
fn specific_frameworks_win_over_vite() {
    let kit = project(
        r#"{"scripts": {"dev": "vite dev"},
            "devDependencies": {"vite": "6", "@sveltejs/kit": "2"}}"#,
    );
    assert_eq!(kit.framework, DevFramework::SvelteKit);
    assert!(kit.takes_port);
}

#[test]
fn falls_back_to_other_dev_scripts() {
    let angular =
        project(r#"{"scripts": {"start": "ng serve"}, "dependencies": {"@angular/core": "19"}}"#);
    assert_eq!(angular.framework, DevFramework::Angular);
    assert_eq!(angular.script, "start");
    assert!(angular.takes_port);
}

#[test]
fn no_dev_script_is_no_project() {
    assert!(
        DevProject::from_package_json(Path::new("/x"), r#"{"scripts": {"build": "tsc"}}"#)
            .is_none()
    );
    assert!(DevProject::from_package_json(Path::new("/x"), "not json").is_none());
}

#[test]
fn port_only_goes_to_scripts_that_end_with_the_framework_cli() {
    assert!(runs_last("astro dev", &["astro"]));
    assert!(runs_last("rimraf dist && vite", &["vite"]));
    assert!(runs_last(
        "cross-env NODE_ENV=development next dev",
        &["next"]
    ));
    assert!(runs_last("node_modules/.bin/vite --host", &["vite"]));
    assert!(!runs_last(
        "concurrently \"vite\" \"node server.js\"",
        &["vite"]
    ));
    assert!(!runs_last("node server.js", &["vite"]));
    assert!(!runs_last("vite", &[]));
}

#[test]
fn finds_the_local_url_a_server_prints() {
    assert_eq!(
        local_url_in(" ┃ Local    http://localhost:4321/\n ┃ Network  use --host"),
        Some(("http://localhost:4321/".to_string(), 4321))
    );
    assert_eq!(
        local_url_in("  ➜  Local:   http://127.0.0.1:5174/app/\n"),
        Some(("http://localhost:5174/app/".to_string(), 5174))
    );
    assert_eq!(
        local_url_in("- Local:        http://localhost:3000"),
        Some(("http://localhost:3000/".to_string(), 3000))
    );
    assert_eq!(local_url_in("Network: http://192.168.1.20:5173/"), None);
}
