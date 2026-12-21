use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
};

#[derive(Clone, Copy)]
pub struct Bundle {
    pub dir: &'static str,
    pub id: &'static str,
    pub name: &'static str,
    pub opt_out: &'static str,
    pub executable: &'static str,
    owner: &'static [u8],
    skill: &'static [u8],
    meta: &'static [u8],
}

pub const IMAGE: Bundle = Bundle {
    dir: "image2",
    id: "local:image2",
    name: "BlackBlade ImageGen",
    opt_out: "blackblade_image2_uninstalled",
    executable: "scripts/image2.exe",
    owner: b"blackblade/cc-switch/image2\n",
    skill: include_bytes!("../skills/image2/SKILL.md"),
    meta: include_bytes!("../skills/image2/agents/openai.yaml"),
};
pub const VIDEO: Bundle = Bundle {
    dir: "seedance",
    id: "local:seedance",
    name: "BlackBlade VideoGen",
    opt_out: "blackblade_seedance_uninstalled",
    executable: "scripts/blackblade.exe",
    owner: b"blackblade/cc-switch/seedance\n",
    skill: include_bytes!("../skills/seedance/SKILL.md"),
    meta: include_bytes!("../skills/seedance/agents/openai.yaml"),
};
pub const MODELGEN: Bundle = Bundle {
    dir: "modelgen",
    id: "local:modelgen",
    name: "BlackBlade ModelGen",
    opt_out: "blackblade_modelgen_uninstalled",
    executable: "scripts/blackblade.exe",
    owner: b"blackblade/cc-switch/modelgen\n",
    skill: include_bytes!("../skills/modelgen/SKILL.md"),
    meta: include_bytes!("../skills/modelgen/agents/openai.yaml"),
};

/// Only manage this bundle, never overwrite a third-party skill with the same name.
#[allow(dead_code)]
pub fn install(home: &Path, exe: &[u8]) -> io::Result<PathBuf> {
    IMAGE.install_at(home.join(".agents/skills/image2"), exe)
}

impl Bundle {
    pub fn owned(self, root: &Path) -> bool {
        let marker = root.join(".cc-switch");
        !root.is_symlink()
            && !marker.is_symlink()
            && fs::read(marker).ok().as_deref() == Some(self.owner)
    }

    pub fn install_at(self, root: PathBuf, exe: &[u8]) -> io::Result<PathBuf> {
        let marker = root.join(".cc-switch");
        if root.try_exists()? {
            if !self.owned(&root) {
                return Err(io::Error::new(
                    io::ErrorKind::AlreadyExists,
                    format!("已存在其他 {} Skill，保留原目录", self.dir),
                ));
            }
        } else {
            fs::create_dir_all(root.parent().unwrap())?;
            fs::create_dir(&root)?;
            fs::File::create_new(&marker)?.write_all(self.owner)?;
        }
        for (rel, bytes) in [
            (self.executable, exe),
            ("agents/openai.yaml", self.meta),
            ("SKILL.md", self.skill),
        ] {
            let dest = root.join(rel);
            let parent = dest.parent().unwrap();
            fs::create_dir_all(parent)?;
            if parent.symlink_metadata()?.file_type().is_symlink() || dest.is_symlink() {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "安装目录中存在符号链接",
                ));
            }
            if fs::read(&dest).ok().as_deref() == Some(bytes) {
                continue;
            }
            let mut file = tempfile::NamedTempFile::new_in(parent)?;
            file.write_all(bytes)?;
            file.flush()?;
            file.persist(dest).map_err(|err| err.error)?;
        }
        Ok(root)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn install_update_and_collision() {
        let dir = tempfile::tempdir().unwrap();
        let root = install(dir.path(), b"old").unwrap();
        install(dir.path(), b"new").unwrap();
        assert_eq!(fs::read(root.join("scripts/image2.exe")).unwrap(), b"new");
        assert_eq!(fs::read(root.join("SKILL.md")).unwrap(), IMAGE.skill);
        fs::remove_file(root.join(".cc-switch")).unwrap();
        assert!(install(dir.path(), b"other").is_err());
        assert_eq!(fs::read(root.join("scripts/image2.exe")).unwrap(), b"new");
    }
}
