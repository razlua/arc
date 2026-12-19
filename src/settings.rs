use anyhow::{ensure, Context, Result};
use std::path::PathBuf;
use winreg::{enums::*, RegKey};
const KEY: &str = r"Software\ArcLiveWallpaper";
const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const NAME: &str = "ArcLiveWallpaper";
#[derive(Default, Clone, PartialEq, Debug)]
pub struct Saved {
    pub path: Option<PathBuf>,
    pub fit: bool,
    pub sound: bool,
}
#[derive(Default)]
pub struct Preferences {
    pub notice: String,
    pub startup: bool,
    pub close: bool,
    pub show: bool,
    pub hide: bool,
    pub available: bool,
    pub saved: Option<Saved>,
    pub measure: bool,
}
fn command(path: &std::path::Path) -> String {
    format!("\"{}\" --startup", path.display())
}
fn set_run(key: &RegKey, enable: bool, path: &std::path::Path) -> Result<()> {
    if enable {
        key.set_value(NAME, &command(path))?;
    } else if key.get_raw_value(NAME).is_ok() {
        key.delete_value(NAME)?;
    }
    Ok(())
}
impl Preferences {
    pub fn read(measure: bool) -> Self {
        let mut prefs = Self {
            measure,
            ..Default::default()
        };
        if measure {
            return prefs;
        }
        let hk = RegKey::predef(HKEY_CURRENT_USER);
        prefs.startup = hk
            .open_subkey(RUN)
            .and_then(|k| k.get_value::<String, _>(NAME))
            .is_ok();
        if let Ok(k) = hk.open_subkey(KEY) {
            prefs.close = k.get_value::<u32, _>("CloseToTray").unwrap_or(0) != 0;
            if let Ok(path) = k.get_value::<String, _>("LastWallpaper") {
                prefs.saved = Some(Saved {
                    path: if path.is_empty() {
                        None
                    } else {
                        Some(path.into())
                    },
                    fit: k.get_value::<u32, _>("Fit").unwrap_or(0) != 0,
                    sound: k.get_value::<u32, _>("Sound").unwrap_or(0) != 0,
                });
            }
        }
        prefs
    }
    pub fn toggle_startup(&mut self) -> Result<()> {
        ensure!(!self.measure, "Disabled in benchmark mode");
        let (key, _) = RegKey::predef(HKEY_CURRENT_USER).create_subkey(RUN)?;
        set_run(&key, !self.startup, &std::env::current_exe()?)
            .context("Cannot change sign-in setting")?;
        self.startup = !self.startup;
        Ok(())
    }
    pub fn toggle_close(&mut self) -> Result<()> {
        if !self.measure {
            RegKey::predef(HKEY_CURRENT_USER)
                .create_subkey(KEY)?
                .0
                .set_value("CloseToTray", &(!self.close as u32))?;
        }
        self.close = !self.close;
        Ok(())
    }
    pub fn remember(&mut self, s: Saved) -> Result<()> {
        if self.measure || self.saved.as_ref() == Some(&s) {
            return Ok(());
        }
        let (k, _) = RegKey::predef(HKEY_CURRENT_USER).create_subkey(KEY)?;
        k.set_value("Fit", &(s.fit as u32))?;
        k.set_value("Sound", &(s.sound as u32))?;
        let path = s
            .path
            .as_ref()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default();
        k.set_value("LastWallpaper", &path)?;
        self.saved = Some(s);
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn registration_uses_quoted_exe_and_removes_only_own_entry() {
        // Exercise the Run value code on a disposable, non-startup key only.
        let hk = RegKey::predef(HKEY_CURRENT_USER);
        let path = format!(r"Software\ArcTest-{}", std::process::id());
        let k = hk.create_subkey(&path).unwrap().0;
        let exe = std::path::Path::new(r"C:\My Files\Arc-Tray.exe");
        set_run(&k, true, exe).unwrap();
        let result = k.get_value::<String, _>(NAME).unwrap();
        set_run(&k, false, exe).unwrap();
        let removed = k.get_raw_value(NAME).is_err();
        drop(k);
        hk.delete_subkey(&path).unwrap();
        assert_eq!(result, r#""C:\My Files\Arc-Tray.exe" --startup"#);
        assert!(removed);
    }
}
