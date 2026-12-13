use std::{
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use crate::{
    ApplicationBuilder,
    dependency_injection::{CfgOption, DependencyInjectableService},
    hosted_service::{BackGroundService, ConfigurationWatcherBackgroundService},
    services::configuration::{CfgEntryAllowReloadFile, ConfigurationService},
};
use serde::Deserialize;

#[derive(Debug, Default, Clone, PartialEq, Deserialize)]
pub struct AppSettings {
    pub app_name: String,
    #[serde(default)]
    pub max_connections: u32,
}

#[derive(Debug, Default, Clone, PartialEq, Deserialize)]
struct SectionOne {
    value: u32,
}

#[derive(Debug, Default, Clone, PartialEq, Deserialize)]
struct SectionTwo {
    value: u32,
}

/// a section type without defaults on its fields, so a partial section does not deserialize
#[derive(Debug, Clone, PartialEq, Deserialize)]
struct StrictSection {
    name: String,
}

/// temp folder removed on drop, every test uses its own
struct TempDir(PathBuf);

impl TempDir {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("asp_dot_rust_reload_{}_{}", name, std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        TempDir(path)
    }

    fn file(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }

    fn write(&self, name: &str, content: &str) -> PathBuf {
        let path = self.file(name);
        std::fs::write(&path, content).unwrap();
        path
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn app_settings_toml(name: &str, max_connections: u32) -> String {
    format!("[app_setting]\napp_name = \"{}\"\nmax_connections = {}\n", name, max_connections)
}

async fn wait_until(what: &str, mut condition: impl FnMut() -> bool) {
    let started = Instant::now();
    while !condition() {
        assert!(started.elapsed() < Duration::from_secs(30), "timed out waiting for: {}", what);
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

#[tokio::test]
async fn configure_has_no_value_until_the_configuration_is_loaded() {
    let dir = TempDir::new("deferred");
    let file = dir.write("appsettings.toml", &app_settings_toml("loaded", 1));
    let mut builder = ApplicationBuilder::new("TestReloadDeferred");
    builder.configuration.add_toml_file(&file, true).configure::<AppSettings>("app_setting");

    // registered, but nothing is read yet
    assert!(builder.configuration.contains::<AppSettings>());
    let handle = builder.configuration.get::<AppSettings>();
    assert!(!handle.capture().has_value());

    let _configuration = builder.configuration.build();

    let loaded: CfgOption<AppSettings> = handle.capture();
    assert!(loaded.has_value());
    assert_eq!(loaded.unwrap().app_name, "loaded");
}

#[tokio::test]
async fn configure_does_not_depend_on_the_order_of_add_toml_file() {
    let dir = TempDir::new("order");
    let file = dir.write("appsettings.toml", "[one]\nvalue = 4\n");
    let mut builder = ApplicationBuilder::new("TestReloadOrder");
    builder.configuration.configure::<SectionOne>("one").add_toml_file(&file, true);
    let configuration = builder.configuration.build();

    assert_eq!(configuration.get::<SectionOne>().capture().unwrap().value, 4);
}

#[tokio::test]
async fn a_missing_section_keeps_no_value() {
    let dir = TempDir::new("missing_section");
    let file = dir.write("appsettings.toml", "[other]\nvalue = 1\n");
    let mut builder = ApplicationBuilder::new("TestReloadMissingSection");
    builder.configuration.add_toml_file(&file, true).configure::<SectionOne>("one");
    let configuration = builder.configuration.build();

    let captured = configuration.get::<SectionOne>().capture();
    assert!(!captured.has_value());
    assert_eq!(captured.unwrap_or_default().value, 0);
}

#[tokio::test]
#[should_panic(expected = "has no value")]
async fn unwrap_panics_while_the_configuration_has_no_value() {
    let dir = TempDir::new("unwrap");
    let file = dir.write("appsettings.toml", "[other]\nvalue = 1\n");
    let mut builder = ApplicationBuilder::new("TestReloadUnwrap");
    builder.configuration.add_toml_file(&file, true).configure::<SectionOne>("one");
    let configuration = builder.configuration.build();

    configuration.get::<SectionOne>().capture().unwrap();
}

#[tokio::test]
async fn a_configuration_that_is_not_registered_has_no_value() {
    let builder = ApplicationBuilder::new("TestReloadNotRegistered");

    assert!(!builder.configuration.contains::<SectionTwo>());
}

#[tokio::test]
async fn a_handle_follows_every_reload_and_a_capture_does_not() {
    let dir = TempDir::new("handle");
    let file = dir.write("appsettings.toml", &app_settings_toml("before", 1));
    let mut builder = ApplicationBuilder::new("TestReloadHandle");
    builder.configuration.add_toml_file(&file, true).configure::<AppSettings>("app_setting");
    let configuration = builder.configuration.build();

    let handle = configuration.get::<AppSettings>();
    let snapshot = handle.capture().unwrap();
    assert_eq!(snapshot.app_name, "before");

    dir.write("appsettings.toml", &app_settings_toml("after", 2));
    configuration.reload_toml_file_paths([file.clone()].into()).await;

    assert_eq!(handle.capture().unwrap().app_name, "after");
    assert_eq!(handle.capture().unwrap().max_connections, 2);
    // a handle taken later and a clone follow too
    assert_eq!(configuration.get::<AppSettings>().capture().unwrap().app_name, "after");
    assert_eq!(handle.clone().capture().unwrap().app_name, "after");
    // what was captured before keeps its value
    assert_eq!(snapshot.app_name, "before");
}

#[tokio::test]
async fn allow_policy_decides_which_files_update_an_entry() {
    let dir = TempDir::new("allow_policy");
    let file_a = dir.write("a.toml", "[one]\nvalue = 1\n[two]\nvalue = 2\n");
    let file_b = dir.write("b.toml", "[one]\nvalue = 1\n[two]\nvalue = 2\n");
    let mut builder = ApplicationBuilder::new("TestReloadAllowPolicy");
    builder
        .configuration
        .add_toml_file(&file_a, true)
        .add_toml_file(&file_b, true)
        .configure_entry::<SectionOne>("one", CfgEntryAllowReloadFile::NotAllowed)
        .configure_entry::<SectionTwo>("two", CfgEntryAllowReloadFile::AllowedFileNames(vec!["a.toml"]));
    let configuration = builder.configuration.build();
    assert_eq!(configuration.get::<SectionOne>().capture().unwrap().value, 1);
    assert_eq!(configuration.get::<SectionTwo>().capture().unwrap().value, 2);
    dir.write("a.toml", "[one]\nvalue = 2\n[two]\nvalue = 1\n");
    //require SectionOne is old value
    configuration.reload_toml_file_paths([file_a.clone()].into()).await;
    assert_eq!(configuration.get::<SectionOne>().capture().unwrap().value, 1);
    assert_eq!(configuration.get::<SectionTwo>().capture().unwrap().value, 1);
}

#[tokio::test]
async fn the_last_added_file_wins_for_the_same_section() {
    let dir = TempDir::new("last_wins");
    let base = dir.write("appsettings.toml", "[one]\nvalue = 1\n");
    let overlay = dir.write("appsettings.dev.toml", "[one]\nvalue = 2\n");
    let mut builder = ApplicationBuilder::new("TestReloadLastWins");
    builder.configuration.add_toml_file(&base, true).add_toml_file(&overlay, true).configure::<SectionOne>("one");
    let configuration = builder.configuration.build();
    assert_eq!(configuration.get::<SectionOne>().capture().unwrap().value, 2);

    dir.write("appsettings.toml", "[one]\nvalue = 3\n");
    configuration.reload_toml_file_paths([base.clone()].into()).await;
    assert_eq!(configuration.get::<SectionOne>().capture().unwrap().value, 2);
    configuration.reload_toml_file_paths([base, overlay].into()).await;
    assert_eq!(configuration.get::<SectionOne>().capture().unwrap().value, 2);
}

#[test]
fn allow_policy_matching() {
    let path = "/srv/app/appsettings.dev.toml";
    assert!(CfgEntryAllowReloadFile::AllowedAll.is_allow(path));
    assert!(!CfgEntryAllowReloadFile::NotAllowed.is_allow(path));
    assert!(CfgEntryAllowReloadFile::AllowedFileNames(vec!["appsettings.dev.toml"]).is_allow(path));
    assert!(CfgEntryAllowReloadFile::AllowedFileNames(vec!["app/appsettings.dev.toml"]).is_allow(path));
    assert!(!CfgEntryAllowReloadFile::AllowedFileNames(vec!["appsettings.toml"]).is_allow(path));
    let pattern = regex::Regex::new(r"appsettings(\.(dev|prod|stag))?\.toml$").unwrap();
    assert!(CfgEntryAllowReloadFile::AllowedRegexPattern(pattern.clone()).is_allow(path));
    assert!(CfgEntryAllowReloadFile::AllowedRegexPattern(pattern).is_allow("/srv/app/appsettings.toml"));
    let strict = regex::Regex::new(r"appsettings\.prod\.toml$").unwrap();
    assert!(!CfgEntryAllowReloadFile::AllowedRegexPattern(strict).is_allow(path));
    assert!(!Path::new(path).ends_with("dev.toml"));
}

#[tokio::test]
async fn a_bad_reload_keeps_the_current_value() {
    let dir = TempDir::new("bad_reload");
    let file = dir.write("appsettings.toml", "[strict]\nname = \"good\"\n");
    let mut builder = ApplicationBuilder::new("TestReloadBad");
    builder.configuration.add_toml_file(&file, true).configure::<StrictSection>("strict");
    let configuration = builder.configuration.build();
    assert_eq!(configuration.get::<StrictSection>().capture().unwrap().name, "good");

    // a section that does not match the type
    dir.write("appsettings.toml", "[strict]\nother = 1\n");
    configuration.reload_toml_file_paths([file.clone()].into()).await;
    assert_eq!(configuration.get::<StrictSection>().capture().unwrap().name, "good");

    // a file that is not valid toml
    dir.write("appsettings.toml", "[strict\nname = ");
    configuration.reload_toml_file_paths([file.clone()].into()).await;
    assert_eq!(configuration.get::<StrictSection>().capture().unwrap().name, "good");

    // a section that is gone
    dir.write("appsettings.toml", "[unrelated]\nvalue = 1\n");
    configuration.reload_toml_file_paths([file.clone()].into()).await;
    assert_eq!(configuration.get::<StrictSection>().capture().unwrap().name, "good");

    // and the next good file is applied
    dir.write("appsettings.toml", "[strict]\nname = \"fixed\"\n");
    configuration.reload_toml_file_paths([file.clone()].into()).await;
    assert_eq!(configuration.get::<StrictSection>().capture().unwrap().name, "fixed");
}

#[tokio::test]
async fn an_inserted_value_has_a_handle_and_no_file_changes_it() {
    let dir = TempDir::new("inserted");
    let file = dir.write("appsettings.toml", "[one]\nvalue = 1\n");
    let mut builder = ApplicationBuilder::new("TestReloadInserted");
    builder.configuration.add_toml_file(&file, true);
    builder.configuration.insert::<SectionOne>(|cfg| cfg.value = 10);

    assert!(builder.configuration.contains::<SectionOne>());
    assert_eq!(builder.configuration.get::<SectionOne>().capture().unwrap().value, 10);

    // inserting again replaces the value
    builder.configuration.insert::<SectionOne>(|cfg| cfg.value = 20);
    let configuration = builder.configuration.build();
    assert_eq!(configuration.get::<SectionOne>().capture().unwrap().value, 20);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_watcher_reloads_when_a_watched_file_changes_or_is_replaced() {
    let dir = TempDir::new("watcher");
    let file = dir.write("appsettings.toml", &app_settings_toml("start", 1));
    let not_watched = dir.write("static.toml", "[one]\nvalue = 1\n");
    let mut builder = ApplicationBuilder::new("TestReloadWatcher");
    builder
        .configuration
        .add_toml_file(&file, true)
        .add_toml_file(&not_watched, false)
        .configure::<AppSettings>("app_setting")
        .configure::<SectionOne>("one");
    let app = builder.build();

    let configuration = app.service_provider.get_service::<ConfigurationService>().await;

    let handle = configuration.get::<AppSettings>();
    let one = configuration.get::<SectionOne>();
    let mut watcher = ConfigurationWatcherBackgroundService::inject(&app.service_provider).await;
    let task = tokio::spawn(async move { watcher.invoke_async().await });
    tokio::time::sleep(Duration::from_millis(1000)).await;

    // written in place, a file that is not watched changes too but is not reloaded
    dir.write("static.toml", "[one]\nvalue = 2\n");
    dir.write("appsettings.toml", &app_settings_toml("in_place", 2));
    wait_until("in place change", || handle.capture().as_ref().is_some_and(|c| c.app_name == "in_place")).await;
    assert_eq!(handle.capture().unwrap().max_connections, 2);
    assert_eq!(one.capture().unwrap().value, 1);

    // an editor writes a temp file and renames it over the config file
    let temp = dir.write("appsettings.toml.tmp", &app_settings_toml("replaced", 3));
    std::fs::rename(temp, &file).unwrap();
    wait_until("replaced file", || handle.capture().as_ref().is_some_and(|c| c.app_name == "replaced")).await;
    assert_eq!(handle.capture().unwrap().max_connections, 3);

    task.abort();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn run_does_not_repeat_the_initial_load() {
    let dir = TempDir::new("run");
    let file = dir.write("appsettings.toml", &app_settings_toml("from_run", 5));
    let mut builder = ApplicationBuilder::new("TestReloadRun");
    builder.with_loopback_ip().with_http_port(18790);
    builder.configuration.add_toml_file(&file, true).configure::<AppSettings>("app_setting");
    let app = builder.build();
    let handle = app.service_provider.get_service::<ConfigurationService>().await.get::<AppSettings>();
    assert_eq!(handle.capture().unwrap().app_name, "from_run");
    dir.write("appsettings.toml", &app_settings_toml("changed", 6));
    let task = tokio::spawn(app.run());
    tokio::time::timeout(Duration::from_secs(10), async {
        while tokio::net::TcpStream::connect(("127.0.0.1", 18790)).await.is_err() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("server did not start");
    assert_eq!(handle.capture().unwrap().app_name, "from_run");

    task.abort();
}

#[tokio::test]
async fn update_runs_again_after_the_file_is_loaded_and_reloaded() {
    let dir = TempDir::new("update_after_load");
    let file = dir.write("appsettings.toml", &app_settings_toml("from_file", 1));
    let mut builder = ApplicationBuilder::new("TestUpdateAfterLoad");
    builder
        .configuration
        .add_toml_file(&file, true)
        .configure::<AppSettings>("app_setting")
        .update::<AppSettings>(|cfg| cfg.max_connections = 99);
    let configuration = builder.configuration.build();

    // the file sets app_name, the code change is applied on top of it
    let loaded = configuration.get::<AppSettings>().capture().unwrap();
    assert_eq!(loaded.app_name, "from_file");
    assert_eq!(loaded.max_connections, 99);

    dir.write("appsettings.toml", &app_settings_toml("reloaded", 2));
    configuration.reload_toml_file_paths([file.clone()].into()).await;
    let reloaded = configuration.get::<AppSettings>().capture().unwrap();
    assert_eq!(reloaded.app_name, "reloaded");
    assert_eq!(reloaded.max_connections, 99);
}

#[tokio::test]
async fn updates_run_in_registration_order() {
    let dir = TempDir::new("update_order");
    let file = dir.write("appsettings.toml", "[one]\nvalue = 1\n");
    let mut builder = ApplicationBuilder::new("TestUpdateOrder");
    builder
        .configuration
        .add_toml_file(&file, true)
        .configure::<SectionOne>("one")
        .update::<SectionOne>(|cfg| cfg.value += 10)
        .update::<SectionOne>(|cfg| cfg.value *= 2);
    let configuration = builder.configuration.build();

    assert_eq!(configuration.get::<SectionOne>().capture().unwrap().value, 22);
}

#[test]
fn the_default_file_is_the_one_hyper_config_follows() {
    let builder = super::ConfigurationServiceBuilder::new();
    let default_file = std::path::absolute("appsettings.toml").unwrap();
    assert!(builder.watched_files_for_test().contains(&default_file));
    assert!(builder.allow_file_for_test::<crate::configuration::HyperConfig>(default_file.to_str().unwrap()));
}
