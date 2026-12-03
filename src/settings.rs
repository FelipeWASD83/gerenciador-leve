//! User settings, stored as a tiny key=value file in %APPDATA%.

use crate::i18n::Lang;
use std::path::PathBuf;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ThemeChoice {
    System,
    Dark,
    Light,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SortCol {
    Name,
    Pid,
    Cpu,
    Mem,
    Disk,
    Gpu,
}

impl SortCol {
    fn code(self) -> &'static str {
        match self {
            SortCol::Name => "name",
            SortCol::Pid => "pid",
            SortCol::Cpu => "cpu",
            SortCol::Mem => "mem",
            SortCol::Disk => "disk",
            SortCol::Gpu => "gpu",
        }
    }

    fn from_code(s: &str) -> Option<SortCol> {
        Some(match s {
            "name" => SortCol::Name,
            "pid" => SortCol::Pid,
            "cpu" => SortCol::Cpu,
            "mem" => SortCol::Mem,
            "disk" => SortCol::Disk,
            "gpu" => SortCol::Gpu,
            _ => return None,
        })
    }
}

#[derive(Clone, Debug)]
pub struct Settings {
    pub lang: Lang,
    pub interval_ms: u64,
    pub group: bool,
    pub on_top: bool,
    pub theme: ThemeChoice,
    pub sort_col: SortCol,
    pub sort_desc: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            lang: Lang::Pt,
            interval_ms: 1000,
            group: true,
            on_top: false,
            theme: ThemeChoice::System,
            sort_col: SortCol::Cpu,
            sort_desc: true,
        }
    }
}

fn path() -> Option<PathBuf> {
    let base = std::env::var_os("APPDATA")?;
    Some(PathBuf::from(base).join("gerenciador-leve").join("settings.ini"))
}

impl Settings {
    pub fn load() -> Settings {
        let mut s = Settings::default();
        let Some(p) = path() else { return s };
        let Ok(text) = std::fs::read_to_string(p) else { return s };
        for line in text.lines() {
            let Some((k, v)) = line.split_once('=') else { continue };
            let (k, v) = (k.trim(), v.trim());
            match k {
                "lang" => {
                    if let Some(l) = Lang::from_code(v) {
                        s.lang = l;
                    }
                }
                "interval_ms" => {
                    if let Ok(n) = v.parse::<u64>() {
                        s.interval_ms = n.clamp(250, 10_000);
                    }
                }
                "group" => s.group = v == "1",
                "on_top" => s.on_top = v == "1",
                "theme" => {
                    s.theme = match v {
                        "dark" => ThemeChoice::Dark,
                        "light" => ThemeChoice::Light,
                        _ => ThemeChoice::System,
                    }
                }
                "sort_col" => {
                    if let Some(c) = SortCol::from_code(v) {
                        s.sort_col = c;
                    }
                }
                "sort_desc" => s.sort_desc = v == "1",
                _ => {}
            }
        }
        s
    }

    pub fn save(&self) {
        let Some(p) = path() else { return };
        if let Some(dir) = p.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let theme = match self.theme {
            ThemeChoice::System => "system",
            ThemeChoice::Dark => "dark",
            ThemeChoice::Light => "light",
        };
        let text = format!(
            "lang={}\ninterval_ms={}\ngroup={}\non_top={}\ntheme={}\nsort_col={}\nsort_desc={}\n",
            self.lang.code(),
            self.interval_ms,
            self.group as u8,
            self.on_top as u8,
            theme,
            self.sort_col.code(),
            self.sort_desc as u8,
        );
        let _ = std::fs::write(p, text);
    }
}
