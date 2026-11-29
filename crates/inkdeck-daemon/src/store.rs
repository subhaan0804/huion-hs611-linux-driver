//! Configuration files on disk.

use std::collections::BTreeMap;
use std::fs;
use std::io::{self, Write};
use std::os::fd::{AsFd, BorrowedFd, OwnedFd};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use inkdeck_core::config::{Document, Profile, Settings, is_valid_profile_id};
use inkdeck_core::device::DeviceDescription;
use rustix::fs::inotify::{self, CreateFlags, WatchFlags};

/// Everything read from the configuration directory. The copy in memory is always valid: a
/// file with an error in it keeps its previous contents here.
pub struct Store {
    dir: PathBuf,
    device: std::sync::Arc<DeviceDescription>,
    settings: Document<Settings>,
    profiles: BTreeMap<String, Document<Profile>>,
}

/// What a reload changed, and the problems it ran into.
#[derive(Debug, Default, PartialEq)]
pub struct Reload {
    pub settings_changed: bool,
    pub profiles_changed: bool,
    pub problems: Vec<String>,
}

impl Store {
    /// Loads the directory, creating it with a starter profile on first run.
    pub fn open(
        dir: PathBuf,
        device: std::sync::Arc<DeviceDescription>,
    ) -> Result<(Self, Vec<String>)> {
        let profiles = dir.join("profiles");
        fs::create_dir_all(&profiles)
            .with_context(|| format!("cannot create {}", profiles.display()))?;
        let mut store = Self {
            dir,
            device,
            settings: Document::new(Settings::default()),
            profiles: BTreeMap::new(),
        };
        let problems = store.reload().problems;
        if store.profiles.is_empty() {
            store.add_starter_profile()?;
        }
        Ok((store, problems))
    }

    /// Uses the first free ID, so that a file that failed to load is not overwritten.
    fn add_starter_profile(&mut self) -> Result<()> {
        let ids =
            std::iter::once("default".to_owned()).chain((2..).map(|n| format!("default-{n}")));
        for id in ids {
            if !self.profile_path(&id).exists() {
                return self.save_profile(&id, Profile::starter());
            }
        }
        unreachable!("the list of IDs does not end")
    }

    pub fn settings(&self) -> &Settings {
        &self.settings.value
    }

    pub fn profile(&self, id: &str) -> Option<&Profile> {
        self.profiles.get(id).map(|document| &document.value)
    }

    /// Profiles by ID, in order.
    pub fn profiles(&self) -> impl Iterator<Item = (&str, &Profile)> {
        self.profiles
            .iter()
            .map(|(id, document)| (id.as_str(), &document.value))
    }

    pub fn save_settings(&mut self, settings: Settings) -> Result<()> {
        settings.validate()?;
        let mut document = self.settings.clone();
        document.value = settings;
        write_atomically(&self.settings_path(), &document.to_toml()?)?;
        self.settings = document;
        Ok(())
    }

    pub fn save_profile(&mut self, id: &str, profile: Profile) -> Result<()> {
        check_id(id)?;
        profile.validate(&self.device)?;
        let document = match self.profiles.get(id) {
            Some(existing) => {
                let mut document = existing.clone();
                document.value = profile;
                document
            }
            None => Document::new(profile),
        };
        write_atomically(&self.profile_path(id), &document.to_toml()?)?;
        self.profiles.insert(id.to_owned(), document);
        Ok(())
    }

    pub fn delete_profile(&mut self, id: &str) -> Result<()> {
        check_id(id)?;
        if !self.profiles.contains_key(id) {
            bail!("there is no profile `{id}`");
        }
        if self.profiles.len() == 1 {
            bail!("the last profile cannot be deleted");
        }
        fs::remove_file(self.profile_path(id)).context("cannot delete the profile")?;
        self.profiles.remove(id);
        Ok(())
    }

    /// Reads the directory again. Files that fail to load keep their previous contents.
    pub fn reload(&mut self) -> Reload {
        let mut reload = Reload::default();

        let loaded = load(&self.settings_path(), |settings: &Settings| {
            settings.validate()
        });
        match loaded {
            Ok(Some(settings)) if settings != self.settings => {
                self.settings = settings;
                reload.settings_changed = true;
            }
            Ok(_) => {}
            Err(problem) => reload.problems.push(format!("settings.toml: {problem:#}")),
        }

        let ids = match self.profile_ids_on_disk() {
            Ok(ids) => ids,
            Err(error) => {
                reload
                    .problems
                    .push(format!("cannot list the profiles: {error}"));
                return reload;
            }
        };
        let mut profiles = BTreeMap::new();
        for id in ids {
            let previous = self.profiles.get(&id).cloned();
            let loaded = load(&self.profile_path(&id), |p: &Profile| {
                p.validate(&self.device)
            });
            let document = loaded.unwrap_or_else(|problem| {
                reload
                    .problems
                    .push(format!("profiles/{id}.toml: {problem:#}"));
                previous
            });
            if let Some(document) = document {
                profiles.insert(id, document);
            }
        }
        // Deleting every file by hand must not leave the driver without a profile.
        if !profiles.is_empty() && profiles != self.profiles {
            self.profiles = profiles;
            reload.profiles_changed = true;
        }
        reload
    }

    fn profile_ids_on_disk(&self) -> io::Result<Vec<String>> {
        let mut ids = Vec::new();
        for entry in fs::read_dir(self.dir.join("profiles"))? {
            let name = entry?.file_name();
            let id = name.to_str().and_then(|name| name.strip_suffix(".toml"));
            ids.extend(id.filter(|id| is_valid_profile_id(id)).map(str::to_owned));
        }
        Ok(ids)
    }

    fn settings_path(&self) -> PathBuf {
        self.dir.join("settings.toml")
    }

    fn profile_path(&self, id: &str) -> PathBuf {
        self.dir.join("profiles").join(format!("{id}.toml"))
    }

    pub fn watch(&self) -> io::Result<Watcher> {
        let fd = inotify::init(CreateFlags::CLOEXEC | CreateFlags::NONBLOCK)?;
        let changes = WatchFlags::CLOSE_WRITE
            | WatchFlags::MOVED_TO
            | WatchFlags::MOVED_FROM
            | WatchFlags::DELETE;
        inotify::add_watch(&fd, &self.dir, changes)?;
        inotify::add_watch(&fd, self.dir.join("profiles"), changes)?;
        Ok(Watcher(fd))
    }
}

/// Becomes readable when a configuration file changes.
pub struct Watcher(OwnedFd);

impl Watcher {
    /// Discards pending notifications. A reload reads everything, so their details do not matter.
    pub fn clear(&self) {
        let mut buffer = [0u8; 4096];
        while rustix::io::read(&self.0, &mut buffer).is_ok_and(|length| length > 0) {}
    }
}

impl AsFd for Watcher {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.0.as_fd()
    }
}

fn check_id(id: &str) -> Result<()> {
    if !is_valid_profile_id(id) {
        bail!("`{id}` is not a valid profile ID");
    }
    Ok(())
}

/// Returns `None` if the file does not exist.
fn load<T, E>(path: &Path, validate: impl Fn(&T) -> Result<(), E>) -> Result<Option<Document<T>>>
where
    T: serde::Serialize + serde::de::DeserializeOwned,
    E: std::error::Error + Send + Sync + 'static,
{
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    let document: Document<T> = Document::parse(&text)?;
    validate(&document.value)?;
    Ok(Some(document))
}

/// Replaces a file in one step, so that a crash cannot leave half of it behind.
fn write_atomically(path: &Path, text: &str) -> Result<()> {
    let write = || -> io::Result<()> {
        let dir = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
        let mut file = tempfile::NamedTempFile::new_in(dir)?;
        file.write_all(text.as_bytes())?;
        file.as_file().sync_all()?;
        file.persist(path)?;
        Ok(())
    };
    write().with_context(|| format!("cannot write {}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn open(dir: &Path) -> (Store, Vec<String>) {
        Store::open(dir.to_owned(), DeviceDescription::hs611()).unwrap()
    }

    #[test]
    fn first_run_creates_a_profile_that_loads_again() {
        let dir = tempfile::tempdir().unwrap();
        let (store, problems) = open(dir.path());
        assert_eq!(problems, Vec::<String>::new());
        assert_eq!(store.profile("default"), Some(&Profile::starter()));
        assert_eq!(
            open(dir.path()).0.profile("default"),
            Some(&Profile::starter())
        );
    }

    #[test]
    fn a_broken_edit_is_reported_and_keeps_the_old_profile() {
        let dir = tempfile::tempdir().unwrap();
        let (mut store, _) = open(dir.path());
        let path = dir.path().join("profiles/default.toml");
        let good = fs::read_to_string(&path).unwrap();

        fs::write(&path, good.replace("smoothing = 0.0", "smoothing = 7.0")).unwrap();
        let reload = store.reload();
        assert!(!reload.profiles_changed);
        assert!(
            reload.problems[0].contains("pen.smoothing"),
            "{:?}",
            reload.problems
        );
        assert_eq!(store.profile("default").unwrap().pen.smoothing, 0.0);

        fs::write(&path, good.replace("smoothing = 0.0", "smoothing = 0.5")).unwrap();
        assert_eq!(
            store.reload(),
            Reload {
                profiles_changed: true,
                ..Reload::default()
            }
        );
        assert_eq!(store.profile("default").unwrap().pen.smoothing, 0.5);
    }

    #[test]
    fn a_broken_file_is_never_overwritten_by_the_starter_profile() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("profiles/default.toml");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, "not toml").unwrap();
        let (store, problems) = open(dir.path());
        assert_eq!(problems.len(), 1);
        assert!(store.profile("default-2").is_some());
        assert_eq!(fs::read_to_string(&path).unwrap(), "not toml");
    }

    #[test]
    fn saving_our_own_changes_is_not_seen_as_an_outside_edit() {
        let dir = tempfile::tempdir().unwrap();
        let (mut store, _) = open(dir.path());
        store.save_profile("krita", Profile::new("Krita")).unwrap();
        store
            .save_settings(Settings {
                tray: false,
                ..Settings::default()
            })
            .unwrap();
        assert_eq!(store.reload(), Reload::default());
    }

    #[test]
    fn unsafe_ids_and_deleting_the_last_profile_are_refused() {
        let dir = tempfile::tempdir().unwrap();
        let (mut store, _) = open(dir.path());
        assert!(store.save_profile("../evil", Profile::new("x")).is_err());
        assert!(store.delete_profile("../settings").is_err());
        assert!(store.delete_profile("default").is_err());
        store.save_profile("second", Profile::new("x")).unwrap();
        store.delete_profile("default").unwrap();
        assert!(store.profile("default").is_none());

        fs::remove_file(dir.path().join("profiles/second.toml")).unwrap();
        assert!(!store.reload().profiles_changed);
        assert!(store.profile("second").is_some());
    }
}
