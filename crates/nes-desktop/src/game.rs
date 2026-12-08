//! A running cartridge and the last battery image successfully written to disk.

use nes_core::Nes;
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

pub struct Game {
    pub nes: Nes,
    pub name: String,
    save_path: PathBuf,
    last_save: Option<Vec<u8>>,
}

impl Game {
    pub fn load(path: &Path) -> Result<Self, String> {
        let rom = fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let (info, mapper) =
            nes_cart::load(&rom).map_err(|e| format!("{}: {e}", path.display()))?;
        let mut nes = Nes::new(&info, mapper);
        let save_path = path.with_added_extension("sav");
        let mut last_save = None;
        if nes.battery_ram().is_some() {
            match fs::read(&save_path) {
                Ok(bytes) => {
                    nes.load_battery_ram(&bytes);
                    last_save = nes.battery_ram().map(<[u8]>::to_vec);
                }
                Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                Err(e) => return Err(format!("{}: {e}", save_path.display())),
            }
        }
        let name = path
            .file_name()
            .unwrap_or(path.as_os_str())
            .to_string_lossy()
            .into_owned();
        Ok(Self {
            nes,
            name,
            save_path,
            last_save,
        })
    }

    pub fn save(&mut self) -> Result<(), String> {
        let Some(ram) = self.nes.battery_ram() else {
            return Ok(());
        };
        if self.last_save.as_deref() != Some(ram) {
            replace_save(&self.save_path, ram)
                .map_err(|e| format!("{}: {e}", self.save_path.display()))?;
            self.last_save = Some(ram.to_vec());
        }
        Ok(())
    }
}

// Keep the previous save intact if writing or replacing it fails. The sibling
// file is on the same volume, so the final rename is atomic on Windows too.
fn replace_save(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let temp = path.with_added_extension(format!("{}.tmp", std::process::id()));
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temp)?;
    let write_result = file.write_all(bytes).and_then(|()| file.sync_all());
    drop(file);
    let result = write_result.and_then(|()| fs::rename(&temp, path));
    if result.is_err() {
        let _ = fs::remove_file(temp);
    }
    result
}
