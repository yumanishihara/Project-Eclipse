//! What an installation leaves behind: the file it came from, and the folder of an update.
//!
//! | What | Who decides |
//! | --- | --- |
//! | Folder that the updater created for one update, in the temporary folder (Windows) | Eclipse, each time it starts |
//! | The setup file or disk image that the user downloaded | the user, with a button |
//!
//! Nothing is searched for. The Windows installer writes down which file it was, with its size and
//! time, and macOS knows from which file a disk image was opened. A file is deleted only if all of
//! that still fits and it has the name that Eclipse gives its packages. Everything can be repeated
//! and needs no special permission.

use std::fs;
use std::path::{Path, PathBuf};

/// The installer, as it was when it ran.
#[derive(Clone, Debug, PartialEq)]
pub struct Record {
    pub path: PathBuf,
    pub bytes: u64,
    /// As Windows counts it.
    pub modified: u64,
}

/// The downloaded file that Eclipse was installed from.
#[derive(Clone, Debug, PartialEq)]
pub struct SetupFile {
    pub path: PathBuf,
    /// Unknown on macOS, which could ask the user before Eclipse may look.
    pub bytes: Option<u64>,
    /// Where the disk image is open.
    volume: Option<PathBuf>,
    record: Option<Record>,
}

const GONE: &str = "The file is not there any more, or it was changed. Nothing was deleted.";

/// `Eclipse_0.4.1_x64-setup.exe`, also with the number that browsers add to a second download.
fn is_package(path: &Path, ending: &str) -> bool {
    let Some(name) = path.file_name().and_then(|name| name.to_str()) else { return false };
    let (Some(name), Some((kind, extension))) = (name.strip_prefix("Eclipse_"), ending.rsplit_once('.')) else {
        return false;
    };
    let Some(mut name) = name.strip_suffix(extension).and_then(|name| name.strip_suffix('.')) else { return false };
    if let Some((first, number)) = name.strip_suffix(')').and_then(|name| name.rsplit_once('(')) {
        if number.is_empty() || !number.bytes().all(|byte| byte.is_ascii_digit()) {
            return false;
        }
        name = first.trim_end();
    }
    let Some(version) = name.strip_suffix(kind) else { return false };
    let plain = |c: char| c.is_ascii_alphanumeric() || matches!(c, '.' | '-');
    version.starts_with(|c: char| c.is_ascii_digit()) && version.chars().all(plain)
}

const WINDOWS_PACKAGE: &str = "_x64-setup.exe";
const MAC_PACKAGES: [&str; 2] = ["_aarch64.dmg", "_x64.dmg"];

#[cfg(windows)]
fn modified(file: &fs::Metadata) -> u64 {
    std::os::windows::fs::MetadataExt::last_write_time(file)
}

/// Only Windows has a record. This is for the tests elsewhere.
#[cfg(not(windows))]
fn modified(file: &fs::Metadata) -> u64 {
    file.modified()
        .ok()
        .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |time| time.as_secs())
}

/// An ordinary file, not a link, and exactly the one that ran.
fn is_same(record: &Record) -> bool {
    fs::symlink_metadata(&record.path)
        .is_ok_and(|file| file.is_file() && file.len() == record.bytes && modified(&file) == record.modified)
}

/// Eclipse itself and its data. Nothing in there is a download.
fn is_inside(path: &Path, folders: &[&Path]) -> bool {
    let real = |path: &Path| fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    path.parent().is_none_or(|parent| folders.iter().any(|folder| real(parent).starts_with(real(folder))))
}

fn offered(record: Record, own: &[&Path]) -> Option<SetupFile> {
    let fits = record.path.is_absolute() && is_package(&record.path, WINDOWS_PACKAGE);
    (fits && !is_inside(&record.path, own) && is_same(&record)).then(|| SetupFile {
        path: record.path.clone(),
        bytes: Some(record.bytes),
        volume: None,
        record: Some(record),
    })
}

/// The folder of one update, exactly as the updater names it:
/// `Eclipse-0.5.0-updater-AbC123/Eclipse-0.5.0-installer.exe`.
fn update_folder<'a>(installer: &'a Path, temporary: &Path) -> Option<&'a Path> {
    let folder = installer.parent()?;
    let version = installer.file_name()?.to_str()?.strip_prefix("Eclipse-")?.strip_suffix("-installer.exe")?;
    let random = folder.file_name()?.to_str()?.strip_prefix(&format!("Eclipse-{version}-updater-"))?;
    let plain = !random.is_empty() && random.bytes().all(|byte| byte.is_ascii_alphanumeric());
    let real = |path: &Path| fs::canonicalize(path).ok();
    (plain && real(folder.parent()?)? == real(temporary)?).then_some(folder)
}

/// Deletes the folder of the last update. Returns whether nothing of it is left. The installer may
/// still be closing, so this is tried again later.
fn remove_update(record: &Record, temporary: &Path) -> bool {
    let Some(folder) = update_folder(&record.path, temporary) else { return false };
    if is_same(record) && fs::remove_file(&record.path).is_err() {
        return false;
    }
    // Only an empty folder. A file of somebody else stays.
    let _ = fs::remove_dir(folder);
    !record.path.exists()
}

/// What Eclipse may delete by itself. Without an entry of the installer there is nothing to do.
pub fn after_update() {
    if let Some(record) = crate::platform::installer_record() {
        if remove_update(&record, &std::env::temp_dir()) {
            crate::platform::forget_installer();
        }
    }
}

/// The downloaded file, if it is known and still there. `own` are the folders of Eclipse.
pub fn setup_file(own: &[&Path]) -> Option<SetupFile> {
    if !cfg!(target_os = "macos") {
        return offered(crate::platform::installer_record()?, own);
    }
    let output = std::process::Command::new("/usr/bin/hdiutil").arg("info").output().ok()?;
    let ours = |volume: &Path| {
        let about = fs::read_to_string(volume.join("Eclipse.app/Contents/Info.plist"));
        about.is_ok_and(|text| text.contains("<string>com.project-eclipse.desktop</string>"))
    };
    opened_image(&String::from_utf8_lossy(&output.stdout), ours).filter(|found| !is_inside(&found.path, own))
}

/// Finds the disk image of Eclipse in the output of `hdiutil info`.
fn opened_image(output: &str, ours: impl Fn(&Path) -> bool) -> Option<SetupFile> {
    let mut image = None;
    for line in output.lines() {
        if let Some(("image-path", path)) = line.split_once(':').map(|(name, value)| (name.trim(), value.trim())) {
            image = Some(PathBuf::from(path));
        } else if line.starts_with("===") {
            image = None;
        } else if line.starts_with("/dev/") {
            let volume = PathBuf::from(line.rsplit('\t').next().unwrap_or_default().trim());
            let Some(path) = &image else { continue };
            let named = volume.to_str().is_some_and(|name| name.starts_with("/Volumes/Eclipse"));
            if named
                && path.is_absolute()
                && MAC_PACKAGES.iter().any(|ending| is_package(path, ending))
                && ours(&volume)
            {
                return Some(SetupFile { path: path.clone(), bytes: None, volume: Some(volume), record: None });
            }
        }
    }
    None
}

/// The user asked for it. Deletes this one file, or nothing.
pub fn delete(file: &SetupFile) -> Result<(), String> {
    if let Some(record) = &file.record {
        if !is_same(record) {
            return Err(GONE.into());
        }
    }
    if let Some(volume) = &file.volume {
        let ended = std::process::Command::new("/usr/bin/hdiutil").arg("detach").arg(volume).output();
        if !ended.is_ok_and(|output| output.status.success()) {
            return Err("The disk image is in use. Close its window and try again. Nothing was deleted.".into());
        }
    }
    if !fs::symlink_metadata(&file.path).is_ok_and(|found| found.is_file()) {
        return Err(GONE.into());
    }
    fs::remove_file(&file.path).map_err(|error| {
        format!("The file could not be deleted: {error}. You can delete it yourself: {}", file.path.display())
    })?;
    crate::platform::forget_installer();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(path: &Path) -> Record {
        let file = fs::metadata(path).unwrap();
        Record { path: path.into(), bytes: file.len(), modified: modified(&file) }
    }

    #[test]
    fn only_packages_of_eclipse_have_the_right_name() {
        for name in
            ["Eclipse_0.4.1_x64-setup.exe", "Eclipse_0.4.1_x64-setup (1).exe", "Eclipse_1.0.0-beta.2_x64-setup.exe"]
        {
            assert!(is_package(Path::new(name), WINDOWS_PACKAGE), "{name}");
        }
        for name in [
            "Eclipse_0.4.1_x64-setup.zip",
            "eclipse-inst-win64.exe",
            "Eclipse_x64-setup.exe",
            "Eclipse_0.4.1_x64-setup ().exe",
            "My Eclipse_0.4.1_x64-setup.exe",
            "Eclipse_0.4.1_x64-setup (a).exe",
            "Eclipse_0/1_x64-setup.exe.exe",
            "",
        ] {
            assert!(!is_package(Path::new(name), WINDOWS_PACKAGE), "{name}");
        }
        assert!(is_package(Path::new("/Users/a/Downloads/Eclipse_0.4.1_aarch64 (2).dmg"), MAC_PACKAGES[0]));
        assert!(!is_package(Path::new("Eclipse_0.4.1_aarch64.dmg"), MAC_PACKAGES[1]));
    }

    #[test]
    fn the_downloaded_file_is_deleted_only_if_it_is_the_one_that_ran() {
        let directory = tempfile::tempdir().unwrap();
        let downloads = directory.path().join("Downloads with ä");
        fs::create_dir(&downloads).unwrap();
        let file = downloads.join("Eclipse_0.4.1_x64-setup.exe");
        let other = downloads.join("Eclipse_0.4.0_x64-setup.exe");
        fs::write(&file, "installer").unwrap();
        fs::write(&other, "another one").unwrap();
        let known = record(&file);
        let app = directory.path().join("app");

        let found = offered(known.clone(), &[&app]).unwrap();
        assert_eq!((found.path.as_path(), found.bytes), (file.as_path(), Some(9)));
        assert_eq!(offered(known.clone(), &[&downloads]), None, "nothing of Eclipse itself");
        assert_eq!(offered(known.clone(), &[directory.path()]), None, "nor in a folder inside it");
        assert_eq!(offered(Record { path: "Eclipse_0.4.1_x64-setup.exe".into(), ..known.clone() }, &[&app]), None);

        // Somebody replaced the file after the question was shown.
        fs::write(&file, "something else").unwrap();
        assert_eq!(delete(&found), Err(GONE.into()));
        assert!(file.exists());
        assert_eq!(offered(known, &[&app]), None);

        let found = offered(record(&file), &[&app]).unwrap();
        delete(&found).unwrap();
        assert!(!file.exists() && other.exists(), "only this file is deleted");
        assert_eq!(delete(&found), Err(GONE.into()), "a second click deletes nothing else");
    }

    #[cfg(unix)]
    #[test]
    fn a_link_is_not_followed() {
        let directory = tempfile::tempdir().unwrap();
        let target = directory.path().join("document");
        fs::write(&target, "mine").unwrap();
        let link = directory.path().join("Eclipse_0.4.1_x64-setup.exe");
        std::os::unix::fs::symlink(&target, &link).unwrap();
        assert_eq!(offered(record(&link), &[]), None);
        assert!(target.exists());
    }

    #[test]
    fn the_folder_of_an_update_is_removed_and_nothing_else() {
        let temporary = tempfile::tempdir().unwrap();
        let folder = temporary.path().join("Eclipse-0.5.0-updater-AbC123");
        let installer = folder.join("Eclipse-0.5.0-installer.exe");
        fs::create_dir(&folder).unwrap();
        fs::write(&installer, "update").unwrap();
        let known = record(&installer);

        let elsewhere = tempfile::tempdir().unwrap();
        assert!(!remove_update(&known, elsewhere.path()) && installer.exists(), "only in the temporary folder");
        // A file that does not belong to it keeps the folder.
        fs::write(folder.join("note.txt"), "mine").unwrap();
        assert!(remove_update(&known, temporary.path()));
        assert!(!installer.exists() && folder.join("note.txt").exists());
        fs::remove_file(folder.join("note.txt")).unwrap();
        // Interrupted after the file was deleted: the next start finishes it.
        assert!(remove_update(&known, temporary.path()) && !folder.exists());
        assert!(!remove_update(&known, temporary.path()) || !installer.exists());

        for wrong in
            ["Eclipse-0.5.0-updater-", "Eclipse-0.4.9-updater-AbC123", "Other-0.5.0-updater-AbC123", "Downloads"]
        {
            let path = temporary.path().join(wrong).join("Eclipse-0.5.0-installer.exe");
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(&path, "mine").unwrap();
            assert!(!remove_update(&record(&path), temporary.path()) && path.exists(), "{wrong}");
        }
    }

    /// Windows does not count the paths of a Mac as complete.
    #[test]
    #[cfg(unix)]
    fn the_disk_image_is_the_one_that_is_open() {
        let output = "framework       : 671.100.2\ndriver          : 671.100.2\n\
            ================================================\n\
            image-path      : /Users/a/Downloads/Other.dmg\n\
            /dev/disk4\tGUID_partition_scheme\t\n/dev/disk4s1\t48465300-0000-11AA-AA11-00306543ECAC\t/Volumes/Eclipse 2\n\
            ================================================\n\
            image-path      : /Users/a/My: Downloads/Eclipse_0.4.1_aarch64 (1).dmg\n\
            image-type      : read-only\n\
            /dev/disk5\tGUID_partition_scheme\t\n/dev/disk5s1\t48465300-0000-11AA-AA11-00306543ECAC\t/Volumes/Eclipse\n";
        let found = opened_image(output, |_| true).unwrap();
        assert_eq!(found.path, Path::new("/Users/a/My: Downloads/Eclipse_0.4.1_aarch64 (1).dmg"));
        assert_eq!(found.volume.as_deref(), Some(Path::new("/Volumes/Eclipse")));
        assert_eq!(opened_image(output, |_| false), None, "the volume has to contain Eclipse");
        assert_eq!(opened_image("", |_| true), None);
    }

    /// The uninstaller deletes the models by name, because other files in their folder stay.
    #[test]
    fn the_uninstaller_knows_every_model() {
        let hooks = include_str!("../../src-tauri/windows/hooks.nsh");
        for model in crate::library::MODELS {
            let file = format!(
                "{}-{}.gguf",
                model.repository.rsplit('/').next().unwrap().trim_end_matches("-GGUF"),
                model.quantization
            );
            assert!(hooks.contains(&format!(r"models\{file}")), "{file}");
        }
    }

    /// Needs an installation: see `macos-app.sh` and the job for the Windows installer.
    #[test]
    #[ignore = "deletes the file that Eclipse was installed from"]
    fn the_real_setup_file_is_recognized_and_deleted() {
        let expected = PathBuf::from(std::env::var_os("ECLIPSE_TEST_SETUP_FILE").unwrap());
        let found = setup_file(&[]).expect("it is known");
        assert_eq!(fs::canonicalize(&found.path).unwrap(), fs::canonicalize(&expected).unwrap());
        delete(&found).unwrap();
        assert!(!expected.exists());
        assert_eq!(setup_file(&[]), None, "nothing is left to offer");
        if let Some(volume) = found.volume {
            assert!(!volume.exists());
        }
    }
}
